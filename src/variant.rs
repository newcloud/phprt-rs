use std::collections::{BTreeMap, BTreeSet};

use anyhow::{Result, bail};
use serde::{Deserialize, Serialize};

use crate::recipe::{Kind, Registry, Selection, Target};

/// 依赖的构建变体：一个前缀里只有一种库。
#[derive(Clone, Copy, Debug, PartialEq, Eq, PartialOrd, Ord, Hash, Serialize, Deserialize)]
#[serde(rename_all = "lowercase")]
pub enum Variant {
    Shared,
    Static,
}

impl Variant {
    pub fn as_str(self) -> &'static str {
        match self {
            Variant::Shared => "shared",
            Variant::Static => "static",
        }
    }

    pub fn parse(text: &str) -> Option<Self> {
        match text {
            "shared" => Some(Variant::Shared),
            "static" => Some(Variant::Static),
            _ => None,
        }
    }
}

impl std::fmt::Display for Variant {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.write_str(self.as_str())
    }
}

/// 每个 dep 被哪些 link unit 请求、各要哪个变体。
///
/// key 是依赖槽名；value 是 `变体 -> 请求它的 unit 说明`，只用于报错。
pub type Requests = BTreeMap<String, BTreeMap<Variant, String>>;

/// 一个 dep 是否声明了某个变体。
///
/// 没有 Build Flow 的 dep 只有固定产物，不区分变体。
pub fn supports(target: &Target, variant: Variant) -> bool {
    match &target.build {
        Some(flow) => flow.build_type(variant.as_str()).is_some(),
        None => true,
    }
}

/// dep 声明的变体集合。
pub fn declared(target: &Target) -> BTreeSet<Variant> {
    match &target.build {
        Some(flow) => [Variant::Shared, Variant::Static]
            .into_iter()
            .filter(|variant| flow.build_type(variant.as_str()).is_some())
            .collect(),
        None => BTreeSet::new(),
    }
}

/// 一个节点要用的具体变体：优先用请求的；dep 只声明另一种时用它。
///
/// 只声明一种变体是 recipe 的显式选择（例如 libxcrypt 只提供 .a），
/// 不算静默 fallback；两种都没声明才是错误。
pub fn resolve(requests: &Requests, name: &str, preferred: Variant) -> Option<Variant> {
    let items = requests.get(name)?;
    if items.contains_key(&preferred) {
        return Some(preferred);
    }
    items.keys().next().copied()
}

/// 按变体复制一份 dep：只改 `variant`，recipe 本身不动。
pub fn target_for_variant(target: &Target, variant: Variant) -> Result<Target> {
    if !supports(target, variant) {
        bail!(
            "dep:{} 没有 {} 变体，不能按 {} 构建",
            target.name,
            variant,
            variant
        );
    }
    let mut out = target.clone();
    out.variant = Some(variant);
    Ok(out)
}

/// 某个 dep 需要的变体集合。
pub fn variants_of(requests: &Requests, name: &str) -> BTreeSet<Variant> {
    requests
        .get(name)
        .map(|items| items.keys().copied().collect())
        .unwrap_or_default()
}

/// 主 link unit 的变体。
pub fn main_variant(static_link: bool) -> Variant {
    if static_link {
        Variant::Static
    } else {
        Variant::Shared
    }
}

/// 节点自身的链接变体：主 unit 跟随静态意向，独立组件恒为 shared。
pub fn unit_variant(
    reg: &Registry,
    sel: &Selection,
    target: &Target,
    main: Variant,
) -> Result<Variant> {
    if target.kind == Kind::Component {
        let mode = sel.mode_of(target);
        if reg.product_mode(target, &mode)?.strategy_kind()? == crate::recipe::Strategy::Standalone
        {
            return Ok(Variant::Shared);
        }
    }
    Ok(main)
}
