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

/// 依赖条目的构建变体；`None` 表示这个 dep 不区分变体，只构建一次。
///
/// 例如纯 Lua 数据包：没有 `.a` / `.so`，谈不上静态还是动态。
pub type DepVariant = Option<Variant>;

/// dep 在构建计划和 opt 存储里的键：名字 + 变体。
pub type DepKey = (String, DepVariant);

/// 每个 dep 被哪些 link unit 请求、各要哪个变体。
///
/// key 是依赖槽名；value 是 `变体 -> 请求它的 unit 说明`，只用于报错。
/// 不区分变体的 dep 只有一条 `None`。
pub type Requests = BTreeMap<String, BTreeMap<DepVariant, String>>;

/// 一个 dep 是否声明了某个变体。
///
/// 没有 Build Flow 的 dep 只有固定产物，不区分变体。
pub fn supports(target: &Target, variant: Variant) -> bool {
    match &target.build {
        Some(flow) => flow.build_type(variant.as_str()).is_some(),
        None => true,
    }
}

/// dep 声明的变体集合；空集合表示不区分变体。
pub fn declared(target: &Target) -> BTreeSet<Variant> {
    match &target.build {
        Some(flow) => [Variant::Shared, Variant::Static]
            .into_iter()
            .filter(|variant| flow.build_type(variant.as_str()).is_some())
            .collect(),
        None => BTreeSet::new(),
    }
}

/// 约束允许的变体：dep 声明的变体里去掉被禁止的那些。
pub fn allowed_variants(target: &Target, forbidden: &[Variant]) -> BTreeSet<Variant> {
    declared(target)
        .into_iter()
        .filter(|variant| !forbidden.contains(variant))
        .collect()
}

/// 一个节点要用的具体变体：优先用请求的；dep 只声明另一种时用它。
///
/// 只声明一种变体是 recipe 的显式选择（例如 libxcrypt 只提供 .a），
/// 不算静默 fallback；两种都没声明表示不区分变体，按 `None` 处理。
pub fn resolve(requests: &Requests, name: &str, preferred: DepVariant) -> Option<DepVariant> {
    let items = requests.get(name)?;
    if items.contains_key(&preferred) {
        return Some(preferred);
    }
    items.keys().next().copied()
}

/// 按变体复制一份 dep：只改 `variant`，recipe 本身不动。
pub fn target_for_variant(target: &Target, variant: DepVariant) -> Result<Target> {
    let mut out = target.clone();
    match variant {
        Some(variant) => {
            if !supports(target, variant) {
                bail!(
                    "dep:{} 没有 {} 变体，不能按 {} 构建",
                    target.name,
                    variant,
                    variant
                );
            }
            out.variant = Some(variant);
        }
        // 不区分变体：按原样建一次，build.json 里的变体留空。
        None => out.variant = None,
    }
    Ok(out)
}

/// 某个 dep 需要的变体集合。
pub fn variants_of(requests: &Requests, name: &str) -> BTreeSet<DepVariant> {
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

/// 本次选择里生效的一条约束，记录声明方、方向、事实和原因。
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Rule {
    /// 规则标识。
    pub id: String,
    /// 被约束的依赖槽名。
    pub dep: String,
    /// 方向：目前只有 `parent`。
    pub unit: String,
    /// 不允许的链接方式。
    pub variant: Variant,
    /// 声明这条约束的组件名。
    pub by: String,
    /// 声明生效的挂载方式。
    pub mode: String,
    /// 可选的用户可读原因；为空时由报错改用 `recipe`。
    pub reason: String,
    /// 声明这条约束的 recipe 文件路径；`reason` 为空时进报错。
    pub recipe: String,
}

/// 约束方向的中文说明。
pub fn unit_label(unit: &str) -> &str {
    match unit {
        "parent" => "父产品主 unit",
        other => other,
    }
}

/// 收集本次选择里生效的链接约束：组件的最终 mode 等于 `when.mode`。
///
/// 只读声明和本次选择，不看变体请求；同一事实被多个组件声明时保留每一条，
/// 按 `(dep, id)` 排序，报错时取第一条。字段形状和依赖槽已由 recipe 加载期与
/// registry 组装期校验，这里不再解析 dep。
pub fn active_conflicts(sel: &Selection, order: &[&Target]) -> Vec<Rule> {
    let mut out = Vec::new();
    for target in order.iter().filter(|t| t.kind == Kind::Component) {
        if target.constraints.is_empty() {
            continue;
        }
        let mode = sel.mode_of(target);
        for rule in &target.constraints {
            if rule.when.mode != mode || !rule.fact.thread_safety.is_empty() {
                continue;
            }
            let Some(variant) = Variant::parse(&rule.fact.variant) else {
                continue;
            };
            out.push(Rule {
                id: rule.id.clone(),
                dep: rule.fact.dep.clone(),
                unit: rule.fact.unit.clone(),
                variant,
                by: target.name.clone(),
                mode: mode.clone(),
                reason: rule.reason.clone(),
                recipe: target.recipe.clone(),
            });
        }
    }
    out.sort_by(|a, b| a.dep.cmp(&b.dep).then_with(|| a.id.cmp(&b.id)));
    out
}

/// 本次选择里生效的线程模型约束：组件禁止父产品使用 `fact.thread_safety`。
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct ThreadSafetyRule {
    /// 规则标识。
    pub id: String,
    /// 不允许的父产品线程模型值。
    pub value: String,
    /// 声明这条约束的组件名。
    pub by: String,
    /// 声明生效的挂载方式。
    pub mode: String,
    /// 可选原因；为空时由报错改用 `recipe`。
    pub reason: String,
    /// 声明这条约束的 recipe 文件路径。
    pub recipe: String,
}

/// 收集本次选择里生效的线程模型约束。
///
/// 按 `(value, id)` 排序，同一条规则命中时只报第一条；字段形状和产品
/// thread_safety 支持范围已由 recipe 加载期与 registry 组装期校验。
pub fn active_thread_safety_conflicts(sel: &Selection, order: &[&Target]) -> Vec<ThreadSafetyRule> {
    let mut out = Vec::new();
    for target in order.iter().filter(|t| t.kind == Kind::Component) {
        if target.constraints.is_empty() {
            continue;
        }
        let mode = sel.mode_of(target);
        for rule in &target.constraints {
            if rule.when.mode != mode || rule.fact.thread_safety.is_empty() {
                continue;
            }
            out.push(ThreadSafetyRule {
                id: rule.id.clone(),
                value: rule.fact.thread_safety.clone(),
                by: target.name.clone(),
                mode: mode.clone(),
                reason: rule.reason.clone(),
                recipe: target.recipe.clone(),
            });
        }
    }
    out.sort_by(|a, b| a.value.cmp(&b.value).then_with(|| a.id.cmp(&b.id)));
    out
}
