//! FrankenPHP 的领域层：FRANKENPHP 的 `--php-path`。
//!
//! `php-path` 不是通用产品输入：它只属于 FrankenPHP，声明写在产品 recipe 的
//! `domain` 里，由这里解析和校验；通用层只负责把值存进 state、注入构建环境。

use std::collections::BTreeMap;
use std::os::unix::fs::PermissionsExt;
use std::path::{Path, PathBuf};
use std::process::Command;

use anyhow::{Context, Result, bail};
use serde::Deserialize;

use crate::recipe::Target;

fn default_kind() -> String {
    "path".to_owned()
}

/// 一个产品输入的声明。
#[derive(Debug, Clone, Default, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct InputSpec {
    /// 命令行参数名，不带 `--`，如 `php-path`。
    #[serde(default)]
    pub flag: String,
    /// 必填；缺失时在解析阶段直接报错。
    #[serde(default)]
    pub required: bool,
    /// `path` / `dir` / `file`；`dir` / `file` 会检查存在和类型。
    #[serde(default = "default_kind")]
    pub kind: String,
    /// 构建时把 `<值>/bin` 前置到 PATH。
    #[serde(default)]
    pub bin: bool,
    #[serde(default)]
    pub desc: String,
    /// 缺失时追加的提示行，给下一步命令用。
    #[serde(default)]
    pub hint: Vec<String>,
}

impl InputSpec {
    fn validate(&self, name: &str) -> Result<()> {
        if name.is_empty() {
            bail!("domain 里有空的输入名");
        }
        if self.flag.is_empty() {
            bail!("domain.{name}.flag 不能为空");
        }
        if !self
            .flag
            .chars()
            .all(|c| c.is_ascii_lowercase() || c.is_ascii_digit() || c == '-')
        {
            bail!("domain.{name}.flag={} 只能用小写字母、数字和 -", self.flag);
        }
        if !matches!(self.kind.as_str(), "path" | "dir" | "file") {
            bail!("domain.{name}.kind={} 只能是 path / dir / file", self.kind);
        }
        Ok(())
    }
}

pub struct Frankenphp {
    pub inputs: BTreeMap<String, InputSpec>,
}

impl Frankenphp {
    pub fn new(product: &Target) -> Result<Self> {
        let value = product
            .domain
            .as_ref()
            .ok_or_else(|| anyhow::anyhow!("product:{} 缺少 domain 声明", product.id()))?;
        let inputs: BTreeMap<String, InputSpec> = serde_json::from_value(value.clone())
            .with_context(|| format!("product:{} 的 domain 不合法", product.id()))?;
        let mut flags: BTreeMap<&str, &str> = BTreeMap::new();
        for (name, input) in &inputs {
            input.validate(name)?;
            if let Some(previous) = flags.insert(&input.flag, name) {
                bail!(
                    "product:{} 的 domain 里 {previous} 和 {name} 都用了 --{}",
                    product.id(),
                    input.flag
                );
            }
        }
        Ok(Self { inputs })
    }

    /// 输入名 -> 检查；只有 php_path 有专属规则。
    pub fn validate_input(&self, name: &str, value: &str) -> Result<()> {
        match name {
            "php_path" => self.check_php_tree(Path::new(value)),
            _ => Ok(()),
        }
    }

    fn check_php_tree(&self, tree: &Path) -> Result<()> {
        let php_config = tree.join("bin/php-config");
        executable(&php_config)
            .with_context(|| format!("php-path 下没有可执行的 {}", php_config.display()))?;
        let php = tree.join("bin/php");
        executable(&php).with_context(|| format!("php-path 下没有可执行的 {}", php.display()))?;

        if embed_library(tree).is_none() {
            bail!(
                "PHP 没有 embed：缺 {} 或 {}；用 --sapi cli,embed（shared）或 \
                 cli,embed-static（static）重装",
                tree.join("lib/libphp.so").display(),
                tree.join("lib/libphp.a").display()
            );
        }

        let version = command_text(&php_config, &["--version"])
            .with_context(|| format!("跑不了 {} --version", php_config.display()))?;
        let version = version.trim();
        let current = version
            .split_whitespace()
            .next()
            .filter(|item| !item.is_empty())
            .unwrap_or(version);
        if crate::version::compare_to_bound(current, "8.2") == std::cmp::Ordering::Less {
            bail!("FrankenPHP 需要 PHP >= 8.2，当前是 {current}");
        }

        let info =
            command_text(&php, &["-i"]).with_context(|| format!("跑不了 {} -i", php.display()))?;
        if !info.contains("Thread Safety => enabled") {
            bail!("FrankenPHP 需要 ZTS PHP；用 --thread-safety zts 重装");
        }
        Ok(())
    }
}

/// PHP 树里的 embed 库：优先 shared，其次 static。
fn embed_library(tree: &Path) -> Option<PathBuf> {
    let shared = tree.join("lib/libphp.so");
    if shared.is_file() {
        return Some(shared);
    }
    let static_ = tree.join("lib/libphp.a");
    static_.is_file().then_some(static_)
}

fn executable(path: &Path) -> Result<()> {
    let meta = std::fs::metadata(path).with_context(|| format!("读不到 {}", path.display()))?;
    if !meta.is_file() || meta.permissions().mode() & 0o111 == 0 {
        bail!("{} 不是可执行文件", path.display());
    }
    Ok(())
}

fn command_text(program: &Path, args: &[&str]) -> Result<String> {
    let output = Command::new(program)
        .args(args)
        .output()
        .with_context(|| format!("执行不了 {}", program.display()))?;
    if !output.status.success() {
        let stderr = String::from_utf8_lossy(&output.stderr);
        bail!(
            "{} {} 失败（退出码 {}）：{}",
            program.display(),
            args.join(" "),
            output.status,
            stderr.trim()
        );
    }
    Ok(String::from_utf8_lossy(&output.stdout).into_owned())
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn unknown_input_only_checks_known_names() {
        let domain = Frankenphp {
            inputs: BTreeMap::new(),
        };
        domain.validate_input("other", "/nonexistent").unwrap();
    }

    #[test]
    fn embed_library_prefers_shared_then_static() {
        let root = std::env::temp_dir().join(format!("phprt-embed-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&root);
        std::fs::create_dir_all(root.join("lib")).unwrap();

        assert!(embed_library(&root).is_none());

        std::fs::write(root.join("lib/libphp.a"), b"").unwrap();
        assert_eq!(embed_library(&root), Some(root.join("lib/libphp.a")));

        std::fs::write(root.join("lib/libphp.so"), b"").unwrap();
        assert_eq!(embed_library(&root), Some(root.join("lib/libphp.so")));

        let _ = std::fs::remove_dir_all(&root);
    }
}
