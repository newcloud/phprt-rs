//! 领域层：产品专属行为的家。
//!
//! 通用层按产品 `name` 路由到这里；`domain` 段里写什么、怎么解释，只有对应
//! 模块知道。通用层只负责「有哪些段」（段名）和接线。

pub mod nginx;
pub mod php;

use std::collections::BTreeMap;

use anyhow::{Result, bail};

use crate::bundle::Bundle;
use crate::recipe::{BuildTarget, CheckFail, Registry, Target, TargetSelection};

/// 当前产品的领域层。
pub enum Domain<'a> {
    Php(php::Php<'a>),
    Nginx(nginx::Nginx<'a>),
    Generic,
}

impl<'a> Domain<'a> {
    /// 产品在这个段里声明的条目；没有这个段返回 `None`。
    pub fn entries(&self, section: &str) -> Option<&BTreeMap<String, BuildTarget>> {
        match self {
            Domain::Php(php) => php.entries(section),
            Domain::Nginx(nginx) => nginx.entries(section),
            Domain::Generic => None,
        }
    }

    /// 各段自己校验条目字段；加载期调用一次。
    pub fn validate(&self) -> Result<()> {
        match self {
            Domain::Php(php) => php.validate(),
            Domain::Nginx(nginx) => nginx.validate(),
            Domain::Generic => Ok(()),
        }
    }

    /// 产品声明的段名。
    pub fn sections(&self) -> Vec<&'static str> {
        match self {
            Domain::Php(php) => php.sections(),
            Domain::Nginx(nginx) => nginx.sections(),
            Domain::Generic => Vec::new(),
        }
    }

    /// bundle 里 `[段名] default` 的条目名列表；没写返回空。
    pub fn section_default(&self, bundle: &Bundle, section: &str) -> Result<Vec<String>> {
        let Some(value) = bundle.domain.get(section) else {
            return Ok(Vec::new());
        };
        let table = value
            .as_table()
            .ok_or_else(|| anyhow::anyhow!("bundle 的 [{section}] 必须是表"))?;
        for key in table.keys() {
            if key != "default" {
                bail!("bundle 的 [{section}] 只支持 default；未知键 {key}");
            }
        }
        let Some(value) = table.get("default") else {
            return Ok(Vec::new());
        };
        let list = value
            .as_array()
            .ok_or_else(|| anyhow::anyhow!("bundle 的 [{section}] default 必须是数组"))?;
        let mut out = Vec::new();
        for item in list {
            let name = item
                .as_str()
                .ok_or_else(|| anyhow::anyhow!("bundle 的 [{section}] default 里必须是字符串"))?;
            if name.is_empty() {
                bail!("bundle 的 [{section}] default 里有空名字");
            }
            if out.iter().any(|item: &String| item == name) {
                bail!("bundle 的 [{section}] default 重复: {name}");
            }
            out.push(name.to_owned());
        }
        Ok(out)
    }

    /// 产品声明的 thread_safety 段。
    pub fn thread_safety(&self) -> Option<&php::ThreadSafety> {
        match self {
            Domain::Php(php) => php.domain.thread_safety.as_ref(),
            Domain::Nginx(_) | Domain::Generic => None,
        }
    }

    /// bundle 的 `[thread_safety] default`；没写返回空串。
    pub fn thread_safety_default(&self, bundle: &Bundle) -> Result<String> {
        match self {
            Domain::Php(php) => php.thread_safety_default(bundle),
            Domain::Nginx(_) | Domain::Generic => Ok(String::new()),
        }
    }

    /// 选中值对应的 configure 参数。
    pub fn thread_safety_flags(&self, value: &str) -> Result<Vec<String>> {
        match self {
            Domain::Php(php) => php.thread_safety_flags(value),
            Domain::Nginx(_) | Domain::Generic => Ok(Vec::new()),
        }
    }
}

/// 本次线程模型：CLI > state > bundle 默认值。
pub fn effective_thread_safety(
    reg: &Registry,
    bundle: &Bundle,
    state: &str,
    cli: Option<&str>,
) -> Result<String> {
    let product = reg.product_any()?;
    let domain = for_product(product)?;
    let Some(ts) = domain.thread_safety() else {
        if cli.is_some_and(|value| !value.is_empty()) || !state.is_empty() {
            bail!(
                "{} 没有声明 thread_safety 段，不能使用 --thread-safety",
                product.id()
            );
        }
        return Ok(String::new());
    };

    let value = if let Some(cli) = cli {
        if cli.is_empty() {
            bail!("--thread-safety 不能是空值");
        }
        cli.to_owned()
    } else if !state.is_empty() {
        state.to_owned()
    } else {
        let default = domain.thread_safety_default(bundle)?;
        if default.is_empty() {
            bail!(
                "{} 声明了 thread_safety，但 bundle 没有 [thread_safety] default；\
                 用 --thread-safety 显式选择，或在 bundles/<产品>/<系列>.toml 里补默认值",
                product.id()
            );
        }
        default
    };

    if !ts.support.iter().any(|item| item == &value) {
        bail!(
            "{} 的 --thread-safety={value} 不受支持（支持：{}）",
            product.id(),
            ts.support.join(", ")
        );
    }
    Ok(value)
}

/// 按产品名选择领域层实现。
pub fn for_product(product: &Target) -> Result<Domain<'_>> {
    match product.name.as_str() {
        "php" => Ok(Domain::Php(php::Php::new(product)?)),
        "nginx" => Ok(Domain::Nginx(nginx::Nginx::new(product)?)),
        // 有 domain 声明却没有解读者 → 报错，不能静默当通用产品
        _ if product.domain.is_some() => {
            bail!("{} 声明了 domain，但没有对应的领域层解读者", product.id())
        }
        _ => Ok(Domain::Generic),
    }
}

/// 把线程模型注入当前产品，供 plan / build / state 使用。
pub fn apply_thread_safety(reg: &mut Registry, value: &str) -> Result<()> {
    let product_id = reg.product_any()?.id();
    let product = reg
        .targets
        .get_mut(&product_id)
        .expect("product 目标刚刚检查过");
    product.selected_thread_safety = value.to_owned();
    Ok(())
}

/// 选中的条目必须覆盖每个条目的 `requires`。
///
/// `section` 是段名（`sapi`），只用于错误信息里的命令行示例。
pub fn check_requires(
    product: &Target,
    section: &str,
    entries: &BTreeMap<String, BuildTarget>,
    selected: &TargetSelection,
) -> Result<()> {
    for name in selected.keys() {
        let Some(entry) = entries.get(name) else {
            continue;
        };
        for required in &entry.requires {
            if selected.contains_key(required) {
                continue;
            }
            let current = crate::sections::canonical(selected);
            let mut message = format!(
                "{}@{} --{section}={current} 不满足依赖：{name} 需要 {required}",
                product.name, product.series
            );
            if let Some(CheckFail::ErrorMsg { text }) = &entry.on_fail {
                message.push_str(&format!("\n        {text}"));
            }
            bail!(message);
        }
    }
    Ok(())
}

/// bundle 的段默认值必须对应产品声明过的段名。
pub fn check_bundle(reg: &Registry, bundle: &Bundle) -> Result<()> {
    let product = reg.product_any()?;
    let domain = for_product(product)?;
    let sections = domain.sections();
    for key in bundle.domain.keys() {
        if !sections.contains(&key.as_str()) {
            let available = if sections.is_empty() {
                "无".to_owned()
            } else {
                sections.join(", ")
            };
            bail!(
                "bundle 的 [{key}] 在 {} 的 domain 里没有对应段（可用：{available}）",
                product.id()
            );
        }
    }
    Ok(())
}
