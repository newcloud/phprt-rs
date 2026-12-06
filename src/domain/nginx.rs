//! nginx 的领域层：可选的编译模块。

use std::collections::BTreeMap;

use anyhow::{Context, Result, bail};
use serde::Deserialize;

use crate::recipe::{BuildTarget, Target};

#[derive(Debug, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct NginxDomain {
    /// 可选模块：名字 -> 选中时追加的 configure 参数。
    pub modules: BTreeMap<String, BuildTarget>,
}

/// 允许出现在 Bundle `[target...]` 覆盖里的 domain 段字段（`<段>.default`）。
/// 与 `sections()` 对应；白名单在 bundle 解析期按产品静态声明。
pub const TARGET_SECTION_FIELDS: &[&str] = &["modules"];

pub struct Nginx<'a> {
    pub product: &'a Target,
    pub domain: NginxDomain,
}

impl<'a> Nginx<'a> {
    pub fn new(product: &'a Target) -> Result<Self> {
        if product.domain.is_none() {
            bail!("product:{} 缺少 domain 声明", product.id());
        }
        Ok(Self {
            product,
            domain: parse(product)?,
        })
    }

    pub fn sections(&self) -> Vec<&'static str> {
        vec!["modules"]
    }

    pub fn entries(&self, section: &str) -> Option<&BTreeMap<String, BuildTarget>> {
        match section {
            "modules" => Some(&self.domain.modules),
            _ => None,
        }
    }

    pub fn validate(&self) -> Result<()> {
        for (name, target) in &self.domain.modules {
            if !crate::recipe::is_target_name(name) {
                bail!(
                    "product:{} 的 modules 名 {name} 只允许字母、数字、- 和 _",
                    self.product.name
                );
            }
            target.validate(&format!("product:{}", self.product.name), name)?;
        }
        crate::domain::validate_conflict_refs(
            &self.domain.modules,
            &format!("product:{}", self.product.name),
            "modules",
        )?;
        Ok(())
    }
}

fn parse(product: &Target) -> Result<NginxDomain> {
    #[derive(Deserialize)]
    struct NginxProduct {
        #[serde(flatten)]
        _base: Target,
        domain: NginxDomain,
    }

    let value = serde_json::to_value(product).context("序列化产品 recipe 失败")?;
    let parsed: NginxProduct = serde_json::from_value(value)
        .with_context(|| format!("product:{} 的 domain 不合法", product.name))?;
    Ok(parsed.domain)
}
