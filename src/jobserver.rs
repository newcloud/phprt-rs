//! 共享 jobserver 用哪种形式：`packages/buildflow.toml` 的 `[jobserver] fifo_min_make` 给门槛，
//! 宿主 make 版本不低于它就用 fifo，否则用管道。见 docs/plan/JOBSERVER-MATRIX.md。

use std::collections::BTreeMap;
use std::path::Path;
use std::process::Command;

use anyhow::{Context, Result, anyhow, bail};

/// `[jobserver]` 段和各 Flow 的 `[flow.<名>.jobserver]` 支持表；没有 `[jobserver]` 时只用管道。
#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub struct Rules {
    /// make 从哪个版本起认 `--jobserver-auth=fifo:PATH`。
    pub fifo_min_make: Option<String>,
    /// 各 Build Flow 的编译工具认哪些池形式；没写的 Flow 按「两种都接」（make）。
    pub flows: BTreeMap<crate::linker::FlowKind, FlowRule>,
}

/// `[flow.<名>.jobserver]`：编译由 `tool` 执行，它认 `protocols` 里的形式；版本低于 `min_version`
/// 或池的形式不在 `protocols` 里时，给编译命令追加 `fallback_arg`（`{share}` 是份额）。
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct FlowRule {
    pub tool: String,
    pub fifo: bool,
    pub pipe: bool,
    pub min_version: Option<String>,
    pub fallback_arg: Option<String>,
}

impl FlowRule {
    /// 按节点解析到的编译工具版本给出这个节点的接法；工具版本不知道（宿主工具没探测版本）时按
    /// 不满足 `min_version` 处理。
    pub fn usage(&self, tool_version: Option<&str>) -> phprt_build::JobserverUse {
        let old = match (&self.min_version, tool_version) {
            (Some(min), Some(v)) => !crate::version::in_range(v, min, ""),
            (Some(_), None) => true,
            (None, _) => false,
        };
        phprt_build::JobserverUse {
            fifo: self.fifo && !old,
            pipe: self.pipe && !old,
            fallback_arg: self.fallback_arg.clone(),
        }
    }
}

impl Rules {
    pub fn load(path: &Path) -> Result<Self> {
        let value = crate::linker::read_toml(path)?;
        Self::parse(&value, path)
    }

    fn parse(value: &toml::Value, path: &Path) -> Result<Self> {
        let mut out = Self::parse_top(value, path)?;
        if let Some(flows) = value.get("flow").and_then(|v| v.as_table()) {
            for (name, flow) in flows {
                let Some(rule) = flow.get("jobserver") else {
                    continue;
                };
                let kind = crate::linker::FlowKind::from_name(name)
                    .ok_or_else(|| anyhow!("{} 的 flow.{name} 不是已知 Flow", path.display()))?;
                out.flows.insert(kind, parse_flow_rule(rule, path, name)?);
            }
        }
        Ok(out)
    }

    /// 节点的编译工具认哪些池形式。`tool_version` 是节点解析到的、这个 Flow 编译工具的版本。
    pub fn usage_of(
        &self,
        kind: Option<crate::linker::FlowKind>,
        tool_version: impl Fn(&str) -> Option<String>,
    ) -> phprt_build::JobserverUse {
        match kind.and_then(|k| self.flows.get(&k)) {
            Some(rule) => rule.usage(tool_version(&rule.tool).as_deref()),
            None => phprt_build::JobserverUse::default(),
        }
    }

    fn parse_top(value: &toml::Value, path: &Path) -> Result<Self> {
        let Some(section) = value.get("jobserver") else {
            return Ok(Self::default());
        };
        let table = section
            .as_table()
            .ok_or_else(|| anyhow!("{} 的 jobserver 必须是表", path.display()))?;
        let mut out = Self::default();
        for (key, item) in table {
            match key.as_str() {
                "fifo_min_make" => {
                    let text = item.as_str().filter(|v| !v.is_empty()).ok_or_else(|| {
                        anyhow!(
                            "{} 的 jobserver.fifo_min_make 必须是非空字符串",
                            path.display()
                        )
                    })?;
                    out.fifo_min_make = Some(text.to_owned());
                }
                other => bail!(
                    "{} 的 jobserver 里有未知字段 {other}（允许：fifo_min_make）",
                    path.display()
                ),
            }
        }
        Ok(out)
    }

    /// 按宿主 make 版本选池的形式；fifo 文件放 `<build-dir>/jobserver/`。
    pub fn pick(&self, make_version: &str, build_dir: &Path) -> phprt_build::Jobserver {
        match &self.fifo_min_make {
            Some(min) if crate::version::in_range(make_version, min, "") => {
                phprt_build::Jobserver::Fifo {
                    dir: build_dir.join("jobserver"),
                }
            }
            _ => phprt_build::Jobserver::Pipe,
        }
    }

    /// 构建前调用：需要 fifo 门槛时读宿主 make 版本，选出池的形式。
    pub fn resolve(&self, build_dir: &Path) -> Result<phprt_build::Jobserver> {
        if self.fifo_min_make.is_none() {
            return Ok(phprt_build::Jobserver::Pipe);
        }
        Ok(self.pick(&make_version()?, build_dir))
    }
}

fn parse_flow_rule(value: &toml::Value, path: &Path, flow: &str) -> Result<FlowRule> {
    let at = format!("{} 的 flow.{flow}.jobserver", path.display());
    let table = value.as_table().ok_or_else(|| anyhow!("{at} 必须是表"))?;
    let text = |key: &str| -> Result<Option<String>> {
        match table.get(key) {
            None => Ok(None),
            Some(v) => v
                .as_str()
                .filter(|v| !v.is_empty())
                .map(|v| Some(v.to_owned()))
                .ok_or_else(|| anyhow!("{at}.{key} 必须是非空字符串")),
        }
    };
    for key in table.keys() {
        if !["tool", "protocols", "min_version", "fallback_arg"].contains(&key.as_str()) {
            bail!("{at} 里有未知字段 {key}（允许：tool、protocols、min_version、fallback_arg）");
        }
    }
    let tool = text("tool")?.ok_or_else(|| anyhow!("{at} 缺少 tool"))?;
    let protocols = table
        .get("protocols")
        .and_then(|v| v.as_array())
        .ok_or_else(|| anyhow!("{at} 缺少 protocols（字符串数组）"))?;
    let (mut fifo, mut pipe) = (false, false);
    for item in protocols {
        match item.as_str() {
            Some("fifo") => fifo = true,
            Some("pipe") => pipe = true,
            _ => bail!("{at}.protocols 只能是 fifo / pipe"),
        }
    }
    let min_version = text("min_version")?;
    let fallback_arg = text("fallback_arg")?;
    if (!fifo || !pipe || min_version.is_some()) && fallback_arg.is_none() {
        bail!("{at}：有接不上池的情况（protocols 不全或有 min_version），必须写 fallback_arg");
    }
    if let Some(arg) = &fallback_arg
        && !arg.contains("{share}")
    {
        bail!("{at}.fallback_arg 必须含 {{share}}");
    }
    Ok(FlowRule {
        tool,
        fifo,
        pipe,
        min_version,
        fallback_arg,
    })
}

/// `make --version` 第一行 `GNU Make <版本>` 里的版本。
pub fn make_version() -> Result<String> {
    let out = Command::new("make")
        .arg("--version")
        .output()
        .context("跑不起来 make --version（宿主必须有 GNU make）")?;
    parse_make_version(&String::from_utf8_lossy(&out.stdout))
}

fn parse_make_version(text: &str) -> Result<String> {
    let line = text.lines().next().unwrap_or_default();
    line.strip_prefix("GNU Make ")
        .map(|v| v.trim().to_owned())
        .filter(|v| !v.is_empty())
        .ok_or_else(|| anyhow!("make --version 第一行不是 GNU Make <版本>：{line}"))
}

#[cfg(test)]
mod tests {
    use super::*;

    fn rules(text: &str) -> Result<Rules> {
        Rules::parse(&toml::from_str(text).unwrap(), Path::new("buildflow.toml"))
    }

    #[test]
    fn parse_and_pick() {
        assert_eq!(rules("").unwrap(), Rules::default());
        let r = rules("[jobserver]\nfifo_min_make = \"4.4\"\n").unwrap();
        let dir = Path::new("/b");
        assert_eq!(
            r.pick("4.4.1", dir),
            phprt_build::Jobserver::Fifo {
                dir: "/b/jobserver".into()
            }
        );
        assert_eq!(r.pick("4.4", dir), r.pick("4.4.1", dir));
        assert_eq!(r.pick("4.3", dir), phprt_build::Jobserver::Pipe);
        assert_eq!(
            Rules::default().pick("4.4.1", dir),
            phprt_build::Jobserver::Pipe
        );
        let err = rules("[jobserver]\nx = 1\n").unwrap_err().to_string();
        assert!(err.contains("未知字段 x"), "{err}");
        let err = rules("[jobserver]\nfifo_min_make = \"\"\n")
            .unwrap_err()
            .to_string();
        assert!(err.contains("非空字符串"), "{err}");
    }

    #[test]
    fn flow_rules_and_usage() {
        use crate::linker::FlowKind;
        let r = rules(
            "[flow.autoconf.jobserver]\ntool = \"make\"\nprotocols = [\"fifo\", \"pipe\"]\n\
             [flow.meson.jobserver]\ntool = \"ninja\"\nprotocols = [\"fifo\"]\nmin_version = \"1.13\"\nfallback_arg = \"-j{share}\"\n",
        )
        .unwrap();
        let ninja = |v: &'static str| move |t: &str| (t == "ninja").then(|| v.to_owned());
        let u = r.usage_of(Some(FlowKind::Meson), ninja("1.13.1"));
        assert!(u.fifo && !u.pipe);
        assert_eq!(u.fallback_arg.as_deref(), Some("-j{share}"));
        let u = r.usage_of(Some(FlowKind::Meson), ninja("1.12.1"));
        assert!(!u.fifo && !u.pipe, "ninja 太旧两种都不接");
        let u = r.usage_of(Some(FlowKind::Meson), |_: &str| None);
        assert!(!u.fifo && !u.pipe, "版本不知道按太旧");
        assert_eq!(
            r.usage_of(Some(FlowKind::Cmake), |_: &str| None),
            phprt_build::JobserverUse::default()
        );
        let err = rules("[flow.meson.jobserver]\ntool = \"ninja\"\nprotocols = [\"fifo\"]\n")
            .unwrap_err()
            .to_string();
        assert!(err.contains("必须写 fallback_arg"), "{err}");
        let err = rules(
            "[flow.meson.jobserver]\ntool = \"ninja\"\nprotocols = [\"fifo\"]\nfallback_arg = \"-j8\"\n",
        )
        .unwrap_err()
        .to_string();
        assert!(err.contains("{share}"), "{err}");
        let err = rules("[flow.x.jobserver]\ntool = \"a\"\nprotocols = []\n")
            .unwrap_err()
            .to_string();
        assert!(err.contains("不是已知 Flow"), "{err}");
    }

    #[test]
    fn make_version_line() {
        assert_eq!(
            parse_make_version("GNU Make 4.4.1\nBuilt for x86_64\n").unwrap(),
            "4.4.1"
        );
        assert!(parse_make_version("make: something\n").is_err());
    }
}
