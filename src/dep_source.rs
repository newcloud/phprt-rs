//! 依赖来源（managed / bundled / system）的解析、校验和 configure 注入。
//!
//! 来源能力写在消费边（`need(...)`），默认值写在 bundle；dep recipe 不声明来源。
//! 非 managed 的槽等价于没有这个依赖：不选线、不加载 dep recipe、不下载、不构建。

use std::collections::{BTreeMap, BTreeSet};

use anyhow::{Result, bail};

use crate::recipe::{DepSource, Kind, RecipeMeta, Registry};

/// 消费边：一个槽来自哪条 `needs` / `dep_configure` / feature 声明。
#[derive(Debug, Clone)]
struct Edge {
    consumer: String,
    sources: BTreeSet<DepSource>,
}

fn parse_sources(consumer: &str, slot: &str, sources: &[String]) -> Result<BTreeSet<DepSource>> {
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

fn list_sources(sources: &BTreeSet<DepSource>) -> String {
    sources
        .iter()
        .map(|source| source.as_str())
        .collect::<Vec<_>>()
        .join(" / ")
}

/// 把产品 recipe 声明的来源集合补进 `sources`。
///
/// 产品 recipe 的 `need()` 是静态数据，元数据阶段就能读到，所以这里可以在选线
/// （`bind::resolve`）之前决定非 managed 的槽，保证它们不会被绑定或被加载。
pub fn infer_product_sources(
    metas: &[RecipeMeta],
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

/// 校验最终来源对每条激活的消费边都成立。
///
/// - 没有 `sources` 的边（裸字符串 / `dep_configure` / feature 的 needs）是
///   managed-only 约束；来源被别的边解析成 bundled / system 时同样报错。
/// - 一个槽只有一个来源：所有消费边取交集，空交集直接报错，不自动改写。
/// - 组件 / feature 的边在 recipe 加载后才可见；如果唯一来源不是 managed 且没有
///   默认，这里报错要求显式指定，避免为了自动推断去加载 dep recipe。
pub fn validate(
    order: &[&crate::recipe::Target],
    sel: &crate::recipe::Selection,
    sources: &BTreeMap<String, DepSource>,
    features: &BTreeMap<String, Vec<String>>,
    dep_defaults: &crate::plan::DepFeatureDefaults,
    cli_sources: &BTreeSet<String>,
) -> Result<()> {
    let mut edges: BTreeMap<String, Vec<Edge>> = BTreeMap::new();

    for target in order {
        let target: &crate::recipe::Target = target;
        if target.kind == Kind::Tool {
            continue;
        }
        for need in &target.needs {
            let source_set = match need.spec() {
                Some(spec) => parse_sources(&target.id(), &spec.name, &spec.sources)?,
                None => BTreeSet::from([DepSource::Managed]),
            };
            edges.entry(need.name().to_owned()).or_default().push(Edge {
                consumer: target.id(),
                sources: source_set,
            });
        }
        for dep in target.dep_configure.keys() {
            edges.entry(dep.clone()).or_default().push(Edge {
                consumer: target.id(),
                sources: BTreeSet::from([DepSource::Managed]),
            });
        }
        if target.kind == Kind::Component {
            // 组件 feature 的 needs 也是 managed-only 的消费边。
            for need in sel.feature_needs(target) {
                edges.entry(need.clone()).or_default().push(Edge {
                    consumer: format!("{} feature", target.id()),
                    sources: BTreeSet::from([DepSource::Managed]),
                });
            }
            continue;
        }
        if target.kind != Kind::Dep {
            continue;
        }
        let enabled = enabled_features(target, features, dep_defaults);
        for feature_name in enabled {
            let Some(feature) = target.features.get(&feature_name) else {
                continue;
            };
            for need in &feature.needs {
                edges.entry(need.clone()).or_default().push(Edge {
                    consumer: format!("{} feature {feature_name}", target.id()),
                    sources: BTreeSet::from([DepSource::Managed]),
                });
            }
        }
    }

    for (slot, slot_edges) in &edges {
        let mut allowed: Option<BTreeSet<DepSource>> = None;
        for edge in slot_edges {
            allowed = Some(match allowed {
                None => edge.sources.clone(),
                Some(current) => current.intersection(&edge.sources).copied().collect(),
            });
        }
        let allowed = allowed.unwrap_or_default();
        let consumers = slot_edges
            .iter()
            .map(|edge| format!("{}（{}）", edge.consumer, list_sources(&edge.sources)))
            .collect::<Vec<_>>()
            .join("、");
        if allowed.is_empty() {
            bail!("{slot} 的来源约束互相冲突：{consumers}");
        }
        match sources.get(slot) {
            Some(source) if !allowed.contains(source) => bail!(
                "{slot} 解析为 source:{source}，但 {consumers} 只接受 {}",
                list_sources(&allowed)
            ),
            Some(_) => {}
            None if allowed.len() == 1 => {
                let source = *allowed.iter().next().expect("刚刚判断只有一个");
                if source != DepSource::Managed {
                    bail!(
                        "{slot} 只在 {consumers} 里声明了 source:{source}，但没有默认；\
                         请在 bundle [dep_sources] 或 --dep {slot}=source:{source} 指定"
                    );
                }
            }
            None => bail!(
                "{slot} 有多个可用来源（{}），但没有默认；\
                 请在 bundle [dep_sources] 或 --dep {slot}=source:<来源> 指定",
                list_sources(&allowed)
            ),
        }
    }

    for slot in cli_sources {
        if !edges.contains_key(slot) {
            bail!("--dep {slot}=source:... 没有对应的消费边；当前方案没有用到这个槽");
        }
    }
    Ok(())
}

fn enabled_features(
    target: &crate::recipe::Target,
    features: &BTreeMap<String, Vec<String>>,
    dep_defaults: &crate::plan::DepFeatureDefaults,
) -> BTreeSet<String> {
    let raw = features.get(&target.name).cloned().unwrap_or_default();
    let expr = crate::spec::FeatureExpr::parse(&raw).unwrap_or_default();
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
            // 不在这里重跑 requires；多算一个 feature 只会收紧来源约束。
            out.insert(def.feature.clone());
        }
    }
    out
}

/// 把解析出的来源对应的 configure 参数追加到消费方。
///
/// 参数进 build flow 的 configure（而不是 `extra_configure`），这样 `{dep:名字}`
/// 会按正常规则展开，也自然进入构建记录。
pub fn apply_configure(reg: &mut Registry, sources: &BTreeMap<String, DepSource>) -> Result<()> {
    let ids: Vec<String> = reg.targets.keys().cloned().collect();
    for id in ids {
        let mut args = Vec::new();
        {
            let target = &reg.targets[&id];
            for need in &target.needs {
                let Some(spec) = need.spec() else {
                    continue;
                };
                let source = sources
                    .get(need.name())
                    .copied()
                    .unwrap_or(DepSource::Managed);
                let Some(list) = spec.configure.get(source.as_str()) else {
                    bail!("{} 的 need({}) 缺少 configure.{source}", id, need.name());
                };
                args.extend(list.iter().cloned());
            }
        }
        if args.is_empty() {
            continue;
        }
        let target = reg.targets.get_mut(&id).expect("刚刚遍历过");
        let Some(build) = target.build.as_mut() else {
            bail!("{id} 声明了 need(configure=...)，但没有 build flow");
        };
        build.configure_mut().extend(args);
    }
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
            name: name.to_owned(),
            sources: sources.iter().map(|s| (*s).to_owned()).collect(),
            configure,
        })
    }

    #[test]
    fn product_meta_drives_unique_source_and_requires_a_default() {
        let mut meta = RecipeMeta {
            kind: Kind::Product,
            name: "demo".to_owned(),
            series: Some("1.0".to_owned()),
            ..RecipeMeta::default()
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
    }
}
