//! `packages/install-tools.toml`：phprt 安装阶段自己使用的工具。
//!
//! 这些工具不属于任何产品（例如改写 rpath 用的 patchelf），package 里不声明。
//! 解析规则和产品 profile 的 `tool(...)` 相同，只挂在产品节点上。

use std::fs;
use std::path::Path;

use anyhow::{Context, Result, anyhow, bail};

use crate::recipe::ToolSpec;

pub const FILE_NAME: &str = "install-tools.toml";

#[derive(Debug, Clone, Default)]
pub struct Table {
    pub tools: Vec<ToolSpec>,
}

impl Table {
    /// 读取并严格校验；文件不存在报错：它是 phprt 运行必需的声明。
    pub fn load(path: &Path) -> Result<Self> {
        let text =
            fs::read_to_string(path).with_context(|| format!("读不到 {}", path.display()))?;
        let value: toml::Value =
            toml::from_str(&text).with_context(|| format!("{} 不是合法的 TOML", path.display()))?;
        Self::parse(&value, path)
    }

    fn parse(value: &toml::Value, path: &Path) -> Result<Self> {
        let at = path.display().to_string();
        let table = value
            .as_table()
            .ok_or_else(|| anyhow!("{at} 的顶层必须是表"))?;
        only_keys(table, &["tools"], &at, "顶层")?;
        let list = table
            .get("tools")
            .ok_or_else(|| anyhow!("{at} 缺少 tools"))?
            .as_array()
            .ok_or_else(|| anyhow!("{at} 的 tools 必须是数组"))?;
        let mut tools = Vec::new();
        for item in list {
            tools.push(parse_tool(item, &at, "tools")?);
        }
        crate::recipe::validate_tool_specs(&tools, &at)?;
        Ok(Self { tools })
    }
}

fn parse_tool(value: &toml::Value, at: &str, label: &str) -> Result<ToolSpec> {
    let item = value
        .as_table()
        .ok_or_else(|| anyhow!("{at} 的 {label}.tools 里每一项必须是表"))?;
    let label = label.to_owned();
    only_keys(item, &["name", "min", "max", "probe"], at, &label)?;
    let text = |key: &str| -> Result<String> {
        match item.get(key) {
            None => Ok(String::new()),
            Some(value) => value
                .as_str()
                .map(str::to_owned)
                .ok_or_else(|| anyhow!("{at} 的 {label}.{key} 必须是字符串")),
        }
    };
    let name = text("name")?;
    if name.is_empty() {
        bail!("{at} 的 {label} 里有一项缺少 name");
    }
    let probe = match item.get("probe") {
        None => vec!["--version".to_owned()],
        Some(value) => value
            .as_array()
            .ok_or_else(|| anyhow!("{at} 的 {label}.probe 必须是字符串数组"))?
            .iter()
            .map(|arg| {
                arg.as_str()
                    .map(str::to_owned)
                    .ok_or_else(|| anyhow!("{at} 的 {label}.probe 必须是字符串数组"))
            })
            .collect::<Result<_>>()?,
    };
    Ok(ToolSpec {
        name,
        min: text("min")?,
        max: text("max")?,
        probe,
        feature_checks: Vec::new(),
        features: Vec::new(),
    })
}

fn only_keys(table: &toml::Table, allowed: &[&str], at: &str, label: &str) -> Result<()> {
    for key in table.keys() {
        if !allowed.contains(&key.as_str()) {
            bail!(
                "{at} 的 {label} 里有未知字段 {key}（允许：{}）",
                allowed.join("、")
            );
        }
    }
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::*;

    fn parse(text: &str) -> Result<Table> {
        let value: toml::Value = toml::from_str(text).unwrap();
        Table::parse(&value, Path::new("install-tools.toml"))
    }

    #[test]
    fn parses_tools() {
        let table = parse("tools = [{ name = \"patchelf\", min = \"0.13\" }]\n").unwrap();
        assert_eq!(table.tools.len(), 1);
        assert_eq!(table.tools[0].name, "patchelf");
        assert_eq!(table.tools[0].min, "0.13");
        assert_eq!(table.tools[0].probe, vec!["--version"]);
    }

    #[test]
    fn rejects_unknown_fields() {
        let err = parse("tools = []\nextra = 1\n").unwrap_err();
        assert!(format!("{err:#}").contains("未知字段 extra"), "{err:#}");
        let err = parse("tools = [{ name = \"p\", bad = \"x\" }]\n").unwrap_err();
        assert!(format!("{err:#}").contains("未知字段 bad"), "{err:#}");
        let err = parse("").unwrap_err();
        assert!(format!("{err:#}").contains("缺少 tools"), "{err:#}");
    }

    #[test]
    fn rejects_compilers_and_bad_versions() {
        let err = parse("tools = [{ name = \"gcc\" }]\n").unwrap_err();
        assert!(format!("{err:#}").contains("编译器"), "{err:#}");
        let err = parse("tools = [{ name = \"p\", min = \"x\" }]\n").unwrap_err();
        assert!(format!("{err:#}").contains("不是数字点分版本"), "{err:#}");
    }

    #[test]
    fn missing_file_is_an_error() {
        let err = Table::load(Path::new("/nonexistent/install-tools.toml")).unwrap_err();
        assert!(format!("{err:#}").contains("读不到"), "{err:#}");
    }
}
