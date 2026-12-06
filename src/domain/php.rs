//! php 的领域层：SAPI 目标与线程模型。

use std::collections::BTreeMap;

use anyhow::{Context, Result, bail};
use serde::Deserialize;

use crate::bundle::Bundle;
use crate::recipe::{BuildTarget, Target};

#[derive(Debug, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct PhpDomain {
    /// SAPI 目标：名字 -> 编译参数、产物、校验命令。
    pub sapi: BTreeMap<String, BuildTarget>,
    /// 线程模型：支持哪些值，每个值加哪些参数。
    #[serde(default)]
    pub thread_safety: Option<ThreadSafety>,
}

/// 线程模型声明。
///
/// 形状是 `{"support": ["nts", "zts"], "nts": {"flags": []}, "zts": {"flags": [...]}}`：
/// `support` 列可选值，其余键是同名的取值条目。
#[derive(Debug, Clone, Deserialize)]
pub struct ThreadSafety {
    pub support: Vec<String>,
    #[serde(flatten)]
    pub values: BTreeMap<String, ThreadSafetyValue>,
}

#[derive(Debug, Clone, Default, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct ThreadSafetyValue {
    /// 选中这个值时追加的 configure 参数。
    #[serde(default)]
    pub flags: Vec<String>,
}

/// 允许出现在 Bundle `[target...]` 覆盖里的 domain 段字段（`<段>.default`）。
///
/// 平台覆盖的字段白名单在 bundle 解析期就要用，那时还没有具体 `Target`，
/// 所以按产品静态声明；段语义仍由 `sections()` / `section_default` 解释。
pub const TARGET_SECTION_FIELDS: &[&str] = &["sapi", "thread_safety"];

/// 解析后的 php 领域层声明。
pub struct Php<'a> {
    pub product: &'a Target,
    pub domain: PhpDomain,
}

impl<'a> Php<'a> {
    pub fn new(product: &'a Target) -> Result<Self> {
        if product.domain.is_none() {
            bail!("product:{} 缺少 domain 声明", product.id());
        }
        Ok(Self {
            product,
            domain: parse(product)?,
        })
    }

    /// 段名到命令行参数名的映射由通用层统一处理；这里只声明有哪些段。
    pub fn sections(&self) -> Vec<&'static str> {
        let mut out = vec!["sapi"];
        if self.domain.thread_safety.is_some() {
            out.push("thread_safety");
        }
        out
    }

    /// 在这个段里声明的条目；php 目前只有 sapi。
    pub fn entries(&self, section: &str) -> Option<&BTreeMap<String, BuildTarget>> {
        match section {
            "sapi" => Some(&self.domain.sapi),
            _ => None,
        }
    }

    /// bundle 的 `[thread_safety] default`；没写返回空串。
    pub fn thread_safety_default(&self, bundle: &Bundle) -> Result<String> {
        let Some(value) = bundle.domain.get("thread_safety") else {
            return Ok(String::new());
        };
        let table = value.as_table().ok_or_else(|| {
            anyhow::anyhow!("bundle {} 的 [thread_safety] 必须是表", self.product.id())
        })?;
        for key in table.keys() {
            if key != "default" {
                bail!(
                    "bundle {} 的 [thread_safety] 只支持 default；未知键 {key}",
                    self.product.id()
                );
            }
        }
        let Some(value) = table.get("default") else {
            return Ok(String::new());
        };
        let value = value.as_str().ok_or_else(|| {
            anyhow::anyhow!(
                "bundle {} 的 [thread_safety] default 必须是字符串",
                self.product.id()
            )
        })?;
        if value.is_empty() {
            bail!(
                "bundle {} 的 [thread_safety] default 是空的",
                self.product.id()
            );
        }
        Ok(value.to_owned())
    }

    /// 本次线程模型对应的 configure 参数；产品没有这个段时为空。
    pub fn thread_safety_flags(&self, value: &str) -> Result<Vec<String>> {
        let Some(ts) = &self.domain.thread_safety else {
            return Ok(Vec::new());
        };
        let Some(entry) = ts.values.get(value) else {
            return Ok(Vec::new());
        };
        Ok(entry.flags.clone())
    }

    /// 条目自己的字段校验；名字和段内的交叉检查在加载期做完。
    pub fn validate(&self) -> Result<()> {
        for (name, target) in &self.domain.sapi {
            if !crate::recipe::is_target_name(name) {
                bail!(
                    "product:{} 的 sapi 名 {name} 只允许字母、数字、- 和 _",
                    self.product.name
                );
            }
            target.validate(&format!("product:{}", self.product.name), name)?;
        }
        if let Some(ts) = &self.domain.thread_safety {
            validate_thread_safety(ts, &format!("product:{}", self.product.name))?;
        }
        crate::domain::validate_conflict_refs(
            &self.domain.sapi,
            &format!("product:{}", self.product.name),
            "sapi",
        )?;
        Ok(())
    }
}

fn validate_thread_safety(ts: &ThreadSafety, at: &str) -> Result<()> {
    if ts.support.is_empty() {
        bail!("{at} 的 thread_safety.support 不能为空");
    }
    let mut seen = std::collections::BTreeSet::new();
    for value in &ts.support {
        if !crate::recipe::is_target_name(value) {
            bail!("{at} 的 thread_safety 值 {value} 只允许字母、数字、- 和 _");
        }
        if !seen.insert(value) {
            bail!("{at} 的 thread_safety.support 重复: {value}");
        }
        if !ts.values.contains_key(value) {
            bail!("{at} 的 thread_safety.support 里有 {value}，但没写 {value} 的参数");
        }
    }
    for value in ts.values.keys() {
        if !seen.contains(value) {
            bail!("{at} 的 thread_safety 写了 {value}，但它不在 support 里");
        }
    }
    Ok(())
}

fn parse(product: &Target) -> Result<PhpDomain> {
    #[derive(Deserialize)]
    struct PhpProduct {
        #[serde(flatten)]
        _base: Target,
        domain: PhpDomain,
    }

    let value = serde_json::to_value(product).context("序列化产品 recipe 失败")?;
    let parsed: PhpProduct = serde_json::from_value(value)
        .with_context(|| format!("product:{} 的 domain 不合法", product.name))?;
    Ok(parsed.domain)
}

#[cfg(test)]
mod tests {
    use super::*;

    fn ts(json: &str) -> ThreadSafety {
        serde_json::from_str(json).unwrap()
    }

    #[test]
    fn thread_safety_requires_one_entry_per_supported_value() {
        assert!(
            validate_thread_safety(&ts(r#"{"support":["nts","zts"],"nts":{},"zts":{}}"#), "x")
                .is_ok()
        );

        let err = validate_thread_safety(&ts(r#"{"support":["nts","zts"],"nts":{}}"#), "x")
            .unwrap_err()
            .to_string();
        assert!(err.contains("但没写 zts"), "{err}");

        let err = validate_thread_safety(&ts(r#"{"support":["nts"],"nts":{},"zts":{}}"#), "x")
            .unwrap_err()
            .to_string();
        assert!(err.contains("不在 support 里"), "{err}");

        let err = validate_thread_safety(&ts(r#"{"support":[]}"#), "x")
            .unwrap_err()
            .to_string();
        assert!(err.contains("不能为空"), "{err}");
    }
}
