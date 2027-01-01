//! 共享 jobserver 用哪种形式：`packages/buildflow.toml` 的 `[jobserver] fifo_min_make` 给门槛，
//! 宿主 make 版本不低于它就用 fifo，否则用管道。见 docs/plan/JOBSERVER-MATRIX.md。

use std::path::Path;
use std::process::Command;

use anyhow::{Context, Result, anyhow, bail};

/// `[jobserver]` 段；没有这一段时只用管道（和以前一样）。
#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub struct Rules {
    /// make 从哪个版本起认 `--jobserver-auth=fifo:PATH`。
    pub fifo_min_make: Option<String>,
}

impl Rules {
    pub fn load(path: &Path) -> Result<Self> {
        let value = crate::linker::read_toml(path)?;
        Self::parse(&value, path)
    }

    fn parse(value: &toml::Value, path: &Path) -> Result<Self> {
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
    fn make_version_line() {
        assert_eq!(
            parse_make_version("GNU Make 4.4.1\nBuilt for x86_64\n").unwrap(),
            "4.4.1"
        );
        assert!(parse_make_version("make: something\n").is_err());
    }
}
