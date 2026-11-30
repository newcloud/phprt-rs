use std::collections::{BTreeMap, HashMap};

use anyhow::{Result, anyhow, bail};

use crate::recipe::{Kind, Registry, Selection, Strategy, Target};

fn strategy(reg: &Registry, component: &Target, sel: &Selection) -> Result<Strategy> {
    let mode = sel.mode_of(component);
    reg.product_mode(component, &mode)?.strategy_kind()
}

/// 激活节点引用的依赖必须已经加载并绑定。
///
/// catalog 里有这个名字、只是本次没有选线时提示 `--dep`；catalog 里没有才是
/// 声明里的拼写错误。
fn dep_child(reg: &Registry, consumer: &Target, dep: &str, what: &str) -> Result<String> {
    let id = format!("dep:{dep}");
    if reg.get(&id).is_some() {
        return Ok(id);
    }
    match reg.dep_line_hint(dep) {
        Some(hint) => bail!(
            "{} 的 {what} 里的 {dep} 没有绑定版本线；{hint}",
            consumer.id()
        ),
        None => bail!("{} 的 {what} 指向不存在的依赖 {id}", consumer.id()),
    }
}

fn children(
    reg: &Registry,
    t: &Target,
    sel: &Selection,
    features: &BTreeMap<String, Vec<String>>,
) -> Result<Vec<String>> {
    let mut out = Vec::new();
    match t.kind {
        Kind::Dep => {
            for need in &t.needs {
                out.push(dep_child(reg, t, need, "needs")?);
            }
            if let Some(enabled) = features.get(&t.name) {
                for name in enabled {
                    if let Some(f) = t.features.get(name) {
                        for need in &f.needs {
                            out.push(dep_child(reg, t, need, &format!("feature {name}"))?);
                        }
                    }
                }
            }
        }
        Kind::Component => {
            for need in &t.needs {
                out.push(dep_child(reg, t, need, "needs")?);
            }
            // 选中的 feature 可能额外需要一个依赖库（如 swoole 的 cares）。
            if let Some(enabled) = sel.features_of(t) {
                for name in enabled {
                    if let Some(f) = t.features.get(name) {
                        for need in &f.needs {
                            out.push(dep_child(reg, t, need, &format!("feature {name}"))?);
                        }
                    }
                }
            }
        }
        Kind::Product => {
            for need in &t.needs {
                out.push(dep_child(reg, t, need, "needs")?);
            }
            // 只有 fold 组件进产品本体的 configure；
            // standalone 组件反过来依赖产品（在后面追加）。
            for name in &t.components {
                let component = reg.component(name)?;
                if strategy(reg, component, sel)? == Strategy::Fold {
                    out.push(format!("component:{name}"));
                }
            }
        }
        Kind::Tool => {}
    }
    Ok(out)
}

#[allow(clippy::too_many_arguments)]
fn visit<'a>(
    reg: &'a Registry,
    sel: &Selection,
    features: &BTreeMap<String, Vec<String>>,
    id: &str,
    state: &mut HashMap<String, u8>,
    stack: &mut Vec<String>,
    out: &mut Vec<&'a Target>,
) -> Result<()> {
    match state.get(id).copied().unwrap_or(0) {
        2 => return Ok(()),
        1 => {
            let pos = stack.iter().position(|s| s == id).unwrap_or(0);
            let mut cycle = stack[pos..].to_vec();
            cycle.push(id.to_owned());
            bail!("依赖成环: {}", cycle.join(" -> "));
        }
        _ => {}
    }

    let target = reg.get(id).ok_or_else(|| anyhow!("未知目标 {id}"))?;
    state.insert(id.to_owned(), 1);
    stack.push(id.to_owned());
    for child in children(reg, target, sel, features)? {
        visit(reg, sel, features, &child, state, stack, out)?;
    }
    stack.pop();
    state.insert(id.to_owned(), 2);
    out.push(target);
    Ok(())
}

/// 返回依赖优先的构建顺序（拓扑序）。
///
/// standalone 组件在产品之后构建：bundled 要拿产品源码里的组件目录，
/// external 要等产品的 phpize / python / nginx 就位。
pub fn resolve<'a>(
    reg: &'a Registry,
    root: &str,
    sel: &Selection,
    features: &BTreeMap<String, Vec<String>>,
) -> Result<Vec<&'a Target>> {
    let id = reg.resolve_name(root)?;
    let mut out = Vec::new();
    let mut state = HashMap::new();
    let mut stack = Vec::new();
    visit(reg, sel, features, &id, &mut state, &mut stack, &mut out)?;

    let root_target = reg.get(&id).ok_or_else(|| anyhow!("未知目标 {id}"))?;
    if root_target.kind == Kind::Product {
        for name in &root_target.components {
            let component = reg.component(name)?;
            if strategy(reg, component, sel)? == Strategy::Standalone {
                visit(
                    reg,
                    sel,
                    features,
                    &format!("component:{name}"),
                    &mut state,
                    &mut stack,
                    &mut out,
                )?;
            }
        }
    }
    // dep_configure 不参与遍历；激活组件声明了哪条依赖集成，就要求那条依赖已绑定。
    for target in &out {
        for dep in target.dep_configure.keys() {
            dep_child(reg, target, dep, "dep_configure")?;
        }
    }
    Ok(out)
}

/// 计划里一个节点的输入快照；只用于校验，不参与求解。
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct NodeInputs {
    /// 组件的挂载方式；非组件为空。
    pub mode: String,
    /// `children()` 的结果，排序后。needs、feature 带进来的依赖、
    /// standalone 组件的 tools、产品里 fold 组件都已经算在里面。
    pub children: Vec<String>,
}

/// 记录 `order` 里每个节点的求解输入。
///
/// 两遍解析之间换线时，用它判断“节点集合没变、但 plan 输入变了”的情况；
/// 调用方只做比较，不能用它反推新的 pins。
pub fn inputs(
    reg: &Registry,
    sel: &Selection,
    features: &BTreeMap<String, Vec<String>>,
    order: &[&Target],
) -> Result<BTreeMap<String, NodeInputs>> {
    let mut out = BTreeMap::new();
    for target in order {
        let mut children = children(reg, target, sel, features)?;
        children.sort();
        out.insert(
            target.id(),
            NodeInputs {
                mode: match target.kind {
                    Kind::Component => sel.mode_of(target),
                    _ => String::new(),
                },
                children,
            },
        );
    }
    Ok(out)
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::recipe::{Feature, Profile, ProfileMode};

    fn dep(name: &str, needs: &[&str]) -> Target {
        Target {
            prebuilt: false,
            kind: Kind::Dep,
            name: name.into(),
            version: "1".into(),
            url: "https://example.com/x.tar.gz".into(),
            needs: needs.iter().map(|s| s.to_string()).collect(),
            ..blank()
        }
    }

    fn feature(needs: &[&str]) -> Feature {
        Feature {
            needs: needs.iter().map(|s| s.to_string()).collect(),
            configure: vec![],
            configure_options: Default::default(),
            disable: vec![],
            requires: Default::default(),
        }
    }

    fn bundled(name: &str, needs: &[&str]) -> Target {
        Target {
            prebuilt: false,
            kind: Kind::Component,
            name: name.into(),
            product: "php".into(),
            source: "bundled".into(),
            modes: vec!["static".into(), "shared".into()],
            default_mode: "static".into(),
            needs: needs.iter().map(|s| s.to_string()).collect(),
            modules: vec![name.into()],
            ini: format!("20-{name}.ini"),
            ..blank()
        }
    }

    fn external(name: &str) -> Target {
        Target {
            prebuilt: false,
            kind: Kind::Component,
            name: name.into(),
            product: "php".into(),
            source: "external".into(),
            modes: vec!["shared".into()],
            default_mode: "shared".into(),
            version: "1.0".into(),
            url: format!("https://pecl.php.net/get/{name}-1.0.tgz"),
            modules: vec![name.into()],
            ini: format!("20-{name}.ini"),
            ..blank()
        }
    }

    fn profile() -> Profile {
        let mut profile = Profile::default();
        profile.modes.insert(
            "static".into(),
            ProfileMode {
                strategy: "fold".into(),
                ..Default::default()
            },
        );
        profile.modes.insert(
            "shared".into(),
            ProfileMode {
                strategy: "standalone".into(),
                ..Default::default()
            },
        );
        profile.defaults.insert("bundled".into(), "static".into());
        profile.defaults.insert("external".into(), "shared".into());
        profile
    }

    fn product(components: &[&str]) -> Target {
        Target {
            prebuilt: false,
            kind: Kind::Product,
            name: "php".into(),
            version: "8.5.12".into(),
            url: "https://example.com/php.tar.gz".into(),
            series: "8.5".into(),
            bundled: vec!["openssl".into(), "curl".into()],
            components: components.iter().map(|s| s.to_string()).collect(),
            profile: profile(),
            ..blank()
        }
    }

    fn blank() -> Target {
        Target {
            prebuilt: false,
            kind: Kind::Dep,
            name: String::new(),
            version: String::new(),
            url: String::new(),
            sha256: String::new(),
            needs: vec![],
            tools: vec![],
            toolchain: None,
            bundled: vec![],
            bundled_disable: Default::default(),
            components: vec![],
            deps: Default::default(),
            profile: Default::default(),
            domain: Default::default(),
            selected_sections: Default::default(),
            selected_thread_safety: String::new(),
            extra_configure: Vec::new(),
            inputs: Default::default(),
            product: String::new(),
            source: String::new(),
            modes: vec![],
            default_mode: String::new(),
            source_path: String::new(),
            modules: vec![],
            ini: String::new(),
            ini_lines: vec![],
            env: Default::default(),
            dep_configure: Default::default(),
            prepare: vec![],
            feature_checks: Default::default(),
            features: Default::default(),
            ignored: Default::default(),
            configure: vec![],
            configure_options: Default::default(),
            make: vec![],
            artifacts: vec![],
            desc: String::new(),
            line: String::new(),
            series: String::new(),
            package: String::new(),
            catalog: String::new(),
        }
    }

    fn fixture() -> Registry {
        let mut libcurl = dep("libcurl", &[]);
        libcurl.features.insert("ssl".into(), feature(&["openssl"]));
        libcurl
            .features
            .insert("nghttp2".into(), feature(&["nghttp2"]));

        let mut curl = bundled("curl", &["libcurl"]);
        curl.dep_configure.insert("libcurl".into(), vec![]);

        let mut swoole = external("swoole");
        swoole.needs = vec!["libcurl".into()];
        swoole
            .dep_configure
            .insert("libcurl".into(), vec!["--enable-swoole-curl".into()]);

        Registry::from_targets(vec![
            dep("openssl", &[]),
            dep("nghttp2", &[]),
            libcurl,
            bundled("openssl", &["openssl"]),
            curl,
            swoole,
            external("xdebug"),
            product(&["openssl", "curl", "swoole", "xdebug"]),
        ])
        .unwrap()
    }

    fn selection(reg: &Registry, specs: &[&str]) -> Selection {
        let specs: Vec<String> = specs.iter().map(|s| s.to_string()).collect();
        Selection::parse(reg, &specs).unwrap()
    }

    fn ids(order: &[&Target]) -> Vec<String> {
        order.iter().map(|t| t.id()).collect()
    }

    fn pos(order: &[String], id: &str) -> usize {
        order.iter().position(|s| s == id).unwrap()
    }

    #[test]
    fn defaults_are_fold_for_bundled_and_standalone_for_external() {
        let reg = fixture();
        let sel = Selection::parse(&reg, &[]).unwrap();
        let features = sel.features(&reg);
        let order = ids(&resolve(&reg, "product:php@8.5.12", &sel, &features).unwrap());
        assert!(pos(&order, "component:openssl") < pos(&order, "product:php@8.5.12"));
        assert!(pos(&order, "component:curl") < pos(&order, "product:php@8.5.12"));
        assert!(pos(&order, "product:php@8.5.12") < pos(&order, "component:swoole"));
        assert!(pos(&order, "product:php@8.5.12") < pos(&order, "component:xdebug"));
    }

    #[test]
    fn explicit_modes_are_honored() {
        let reg = fixture();
        let sel = selection(&reg, &["openssl", "curl=mode:shared", "swoole=mode:shared"]);
        let features = sel.features(&reg);
        let order = ids(&resolve(&reg, "product:php@8.5.12", &sel, &features).unwrap());
        assert!(pos(&order, "component:openssl") < pos(&order, "product:php@8.5.12"));
        assert!(pos(&order, "product:php@8.5.12") < pos(&order, "component:curl"));
        assert!(pos(&order, "product:php@8.5.12") < pos(&order, "component:swoole"));
    }

    #[test]
    fn unknown_mode_is_rejected_at_parse() {
        let reg = fixture();
        let err = Selection::parse(&reg, &["xdebug=mode:static".into()])
            .unwrap_err()
            .to_string();
        assert!(err.contains("component:xdebug"), "{err}");
        assert!(err.contains("不支持 mode:static"), "{err}");
    }

    #[test]
    fn deps_flow_to_the_dep() {
        let reg = fixture();
        let sel = selection(
            &reg,
            &[
                "curl=mode:shared,dep:libcurl[nghttp2,ssl]",
                "swoole=dep:libcurl[ssl]",
            ],
        );
        let features = sel.features(&reg);
        assert_eq!(features["libcurl"], vec!["nghttp2", "ssl"]);

        let order = ids(&resolve(&reg, "product:php@8.5.12", &sel, &features).unwrap());
        assert!(pos(&order, "dep:nghttp2") < pos(&order, "dep:libcurl"));
        assert!(pos(&order, "dep:libcurl") < pos(&order, "component:curl"));
        assert!(pos(&order, "dep:libcurl") < pos(&order, "component:swoole"));
    }

    #[test]
    fn swoole_without_dep_does_not_forward() {
        let reg = fixture();
        let sel = selection(&reg, &["swoole=mode:shared"]);
        assert!(sel.features(&reg).is_empty());

        let sel = selection(&reg, &["swoole=dep:libcurl"]);
        assert!(sel.features(&reg).is_empty());
        let swoole = reg.component("swoole").unwrap();
        let deps: Vec<&String> = sel.deps_of(swoole).map(|(name, _)| name).collect();
        assert_eq!(deps, vec!["libcurl"]);
    }

    #[test]
    fn component_feature_needs_join_the_build_order() {
        let mut reg = fixture();
        reg.targets.insert("dep:c-ares".into(), dep("c-ares", &[]));
        reg.targets
            .get_mut("component:swoole")
            .unwrap()
            .features
            .insert(
                "cares".into(),
                Feature {
                    needs: vec!["c-ares".into()],
                    ..Default::default()
                },
            );

        let sel = selection(&reg, &["swoole=feature:[cares]"]);
        let features = sel.features(&reg);
        let order = ids(&resolve(&reg, "product:php@8.5.12", &sel, &features).unwrap());
        assert!(pos(&order, "dep:c-ares") < pos(&order, "component:swoole"));

        let sel = selection(&reg, &["swoole=mode:shared"]);
        let order = ids(&resolve(&reg, "product:php@8.5.12", &sel, &BTreeMap::new()).unwrap());
        assert!(!order.contains(&"dep:c-ares".to_owned()));
    }

    #[test]
    fn unknown_dep_is_rejected() {
        let reg = fixture();
        let err = Selection::parse(&reg, &["curl=dep:nope".into()])
            .unwrap_err()
            .to_string();
        assert!(err.contains("没有依赖集成 nope"), "{err}");

        let err = Selection::parse(&reg, &["curl=dep:libcurl[brotli]".into()])
            .unwrap_err()
            .to_string();
        assert!(err.contains("契约没有 feature brotli"), "{err}");
    }

    #[test]
    fn detects_cycles() {
        let reg =
            Registry::from_targets(vec![dep("a", &["b"]), dep("b", &["a"]), product(&[])]).unwrap();
        let sel = Selection::default();
        let err = resolve(&reg, "dep:a", &sel, &BTreeMap::new())
            .unwrap_err()
            .to_string();
        assert!(err.contains("依赖成环"), "{err}");
        assert!(err.contains("dep:a -> dep:b -> dep:a"), "{err}");
    }

    #[test]
    fn inactive_component_dependency_does_not_block() {
        // 未选中的内置组件只加载声明；它的 needs 不要求依赖已绑定。
        let reg = Registry::from_targets(vec![bundled("curl", &["nope"]), product(&[])]).unwrap();
        let sel = Selection::default();
        assert!(resolve(&reg, "product:php@8.5.12", &sel, &BTreeMap::new()).is_ok());
    }

    #[test]
    fn active_missing_dependency_names_the_consumer_and_dep() {
        let reg =
            Registry::from_targets(vec![bundled("curl", &["nope"]), product(&["curl"])]).unwrap();
        let sel = Selection::default();
        let err = resolve(&reg, "product:php@8.5.12", &sel, &BTreeMap::new())
            .unwrap_err()
            .to_string();
        assert!(err.contains("component:curl"), "{err}");
        assert!(err.contains("dep:nope"), "{err}");
        assert!(err.contains("指向不存在的依赖"), "{err}");
    }

    #[test]
    fn unbound_dependency_hints_the_dep_flag() {
        let mut reg =
            Registry::from_targets(vec![bundled("curl", &["libcurl"]), product(&["curl"])])
                .unwrap();
        reg.dep_lines.insert(
            "libcurl".into(),
            std::collections::BTreeSet::from(["7.88".into(), "8.23".into()]),
        );
        let sel = Selection::default();
        let err = resolve(&reg, "product:php@8.5.12", &sel, &BTreeMap::new())
            .unwrap_err()
            .to_string();
        assert!(err.contains("--dep libcurl=<线>"), "{err}");
        assert!(err.contains("7.88, 8.23"), "{err}");
    }

    #[test]
    fn active_dep_configure_requires_the_dep() {
        let mut curl = bundled("curl", &[]);
        curl.dep_configure.insert("libcurl".into(), vec![]);
        let mut reg = Registry::from_targets(vec![curl, product(&["curl"])]).unwrap();
        reg.dep_lines.insert(
            "libcurl".into(),
            std::collections::BTreeSet::from(["7.88".into(), "8.23".into()]),
        );
        let sel = Selection::default();
        let err = resolve(&reg, "product:php@8.5.12", &sel, &BTreeMap::new())
            .unwrap_err()
            .to_string();
        assert!(err.contains("dep_configure"), "{err}");
        assert!(err.contains("--dep libcurl=<线>"), "{err}");
    }

    #[test]
    fn enabled_feature_dependency_is_checked() {
        let mut swoole = external("swoole");
        swoole.features.insert("cares".into(), feature(&["c-ares"]));
        let reg = Registry::from_targets(vec![swoole, product(&["swoole"])]).unwrap();

        let sel = selection(&reg, &["swoole=feature:[cares]"]);
        let features = sel.features(&reg);
        let err = resolve(&reg, "product:php@8.5.12", &sel, &features)
            .unwrap_err()
            .to_string();
        assert!(err.contains("feature cares"), "{err}");
        assert!(err.contains("dep:c-ares"), "{err}");

        // 不启用该 feature 时不做检查。
        let sel = selection(&reg, &["swoole"]);
        let features = sel.features(&reg);
        assert!(resolve(&reg, "product:php@8.5.12", &sel, &features).is_ok());
    }

    #[test]
    fn bare_name_must_be_unambiguous() {
        let reg = Registry::from_targets(vec![
            dep("openssl", &[]),
            bundled("openssl", &[]),
            product(&[]),
        ])
        .unwrap();
        let sel = Selection::default();
        let err = resolve(&reg, "openssl", &sel, &BTreeMap::new())
            .unwrap_err()
            .to_string();
        assert!(err.contains("有歧义"), "{err}");
        assert!(resolve(&reg, "dep:openssl", &sel, &BTreeMap::new()).is_ok());
        assert!(resolve(&reg, "product:php@8.5.12", &sel, &BTreeMap::new()).is_ok());
    }
}
