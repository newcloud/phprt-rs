//! 依赖来源（managed / bundled / system）的解析、校验和 configure 注入。
//!
//! 来源能力写在消费边（`need(...)` 或裸字符串 managed-only 简写），默认值写在
//! bundle / state / CLI。非 managed 的槽等价于没有这个依赖：不选线、不加载 dep
//! recipe、不下载、不构建。
//!
//! Feature 的 `needs` 与顶层 `needs` 使用同一 Need 结构；只有激活的 Feature 才
//! 把它的来源约束和 `Need.configure` 贡献加入当前目标。

use std::collections::{BTreeMap, BTreeSet};

use anyhow::{Result, bail};

use crate::recipe::{DepSource, Kind, Need, NeedContribution, Registry, Target};

/// 一条激活的消费边：某个目标（base / feature）对依赖槽的来源能力声明。
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct NeedEdge {
    pub consumer: String,
    pub slot: String,
    pub owner: String,
    pub sources: BTreeSet<DepSource>,
}

fn parse_sources(consumer: &str, slot: &str, sources: &[String]) -> Result<BTreeSet<DepSource>> {
    if sources.is_empty() {
        bail!("{consumer} 的 need({slot}) 必须声明 sources");
    }
    let mut out = BTreeSet::new();
    for item in sources {
        let Some(source) = DepSource::parse(item) else {
            bail!(
                "{consumer} 的 need({slot}) 来源 {item} 不合法，只能是 managed / bundled / system"
            );
        };
        out.insert(source);
    }
    Ok(out)
}

/// 把一个 Need 声明转成消费边。
pub fn need_edge(consumer: &str, owner: &str, need: &Need) -> Result<NeedEdge> {
    let sources = match need.spec() {
        Some(spec) => parse_sources(consumer, need.slot(), &spec.sources)?,
        None => BTreeSet::from([DepSource::Managed]),
    };
    Ok(NeedEdge {
        consumer: consumer.to_owned(),
        slot: need.slot().to_owned(),
        owner: owner.to_owned(),
        sources,
    })
}

fn list_sources(sources: &BTreeSet<DepSource>) -> String {
    sources
        .iter()
        .map(|source| source.as_str())
        .collect::<Vec<_>>()
        .join(" / ")
}

fn describe_edges(edges: &[NeedEdge]) -> String {
    edges
        .iter()
        .map(|edge| {
            format!(
                "{}（{}，{}）",
                edge.consumer,
                edge.owner,
                list_sources(&edge.sources)
            )
        })
        .collect::<Vec<_>>()
        .join("、")
}

/// 对同一个逻辑槽的来源能力求交集并按显式默认值确定最终来源。
///
/// - 空交集报错，不自动改写；
/// - 显式默认值（bundle / state / CLI）必须落在交集内；
/// - 没有显式默认值时只有 managed 可以隐式采用；唯一的非 managed 来源必须显式
///   指定默认值，多个可用来源同样要求指定。
pub fn resolve_slot_source(
    slot: &str,
    edges: &[NeedEdge],
    explicit: Option<DepSource>,
) -> Result<DepSource> {
    let mut allowed: Option<BTreeSet<DepSource>> = None;
    for edge in edges {
        allowed = Some(match allowed {
            None => edge.sources.clone(),
            Some(current) => current.intersection(&edge.sources).copied().collect(),
        });
    }
    let allowed = allowed.unwrap_or_default();
    let consumers = describe_edges(edges);
    if allowed.is_empty() {
        bail!("{slot} 的来源约束互相冲突：{consumers}");
    }
    match explicit {
        Some(source) => {
            if !allowed.contains(&source) {
                bail!(
                    "{slot} 解析为 source:{source}，但 {consumers} 只接受 {}",
                    list_sources(&allowed)
                );
            }
            Ok(source)
        }
        None if allowed.len() == 1 => {
            let source = *allowed.iter().next().expect("刚刚判断只有一个");
            if source != DepSource::Managed {
                bail!(
                    "{slot} 只在 {consumers} 里声明了 source:{source}，但没有默认；\
                     请在 bundle [dep_sources] 或 --dep {slot}=source:{source} 指定"
                );
            }
            Ok(source)
        }
        None => bail!(
            "{slot} 有多个可用来源（{}），但没有默认；\
             请在 bundle [dep_sources] 或 --dep {slot}=source:<来源> 指定",
            list_sources(&allowed)
        ),
    }
}

/// 把产品 recipe 声明的来源集合补进 `sources`（旧 `recipes/` 路径使用）。
///
/// 迁移包由分阶段 Resolver 直接按已加载的 Need 声明求值来源。
pub fn infer_product_sources(
    metas: &[crate::recipe::RecipeMeta],
    product: &str,
    series: &str,
    sources: &mut BTreeMap<String, DepSource>,
) -> Result<()> {
    let Some(meta) = metas.iter().find(|meta| {
        meta.kind == Kind::Product && meta.name == product && meta.series.as_deref() == Some(series)
    }) else {
        return Ok(());
    };
    for (slot, allowed) in &meta.need_sources {
        let allowed = parse_sources(&meta.id(), slot, allowed)?;
        match sources.get(slot) {
            Some(current) if !allowed.contains(current) => bail!(
                "{} 的 {slot} 不接受 source:{current}（允许：{}）",
                meta.id(),
                list_sources(&allowed)
            ),
            Some(_) => {}
            None if allowed.len() == 1 => {
                let source = *allowed.iter().next().expect("刚刚判断只有一个");
                sources.insert(slot.clone(), source);
            }
            None => bail!(
                "{} 的 {slot} 允许 {}，但没有默认来源；请在 bundles/{product}/{series}.toml \
                 的 [dep_sources] 写 {slot} = \"<来源>\"，或用 --dep {slot}=source:<来源> 指定",
                meta.id(),
                list_sources(&allowed)
            ),
        }
    }
    Ok(())
}

fn active_feature_owned(
    target: &Target,
    sel: Option<&crate::recipe::Selection>,
    features: &BTreeMap<String, Vec<String>>,
    dep_defaults: &crate::plan::DepFeatureDefaults,
) -> Vec<String> {
    let mut out = Vec::new();
    match target.kind {
        Kind::Product => {
            for name in &target.selected_features {
                if target.features.contains_key(name) {
                    out.push(name.clone());
                }
            }
        }
        Kind::Component => {
            if let Some(selected) = sel.and_then(|sel| sel.features_of(target)) {
                for name in selected {
                    if target.features.contains_key(name) {
                        out.push(name.clone());
                    }
                }
            }
        }
        Kind::Dep => {
            let raw = features.get(&target.name).cloned().unwrap_or_default();
            for name in enabled_features(target, &raw, dep_defaults) {
                if target.features.contains_key(&name) {
                    out.push(name);
                }
            }
        }
        Kind::Tool => {}
    }
    out
}

fn active_needs(
    target: &Target,
    sel: Option<&crate::recipe::Selection>,
    features: &BTreeMap<String, Vec<String>>,
    dep_defaults: &crate::plan::DepFeatureDefaults,
) -> Vec<(String, Need)> {
    let mut out: Vec<(String, Need)> = Vec::new();
    let base: &[Need] = match &target.definition {
        Some(def) => &def.needs,
        None => &target.needs,
    };
    for need in base {
        out.push(("base".to_owned(), need.clone()));
    }
    // 旧路径的 Product 在加载期已把选中的 feature needs 并入 target.needs；
    // 新路径保留原始 BuildDefinition，从激活 Feature 中读取并保留归属。
    if target.definition.is_none() && target.kind == Kind::Product {
        return out;
    }
    for feature in active_feature_owned(target, sel, features, dep_defaults) {
        if let Some(def) = target.features.get(&feature) {
            for need in &def.needs {
                out.push((format!("feature.{feature}"), need.clone()));
            }
        }
    }
    out
}

fn active_needs_reg(
    reg: &Registry,
    target: &Target,
    sel: Option<&crate::recipe::Selection>,
    features: &BTreeMap<String, Vec<String>>,
    dep_defaults: &crate::plan::DepFeatureDefaults,
) -> Result<Vec<(String, Need)>> {
    if target.kind != Kind::Dep || target.definition.is_none() {
        return Ok(active_needs(target, sel, features, dep_defaults));
    }
    let mut out: Vec<(String, Need)> = Vec::new();
    if let Some(def) = &target.definition {
        for need in &def.needs {
            out.push(("base".to_owned(), need.clone()));
        }
    }
    let raw = features.get(&target.name).cloned().unwrap_or_default();
    let enabled = crate::plan::eval_dep_features(reg, target, &raw, dep_defaults)?;
    for name in enabled {
        if name.starts_with('-') {
            continue;
        }
        if let Some(feature) = target.features.get(&name) {
            for need in &feature.needs {
                out.push((format!("feature.{name}"), need.clone()));
            }
        }
    }
    Ok(out)
}

fn validate_inner(
    reg: Option<&Registry>,
    order: &[&Target],
    sel: &crate::recipe::Selection,
    sources: &BTreeMap<String, DepSource>,
    features: &BTreeMap<String, Vec<String>>,
    dep_defaults: &crate::plan::DepFeatureDefaults,
    cli_sources: &BTreeSet<String>,
) -> Result<()> {
    let mut edges: BTreeMap<String, Vec<NeedEdge>> = BTreeMap::new();

    for target in order {
        if target.kind == Kind::Tool {
            continue;
        }
        let needs = match reg {
            Some(reg) => active_needs_reg(reg, target, Some(sel), features, dep_defaults)?,
            None => active_needs(target, Some(sel), features, dep_defaults),
        };
        for (owner, need) in needs {
            let edge = need_edge(&target.id(), &owner, &need)?;
            edges.entry(edge.slot.clone()).or_default().push(edge);
        }
        // 旧路径的 dep_configure 隐式要求 managed-only 的消费边；新路径
        // dep_configure 只表示组件可集成某个已在 needs 声明的依赖，不再重复
        // 创建独立来源约束。
        if target.definition.is_none() {
            for dep in target.dep_configure.keys() {
                edges.entry(dep.clone()).or_default().push(NeedEdge {
                    consumer: target.id(),
                    slot: dep.clone(),
                    owner: "base".to_owned(),
                    sources: BTreeSet::from([DepSource::Managed]),
                });
            }
        }
    }

    for (slot, slot_edges) in &edges {
        let resolved = resolve_slot_source(slot, slot_edges, sources.get(slot).copied())?;
        let _ = resolved;
    }

    for slot in cli_sources {
        if !edges.contains_key(slot) {
            bail!("--dep {slot}=source:... 没有对应的消费边；当前方案没有用到这个槽");
        }
    }
    Ok(())
}

/// 校验最终来源对每条激活的消费边都成立。
pub fn validate(
    order: &[&Target],
    sel: &crate::recipe::Selection,
    sources: &BTreeMap<String, DepSource>,
    features: &BTreeMap<String, Vec<String>>,
    dep_defaults: &crate::plan::DepFeatureDefaults,
    cli_sources: &BTreeSet<String>,
) -> Result<()> {
    validate_inner(
        None,
        order,
        sel,
        sources,
        features,
        dep_defaults,
        cli_sources,
    )
}

/// 带 Registry 的校验入口：依赖 Feature 默认值按统一策略求值后再参与来源交集。
pub fn validate_with_registry(
    reg: &Registry,
    order: &[&Target],
    sel: &crate::recipe::Selection,
    sources: &BTreeMap<String, DepSource>,
    features: &BTreeMap<String, Vec<String>>,
    dep_defaults: &crate::plan::DepFeatureDefaults,
    cli_sources: &BTreeSet<String>,
) -> Result<()> {
    validate_inner(
        Some(reg),
        order,
        sel,
        sources,
        features,
        dep_defaults,
        cli_sources,
    )
}

fn enabled_features(
    target: &Target,
    raw: &[String],
    dep_defaults: &crate::plan::DepFeatureDefaults,
) -> BTreeSet<String> {
    let expr = crate::spec::FeatureExpr::parse(raw).unwrap_or_default();
    let mut out: BTreeSet<String> = expr.on.clone();
    if !expr.extend && !expr.is_unset() {
        return out;
    }
    let package = if target.package.is_empty() {
        target.name.as_str()
    } else {
        target.package.as_str()
    };
    if let Some(defaults) = dep_defaults.get(package) {
        for def in defaults.values() {
            if def.negative || expr.off.contains(&def.feature) {
                continue;
            }
            out.insert(def.feature.clone());
        }
    }
    out
}

/// 计算并保留当前目标的所有生效 Need 贡献。
fn collect_contributions(
    reg: &Registry,
    sel: Option<&crate::recipe::Selection>,
    features: &BTreeMap<String, Vec<String>>,
    dep_defaults: &crate::plan::DepFeatureDefaults,
    sources: &BTreeMap<String, DepSource>,
) -> Result<BTreeMap<String, Vec<NeedContribution>>> {
    let mut out = BTreeMap::new();
    for (id, target) in &reg.targets {
        if target.kind == Kind::Tool {
            continue;
        }
        let mut list = Vec::new();
        for (owner, need) in active_needs_reg(reg, target, sel, features, dep_defaults)? {
            let source = sources
                .get(need.slot())
                .copied()
                .unwrap_or(DepSource::Managed);
            let allowed = need.source_set();
            if !allowed.contains(&source) {
                // 旧路径会预加载闭包外节点；闭包内冲突由 validate 报错，这里不让
                // 未进入构建图的节点打断加载。新 Package 路径只加载闭包节点。
                if target.definition.is_some() {
                    bail!(
                        "{} 的 {}({}) 只接受 {}，但最终来源是 source:{source}",
                        id,
                        owner,
                        need.slot(),
                        list_sources(&allowed)
                    );
                }
                let arguments = need.configure_for(source);
                list.push(NeedContribution {
                    slot: need.slot().to_owned(),
                    owner,
                    source,
                    arguments,
                });
                continue;
            }
            let arguments = need.configure_for(source);
            list.push(NeedContribution {
                slot: need.slot().to_owned(),
                owner,
                source,
                arguments,
            });
        }
        out.insert(id.clone(), list);
    }
    Ok(out)
}

/// 把解析出的来源对应的 configure 参数追加到消费方（旧路径兼容入口）。
pub fn apply_configure(reg: &mut Registry, sources: &BTreeMap<String, DepSource>) -> Result<()> {
    apply_configure_full(reg, sources, None, &BTreeMap::new(), &BTreeMap::new())
}

/// 完整入口：保留 NeedContribution 归属，并按最终来源追加激活 Feature 的 Need 参数。
pub fn apply_configure_full(
    reg: &mut Registry,
    sources: &BTreeMap<String, DepSource>,
    sel: Option<&crate::recipe::Selection>,
    features: &BTreeMap<String, Vec<String>>,
    dep_defaults: &crate::plan::DepFeatureDefaults,
) -> Result<()> {
    let contributions = collect_contributions(reg, sel, features, dep_defaults, sources)?;
    let ids: Vec<String> = reg.targets.keys().cloned().collect();
    for id in ids {
        let list = contributions.get(&id).cloned().unwrap_or_default();
        let args: Vec<String> = list
            .iter()
            .flat_map(|contribution| contribution.arguments.iter().cloned())
            .collect();
        if !args.is_empty() {
            let target = reg.targets.get_mut(&id).expect("刚刚遍历过");
            if target.kind != Kind::Component && target.build.is_none() {
                bail!("{id} 声明了 need(configure=...)，但没有 build flow");
            }
            // 迁移包保留 NeedContribution 归属，由行为求值在最终 Ctx 中展开；
            // 旧路径继续把参数追加到扁平声明字段保持兼容。
            if target.definition.is_none() {
                target.declared_configure_mut().extend(args);
            }
        }
    }
    reg.need_contributions = contributions;
    reg.dep_sources = sources.clone();
    Ok(())
}

/// 收集 `--dep` 里显式给出的来源槽。
pub fn cli_slots(specs: &[crate::lock::DepSpec]) -> BTreeSet<String> {
    specs
        .iter()
        .filter(|spec| spec.source.is_some())
        .map(|spec| spec.name.clone())
        .collect()
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::flow::{BuildFlow, CmakeFlow};
    use crate::recipe::{Kind, NeedSpec, Target};

    fn product(needs: Vec<crate::recipe::Need>) -> Target {
        Target {
            kind: Kind::Product,
            name: "demo".to_owned(),
            version: "1.0".to_owned(),
            series: "1.0".to_owned(),
            needs,
            build: Some(BuildFlow::Cmake(CmakeFlow {
                build_dir: "{build}/cmake".to_owned(),
                configure: vec!["-DBASE=1".to_owned()],
                shared: None,
                static_: None,
            })),
            ..Target::default()
        }
    }

    fn need(name: &str, sources: &[&str], args: &[(&str, &str)]) -> crate::recipe::Need {
        let mut configure = BTreeMap::new();
        for (source, arg) in args {
            configure.insert((*source).to_owned(), vec![(*arg).to_owned()]);
        }
        crate::recipe::Need::Spec(NeedSpec {
            slot: name.to_owned(),
            sources: sources.iter().map(|s| (*s).to_owned()).collect(),
            configure,
        })
    }

    #[test]
    fn product_meta_drives_unique_source_and_requires_a_default() {
        let mut meta = crate::recipe::RecipeMeta {
            kind: Kind::Product,
            name: "demo".to_owned(),
            series: Some("1.0".to_owned()),
            ..crate::recipe::RecipeMeta::default()
        };
        meta.need_sources.insert(
            "icu".to_owned(),
            vec!["bundled".to_owned(), "managed".to_owned()],
        );
        let mut sources = BTreeMap::new();
        let err = infer_product_sources(&[meta.clone()], "demo", "1.0", &mut sources)
            .unwrap_err()
            .to_string();
        assert!(err.contains("没有默认来源"), "{err}");

        sources.insert("icu".to_owned(), DepSource::Bundled);
        infer_product_sources(&[meta.clone()], "demo", "1.0", &mut sources).unwrap();

        sources.insert("icu".to_owned(), DepSource::System);
        let err = infer_product_sources(&[meta], "demo", "1.0", &mut sources)
            .unwrap_err()
            .to_string();
        assert!(err.contains("不接受 source:system"), "{err}");
    }

    #[test]
    fn validate_rejects_a_bundled_source_for_a_managed_only_edge() {
        let product = product(vec![crate::recipe::Need::from("icu")]);
        let sources = BTreeMap::from([("icu".to_owned(), DepSource::Bundled)]);
        let err = validate(
            &[&product],
            &crate::recipe::Selection::default(),
            &sources,
            &BTreeMap::new(),
            &BTreeMap::new(),
            &BTreeSet::new(),
        )
        .unwrap_err()
        .to_string();
        assert!(err.contains("只接受 managed"), "{err}");
    }

    #[test]
    fn validate_intersects_all_consumer_edges() {
        let a = product(vec![need(
            "icu",
            &["bundled", "managed"],
            &[
                ("bundled", "-DWITH_ICU=bundled"),
                ("managed", "-DWITH_ICU={dep:icu}"),
            ],
        )]);
        let mut b = Target {
            kind: Kind::Component,
            name: "intl".to_owned(),
            product: "demo".to_owned(),
            ..Target::default()
        };
        b.needs = vec![crate::recipe::Need::from("icu")];
        let sources = BTreeMap::from([("icu".to_owned(), DepSource::Bundled)]);
        let err = validate(
            &[&a, &b],
            &crate::recipe::Selection::default(),
            &sources,
            &BTreeMap::new(),
            &BTreeMap::new(),
            &BTreeSet::new(),
        )
        .unwrap_err()
        .to_string();
        assert!(err.contains("只接受 managed"), "{err}");
    }

    #[test]
    fn validate_rejects_a_cli_source_without_an_edge() {
        let mut sources = BTreeMap::from([("icu".to_owned(), DepSource::System)]);
        let cli = BTreeSet::from(["icu".to_owned()]);
        let err = validate(
            &[],
            &crate::recipe::Selection::default(),
            &sources,
            &BTreeMap::new(),
            &BTreeMap::new(),
            &cli,
        )
        .unwrap_err()
        .to_string();
        assert!(err.contains("没有对应的消费边"), "{err}");
        sources.clear();
    }

    #[test]
    fn apply_configure_appends_the_selected_source_arguments() {
        let mut target = product(vec![need(
            "icu",
            &["bundled", "managed"],
            &[
                ("bundled", "-DWITH_ICU=bundled"),
                ("managed", "-DWITH_ICU={dep:icu}"),
            ],
        )]);
        target.name = "demo".to_owned();
        let mut reg = Registry::from_targets(vec![target]).unwrap();
        let sources = BTreeMap::from([("icu".to_owned(), DepSource::Managed)]);
        apply_configure(&mut reg, &sources).unwrap();
        let node = reg.get("product:demo@1.0").unwrap();
        assert_eq!(
            node.build.as_ref().unwrap().configure(),
            ["-DBASE=1", "-DWITH_ICU={dep:icu}"]
        );
        assert_eq!(reg.dep_source("icu"), DepSource::Managed);
        assert_eq!(reg.need_contributions["product:demo@1.0"][0].owner, "base");
    }

    #[test]
    fn feature_need_contributions_keep_owner_and_intersect_sources() {
        let mut target = product(vec![need(
            "icu",
            &["bundled", "managed"],
            &[("bundled", "-DBASE=bundled"), ("managed", "-DBASE=managed")],
        )]);
        target.features.insert(
            "intl".to_owned(),
            crate::recipe::Feature {
                needs: vec![need(
                    "icu",
                    &["managed"],
                    &[("managed", "-DFEATURE=managed")],
                )],
                ..Default::default()
            },
        );
        target.definition = Some(Box::new(crate::recipe::BuildDefinition {
            needs: target.needs.clone(),
            features: target.features.clone(),
            ..Default::default()
        }));
        target.selected_features = vec!["intl".to_owned()];
        let mut reg = Registry::from_targets(vec![target]).unwrap();

        // 基础边允许 bundled/managed，激活 Feature 边只允许 managed，交集为 managed。
        let edges = vec![
            need_edge(
                "product:demo@1.0",
                "base",
                &reg.get("product:demo@1.0").unwrap().needs[0],
            )
            .unwrap(),
            need_edge(
                "product:demo@1.0",
                "feature.intl",
                &reg.get("product:demo@1.0").unwrap().features["intl"].needs[0],
            )
            .unwrap(),
        ];
        let source = resolve_slot_source("icu", &edges, None).unwrap();
        assert_eq!(source, DepSource::Managed);
        let err = resolve_slot_source("icu", &edges, Some(DepSource::Bundled))
            .unwrap_err()
            .to_string();
        assert!(err.contains("只接受 managed"), "{err}");

        let sources = BTreeMap::from([("icu".to_owned(), DepSource::Managed)]);
        apply_configure_full(&mut reg, &sources, None, &BTreeMap::new(), &BTreeMap::new()).unwrap();
        let product = reg.get("product:demo@1.0").unwrap();
        // 迁移包不回写 BuildDefinition / 声明 configure；参数由行为求值展开。
        assert_eq!(product.build.as_ref().unwrap().configure(), ["-DBASE=1"]);
        let contributions = &reg.need_contributions["product:demo@1.0"];
        assert_eq!(contributions.len(), 2);
        assert_eq!(contributions[0].owner, "base");
        assert_eq!(contributions[0].slot, "icu");
        assert_eq!(contributions[1].owner, "feature.intl");
        assert_eq!(contributions[1].arguments, ["-DFEATURE=managed"]);
    }

    #[test]
    fn omitted_configure_normalizes_to_empty_arguments() {
        let mut target = product(vec![need("icu", &["managed"], &[])]);
        target.needs[0] = Need::Spec(NeedSpec {
            slot: "icu".to_owned(),
            sources: vec!["managed".to_owned()],
            configure: BTreeMap::new(),
        });
        let mut reg = Registry::from_targets(vec![target]).unwrap();
        let sources = BTreeMap::from([("icu".to_owned(), DepSource::Managed)]);
        apply_configure(&mut reg, &sources).unwrap();
        assert!(
            reg.need_contributions["product:demo@1.0"][0]
                .arguments
                .is_empty()
        );
    }
}
