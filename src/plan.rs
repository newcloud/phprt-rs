use std::collections::{BTreeMap, BTreeSet, HashMap};

use anyhow::{Result, anyhow, bail};

use crate::bind::DepFeatureDefault;
use crate::recipe::{
    DepSource, FeatureAvailability, FeatureLookup, Kind, Registry, Selection, Strategy, Target,
    feature_available,
};
use crate::spec::FeatureExpr;

/// `bind::resolve_dep_feature_defaults` 的结果：具体包名 -> Feature -> 来源。
///
/// 和 `features`（依赖槽 -> Feature）的 key 语义不同，不能合并。
pub type DepFeatureDefaults = BTreeMap<String, BTreeMap<String, DepFeatureDefault>>;

/// 默认 Feature 的策略：名字不存在始终报错；名字存在但当前条件不满足时
/// 告警并丢弃（不引入 needs），提示按内容去重，避免同一条命令反复刷屏。
fn apply_default_feature(
    reg: &impl FeatureLookup,
    target: &Target,
    name: &str,
    def: &DepFeatureDefault,
) -> Result<bool> {
    let source = def.source_label();
    if !target.features.contains_key(name) {
        bail!("{} 没有 feature {name}；该默认来自 {source}", target.id());
    }
    match feature_available(reg, target, name)? {
        FeatureAvailability::Available => Ok(true),
        FeatureAvailability::Unavailable { reason } => {
            warn_once(format!("{reason}；该默认来自 {source}"));
            Ok(false)
        }
    }
}

/// 同一条提示在一次进程里只打一次。
pub(crate) fn warn_once(text: String) {
    use std::sync::Mutex;
    static SEEN: Mutex<Option<std::collections::BTreeSet<String>>> = Mutex::new(None);
    let mut seen = SEEN.lock().unwrap_or_else(|err| err.into_inner());
    let seen = seen.get_or_insert_with(Default::default);
    if seen.insert(text.clone()) {
        eprintln!("注意: {text}");
    }
}

/// 求一个依赖本次启用的 feature 集合。
///
/// `raw` 是 state / CLI 保存的集合表达式；Bundle 默认是 base。表达式在 base 上加减，
/// `-*` 先清空 base（精确集合 / 空集合）。Bundle 默认值
/// 不区分来源层：不可用时提示并丢弃，不重新计算基础依赖闭包；显式选择在
/// Selection / state 校验时直接报错。
pub fn eval_dep_features(
    reg: &impl FeatureLookup,
    target: &Target,
    raw: &[String],
    dep_defaults: &DepFeatureDefaults,
) -> Result<Vec<String>> {
    let expr = FeatureExpr::parse(raw)
        .map_err(|err| anyhow!("{} 的 feature 表达式不合法：{err}", target.id()))?;
    // `-*`：base 不参与，也不需要检查默认值。
    if expr.clear {
        let mut out: Vec<String> = expr.on.iter().cloned().collect();
        out.sort();
        out.dedup();
        return Ok(out);
    }

    let mut base: Vec<String> = Vec::new();
    if let Some(defaults) = dep_defaults.get(&target.name) {
        for def in defaults.values() {
            // 用户显式开关的同名项优先，不再消费这条默认值。
            if expr.on.contains(&def.feature) || expr.off.contains(&def.feature) {
                continue;
            }
            if def.negative {
                if !target.features.contains_key(&def.feature) {
                    bail!(
                        "{} 没有 feature {}；该默认来自 {}",
                        target.id(),
                        def.feature,
                        def.source_label()
                    );
                }
                base.push(format!("-{}", def.feature));
                continue;
            }
            if apply_default_feature(reg, target, &def.feature, def)? {
                base.push(def.feature.clone());
            }
        }
    }
    let mut out = expr.eval(&base);
    out.sort();
    out.dedup();
    Ok(out)
}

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

/// bundled / system 来源的依赖不进构建图：产品源码自带或由宿主提供。
fn built_here(reg: &Registry, need: &str) -> bool {
    reg.dep_source(need) == DepSource::Managed
}

/// 组件目标必须存在、属于当前产品；兼容性由绑定和 Registry 的可用线保证。
fn component_child(reg: &Registry, consumer: &Target, name: &str, what: &str) -> Result<String> {
    let component = reg.component(name).map_err(|_| {
        anyhow!(
            "{} 的 {what} 指向不存在的组件 component:{name}",
            consumer.id()
        )
    })?;
    let product = reg.product_any()?;
    if component.product != product.name {
        bail!(
            "{} 的 {what} 指向 component:{name}，但它属于产品 {}，不是 {}",
            consumer.id(),
            component.product,
            product.name
        );
    }
    Ok(format!("component:{name}"))
}

fn children(
    reg: &Registry,
    t: &Target,
    sel: &Selection,
    features: &BTreeMap<String, Vec<String>>,
    dep_defaults: &DepFeatureDefaults,
) -> Result<Vec<String>> {
    let mut out = Vec::new();
    match t.kind {
        Kind::Dep => {
            let raw = features.get(&t.name).cloned().unwrap_or_default();
            // Bundle 默认 Feature 只在真正访问这个 dep 节点时消费；
            // 没进最终依赖闭包的包不检查、不提示。
            let enabled = eval_dep_features(reg, t, &raw, dep_defaults)?;
            for (owner, need) in crate::behavior::needs_with_owner(t, Some(sel), Some(&enabled)) {
                if built_here(reg, &need) {
                    out.push(dep_child(reg, t, &need, &owner)?);
                }
            }
        }
        Kind::Component => {
            // 选中的 feature 可能额外需要一个依赖库（如 swoole 的 cares）。
            for (owner, need) in crate::behavior::needs_with_owner(t, Some(sel), None) {
                if built_here(reg, &need) {
                    out.push(dep_child(reg, t, &need, &owner)?);
                }
            }
            // 组件目标按需进入同一个依赖图：依赖组件先构建、先加载。
            for (owner, name) in crate::behavior::component_needs_with_owner(t, Some(sel), None) {
                out.push(component_child(reg, t, &name, &owner)?);
            }
            // runtime_libs 只进运行时布局，但仍要构建（固定 shared 变体）。
            for need in t.runtime_lib_needs() {
                if built_here(reg, need.slot()) {
                    out.push(dep_child(reg, t, need.slot(), "runtime_libs")?);
                }
            }
        }
        Kind::Product => {
            // 迁移包的 Feature needs 由最终选择求值；旧路径扁平 needs 已含 Feature needs。
            for (owner, need) in crate::behavior::needs_with_owner(t, Some(sel), None) {
                if built_here(reg, &need) {
                    out.push(dep_child(reg, t, &need, &owner)?);
                }
            }
            for (owner, name) in crate::behavior::component_needs_with_owner(t, Some(sel), None) {
                out.push(component_child(reg, t, &name, &owner)?);
            }
            // --runtime-lib 只进运行时布局，但仍要构建（固定 shared 变体）。
            for need in t.runtime_lib_needs() {
                if built_here(reg, need.slot()) {
                    out.push(dep_child(reg, t, need.slot(), "--runtime-lib")?);
                }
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
    dep_defaults: &DepFeatureDefaults,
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
    for child in children(reg, target, sel, features, dep_defaults)? {
        visit(reg, sel, features, dep_defaults, &child, state, stack, out)?;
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
    dep_defaults: &DepFeatureDefaults,
) -> Result<Vec<&'a Target>> {
    let id = reg.resolve_name(root)?;
    let mut out = Vec::new();
    let mut state = HashMap::new();
    let mut stack = Vec::new();
    visit(
        reg,
        sel,
        features,
        dep_defaults,
        &id,
        &mut state,
        &mut stack,
        &mut out,
    )?;

    let root_target = reg.get(&id).ok_or_else(|| anyhow!("未知目标 {id}"))?;
    if root_target.kind == Kind::Product {
        check_component_conflicts(reg, root_target)?;
        for name in &root_target.components {
            let component = reg.component(name)?;
            if strategy(reg, component, sel)? == Strategy::Standalone {
                visit(
                    reg,
                    sel,
                    features,
                    dep_defaults,
                    &format!("component:{name}"),
                    &mut state,
                    &mut stack,
                    &mut out,
                )?;
            }
        }
    }
    // 平台检查放在最终依赖图形成之后：只检查真正进入依赖闭包的节点，
    // 预加载的 recipe（未被选中的组件、catalog 里的其他工具版本）不触发错误。
    for target in &out {
        target.check_platform(&reg.platform)?;
    }
    check_thread_safety_constraints(reg, sel, &out)?;
    // dep_configure 不参与遍历；激活组件声明了哪条依赖集成，就要求那条依赖已绑定。
    // 只由未激活 Feature 引入的依赖（如 gd 的 libtiff）此时本来就不在闭包里，
    // 对应的转发能力留到 Feature 激活后再校验。
    for target in &out {
        let base_needs: BTreeSet<String> = target
            .needs
            .iter()
            .map(|need| need.slot().to_owned())
            .collect();
        let feature_slots: BTreeSet<String> = target
            .features
            .values()
            .flat_map(|feature| feature.needs.iter().map(|need| need.slot().to_owned()))
            .collect();
        let active_feature_slots: BTreeSet<String> =
            crate::behavior::active_features(target, Some(sel), None)
                .into_iter()
                .filter_map(|name| target.features.get(&name))
                .flat_map(|feature| feature.needs.iter().map(|need| need.slot().to_owned()))
                .collect();
        for dep in target.dep_configure.keys() {
            // 非 managed 的槽没有绑定；来源是否允许由 dep_source 校验给出更准确的报错。
            if !built_here(reg, dep) {
                continue;
            }
            if feature_slots.contains(dep)
                && !base_needs.contains(dep)
                && !active_feature_slots.contains(dep)
            {
                continue;
            }
            dep_child(reg, target, dep, "dep_configure")?;
        }
    }
    Ok(out)
}

/// 同一产品下选中的组件不能争用同一个模块名或登记 ini 文件。
///
/// 例如两个组件包都声明同一个 PHP 模块和同一个 ini 文件名时，同一个产品只能选
/// 其中一个。
fn check_component_conflicts(reg: &Registry, product: &Target) -> Result<()> {
    let mut modules: BTreeMap<&str, &str> = BTreeMap::new();
    let mut inis: BTreeMap<&str, &str> = BTreeMap::new();
    for name in &product.components {
        let component = reg.component(name)?;
        for module in &component.modules {
            if let Some(previous) = modules.insert(module.as_str(), name.as_str()) {
                bail!("组件 {previous} 和 {name} 都提供模块 {module}，不能在同一个方案里同时选择");
            }
        }
        if !component.ini.is_empty()
            && let Some(previous) = inis.insert(component.ini.as_str(), name.as_str())
        {
            bail!(
                "组件 {previous} 和 {name} 都使用登记文件 {}，不能在同一个方案里同时选择",
                component.ini
            );
        }
    }
    Ok(())
}

/// 检查选中组件对父产品线程模型的约束。
///
/// 只校验：当前产品线程模型命中组件声明的禁止值时在求解阶段报错，不改写
/// 选择、不换线程模型。`remove` 时组件已经从选择中移除，不会触发自身约束。
fn check_thread_safety_constraints(
    reg: &Registry,
    sel: &Selection,
    order: &[&Target],
) -> Result<()> {
    let rules = crate::variant::active_thread_safety_conflicts(sel, order);
    if rules.is_empty() {
        return Ok(());
    }
    let product = reg.product_any()?;
    let current = product.selected_thread_safety.as_str();
    for rule in rules {
        if rule.value != current {
            continue;
        }
        let layer = crate::domain::for_product(product)?;
        let allowed: Vec<String> = layer
            .thread_safety()
            .map(|ts| {
                ts.support
                    .iter()
                    .filter(|value| *value != &rule.value)
                    .cloned()
                    .collect()
            })
            .unwrap_or_default();
        bail!(
            "{}",
            thread_safety_conflict_message(product, &rule, &allowed)
        );
    }
    Ok(())
}

fn thread_safety_conflict_message(
    product: &Target,
    rule: &crate::variant::ThreadSafetyRule,
    allowed: &[String],
) -> String {
    let series = if product.series.is_empty() {
        product.version.as_str()
    } else {
        product.series.as_str()
    };
    let product_name = format!("{}@{}", product.name, series);
    let current = product.selected_thread_safety.as_str();
    let current = if current.is_empty() {
        "（未选择）"
    } else {
        current
    };
    let head = if allowed.is_empty() {
        format!(
            "组件 {} 不能用于 thread_safety={} 的 {product_name}",
            rule.by, current
        )
    } else {
        format!(
            "组件 {} 只支持 thread-safety={}，当前 {product_name} 是 {current}",
            rule.by,
            allowed.join(" / ")
        )
    };
    let mut message = format!(
        "error[{}]: {head}（父产品主 unit；component:{} 的 {} 约束）",
        rule.id, rule.by, rule.mode
    );
    if rule.reason.is_empty() {
        message.push_str(&format!("\n  规则：{}（{}）", rule.recipe, rule.id));
    } else {
        message.push_str(&format!("\n  原因：{}", rule.reason));
    }
    let hint = if allowed.is_empty() {
        format!("移除组件 {}", rule.by)
    } else {
        format!(
            "改用 --thread-safety {} --reinstall，或移除组件 {}",
            allowed.join(" / "),
            rule.by
        )
    };
    message.push_str(&format!("\n  出路：{hint}"));
    message
}

/// 按最终依赖图把 Bundle 默认 Feature 并入构建用的 Feature 表。
///
/// `plan::resolve` 只负责在遍历依赖时消费默认 Feature（决定是否需要继续拉
/// `needs`）；渲染和构建还要拿到同一份 Feature 集合，才能生成对应的 configure
/// 参数。这里只处理已经进入 `order` 的依赖，不会因为某个包被绑定就应用默认值。
/// 返回新的表，不写回 State：Bundle 默认值每次求解重新计算，删掉默认后不会
/// 因为历史 state 继续生效。
pub fn with_dep_defaults(
    reg: &Registry,
    order: &[&Target],
    features: &BTreeMap<String, Vec<String>>,
    dep_defaults: &DepFeatureDefaults,
) -> Result<BTreeMap<String, Vec<String>>> {
    let mut out = features.clone();
    for target in order {
        if target.kind != Kind::Dep {
            continue;
        }
        let raw = features.get(&target.name).cloned().unwrap_or_default();
        if raw.is_empty() && !dep_defaults.contains_key(package_of(target)) {
            continue;
        }
        let enabled = eval_dep_features(reg, target, &raw, dep_defaults)?;
        out.insert(target.name.clone(), enabled);
    }
    // 下游（render / build）只接受真正的 feature 名，`-名字` / `-*` 到此为止。
    for feats in out.values_mut() {
        feats.retain(|item| !item.starts_with('-'));
        feats.sort();
        feats.dedup();
    }
    Ok(out)
}

fn package_of(target: &Target) -> &str {
    if target.package.is_empty() {
        &target.name
    } else {
        &target.package
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::bind::BundleLayer;
    use crate::recipe::{Feature, Profile, ProfileMode};

    fn dep(name: &str, needs: &[&str]) -> Target {
        Target {
            prebuilt: false,
            kind: Kind::Dep,
            name: name.into(),
            version: "1".into(),
            url: "https://example.com/x.tar.gz".into(),
            needs: needs
                .iter()
                .map(|s| crate::recipe::Need::from(*s))
                .collect(),
            ..blank()
        }
    }

    fn feature(needs: &[&str]) -> Feature {
        Feature {
            needs: needs
                .iter()
                .map(|s| crate::recipe::Need::from(*s))
                .collect(),
            component_needs: vec![],
            configure: vec![],
            configure_options: Default::default(),
            disable: vec![],
            make: vec![],
            tools: vec![],
            requires: Default::default(),
            artifacts: vec![],
            verify: vec![],
            desc: String::new(),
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
            needs: needs
                .iter()
                .map(|s| crate::recipe::Need::from(*s))
                .collect(),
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
            component_needs: vec![],
            tools: vec![],
            toolchain: None,
            compiler_conflicts: Vec::new(),
            bundled: vec![],
            bundled_disable: Default::default(),
            components: vec![],
            deps: Default::default(),
            profile: Default::default(),
            domain: Default::default(),
            selected_sections: Default::default(),
            selected_features: Vec::new(),
            feature_verify: Vec::new(),
            selected_thread_safety: String::new(),
            entry_override: String::new(),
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
            constraints: Default::default(),
            dep_configure: Default::default(),
            component_configure: Default::default(),
            prepare: vec![],
            feature_checks: Default::default(),
            features: Default::default(),
            ignored: Default::default(),
            runtime_ignore: Default::default(),
            runtime_libs: Default::default(),
            configure: vec![],
            configure_options: Default::default(),
            build: None,
            variant: None,
            artifacts: vec![],
            runtime_dirs: vec![],
            rebuild: None,
            lto: None,
            ccwrap: None,
            desc: String::new(),
            line: String::new(),
            series: String::new(),
            package: String::new(),
            catalog: String::new(),
            platform: String::new(),
            recipe: String::new(),
            definition: None,
            slot_line: String::new(),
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
        let order = ids(&resolve(
            &reg,
            "product:php@8.5.12",
            &sel,
            &features,
            &BTreeMap::new(),
        )
        .unwrap());
        assert!(pos(&order, "component:openssl") < pos(&order, "product:php@8.5.12"));
        assert!(pos(&order, "component:curl") < pos(&order, "product:php@8.5.12"));
        assert!(pos(&order, "product:php@8.5.12") < pos(&order, "component:swoole"));
        assert!(pos(&order, "product:php@8.5.12") < pos(&order, "component:xdebug"));
    }

    #[test]
    fn components_sharing_module_or_ini_are_rejected() {
        let mut other = external("other");
        other.modules = vec!["swoole".into()];
        let reg = Registry::from_targets(vec![
            dep("openssl", &[]),
            dep("libcurl", &[]),
            dep("nghttp2", &[]),
            bundled("openssl", &["openssl"]),
            bundled("curl", &["libcurl"]),
            external("swoole"),
            other,
            product(&["openssl", "curl", "swoole", "other"]),
        ])
        .unwrap();
        let sel = selection(&reg, &["other", "swoole"]);
        let features = sel.features(&reg);
        let err = resolve(
            &reg,
            "product:php@8.5.12",
            &sel,
            &features,
            &BTreeMap::new(),
        )
        .unwrap_err()
        .to_string();
        assert!(
            err.contains("swoole") && err.contains("other") && err.contains("都提供模块 swoole"),
            "{err}"
        );

        let mut clash_ini = external("other");
        clash_ini.modules = vec!["other".into()];
        clash_ini.ini = "20-swoole.ini".into();
        let reg = Registry::from_targets(vec![
            dep("openssl", &[]),
            dep("libcurl", &[]),
            dep("nghttp2", &[]),
            bundled("openssl", &["openssl"]),
            bundled("curl", &["libcurl"]),
            external("swoole"),
            clash_ini,
            product(&["openssl", "curl", "swoole", "other"]),
        ])
        .unwrap();
        let sel = selection(&reg, &["other", "swoole"]);
        let features = sel.features(&reg);
        let err = resolve(
            &reg,
            "product:php@8.5.12",
            &sel,
            &features,
            &BTreeMap::new(),
        )
        .unwrap_err()
        .to_string();
        assert!(err.contains("都使用登记文件 20-swoole.ini"), "{err}");
    }

    #[test]
    fn explicit_modes_are_honored() {
        let reg = fixture();
        let sel = selection(&reg, &["openssl", "curl=mode:shared", "swoole=mode:shared"]);
        let features = sel.features(&reg);
        let order = ids(&resolve(
            &reg,
            "product:php@8.5.12",
            &sel,
            &features,
            &BTreeMap::new(),
        )
        .unwrap());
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

        let order = ids(&resolve(
            &reg,
            "product:php@8.5.12",
            &sel,
            &features,
            &BTreeMap::new(),
        )
        .unwrap());
        assert!(pos(&order, "dep:nghttp2") < pos(&order, "dep:libcurl"));
        assert!(pos(&order, "dep:libcurl") < pos(&order, "component:curl"));
        assert!(pos(&order, "dep:libcurl") < pos(&order, "component:swoole"));
    }

    /// `dep:x[-f]` 显式关闭依赖 feature；同一列表里开和关同名 feature 直接报错。
    #[test]
    fn dep_features_can_be_explicitly_disabled() {
        let reg = fixture();
        let sel = selection(&reg, &["curl=dep:libcurl[-ssl]"]);
        assert_eq!(sel.features(&reg)["libcurl"], vec!["-ssl"]);

        let err = Selection::parse(&reg, &["curl=dep:libcurl[ssl,-ssl]".into()])
            .unwrap_err()
            .to_string();
        assert!(err.contains("不能同时开关 ssl"), "{err}");
    }

    /// 多个组件对同一依赖给出相反请求：关闭优先，并集不能把它吃掉。
    #[test]
    fn dep_feature_disable_wins_across_components() {
        let reg = fixture();
        let sel = selection(&reg, &["curl=dep:libcurl[ssl]", "swoole=dep:libcurl[-ssl]"]);
        assert_eq!(sel.features(&reg)["libcurl"], vec!["-ssl"]);
    }

    /// 显式关闭的 feature 不铺默认值；build_features 里也不保留 `-名字`。
    #[test]
    fn disabled_feature_suppresses_bundle_default() {
        let reg = fixture();
        let sel = Selection::default();
        let defaults = one_default(
            "libcurl",
            "ssl",
            BundleLayer::Global,
            "bundles/defaults.toml",
        );
        let features = BTreeMap::from([("libcurl".to_string(), vec!["-ssl".to_string()])]);
        let order = resolve(&reg, "dep:libcurl", &sel, &features, &defaults).unwrap();
        let order_ids = ids(&order);
        assert!(
            !order_ids.contains(&"dep:openssl".to_owned()),
            "关闭 ssl 后不应再拉 openssl: {order_ids:?}"
        );
        let effective = with_dep_defaults(&reg, &order, &features, &defaults).unwrap();
        assert!(
            effective["libcurl"].is_empty(),
            "{:?}",
            effective["libcurl"]
        );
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
        let order = ids(&resolve(
            &reg,
            "product:php@8.5.12",
            &sel,
            &features,
            &BTreeMap::new(),
        )
        .unwrap());
        assert!(pos(&order, "dep:c-ares") < pos(&order, "component:swoole"));

        let sel = selection(&reg, &["swoole=mode:shared"]);
        let order = ids(&resolve(
            &reg,
            "product:php@8.5.12",
            &sel,
            &BTreeMap::new(),
            &BTreeMap::new(),
        )
        .unwrap());
        assert!(!order.contains(&"dep:c-ares".to_owned()));
    }

    #[test]
    fn resolved_product_feature_needs_join_graph_without_mutating_definition() {
        let mut reg = fixture();
        reg.targets.insert("dep:extra".into(), dep("extra", &[]));
        let product = reg.targets.get_mut("product:php@8.5.12").unwrap();
        product.features.insert(
            "extra".into(),
            Feature {
                needs: vec!["extra".into()],
                ..Default::default()
            },
        );
        product.definition = Some(Box::new(crate::recipe::BuildDefinition {
            features: product.features.clone(),
            ..Default::default()
        }));
        product.selected_features = vec!["extra".to_owned()];

        let sel = Selection::default();
        let order = ids(&resolve(
            &reg,
            "product:php@8.5.12",
            &sel,
            &BTreeMap::new(),
            &BTreeMap::new(),
        )
        .unwrap());
        assert!(order.contains(&"dep:extra".to_owned()));
        let product = reg.get("product:php@8.5.12").unwrap();
        assert!(product.needs.is_empty());
        assert_eq!(
            product.features["extra"].needs,
            vec![crate::recipe::Need::from("extra")]
        );
        assert_eq!(
            product.definition.as_ref().unwrap().needs.len(),
            0,
            "BuildDefinition 不被图求解修改"
        );

        reg.targets
            .get_mut("product:php@8.5.12")
            .unwrap()
            .selected_features
            .clear();
        let order = ids(&resolve(
            &reg,
            "product:php@8.5.12",
            &sel,
            &BTreeMap::new(),
            &BTreeMap::new(),
        )
        .unwrap());
        assert!(!order.contains(&"dep:extra".to_owned()));
    }

    #[test]
    fn component_needs_join_the_build_order_before_the_parent() {
        let mut reg = fixture();
        reg.targets
            .insert("component:helper".into(), external("helper"));
        reg.targets
            .get_mut("component:swoole")
            .unwrap()
            .component_needs = vec!["helper".into()];
        let sel = Selection::default();
        let order = ids(&resolve(
            &reg,
            "product:php@8.5.12",
            &sel,
            &BTreeMap::new(),
            &BTreeMap::new(),
        )
        .unwrap());
        assert!(pos(&order, "component:helper") < pos(&order, "component:swoole"));
    }

    #[test]
    fn component_feature_needs_only_join_when_selected() {
        let mut reg = fixture();
        reg.targets
            .insert("component:helper".into(), external("helper"));
        let swoole = reg.targets.get_mut("component:swoole").unwrap();
        let mut feature = feature(&[]);
        feature.component_needs = vec!["helper".into()];
        swoole.features.insert("helper".into(), feature);

        let sel = Selection::default();
        let order = ids(&resolve(
            &reg,
            "product:php@8.5.12",
            &sel,
            &BTreeMap::new(),
            &BTreeMap::new(),
        )
        .unwrap());
        assert!(!order.contains(&"component:helper".to_owned()));

        let sel = selection(&reg, &["swoole=feature:[helper]"]);
        let order = ids(&resolve(
            &reg,
            "product:php@8.5.12",
            &sel,
            &BTreeMap::new(),
            &BTreeMap::new(),
        )
        .unwrap());
        assert!(pos(&order, "component:helper") < pos(&order, "component:swoole"));
    }

    #[test]
    fn unknown_component_need_is_rejected() {
        let mut reg = fixture();
        reg.targets
            .get_mut("component:swoole")
            .unwrap()
            .component_needs = vec!["nope".into()];
        let sel = Selection::default();
        let err = resolve(
            &reg,
            "product:php@8.5.12",
            &sel,
            &BTreeMap::new(),
            &BTreeMap::new(),
        )
        .unwrap_err()
        .to_string();
        assert!(err.contains("不存在的组件 component:nope"), "{err}");
    }

    #[test]
    fn component_dependency_cycle_is_rejected() {
        let mut reg = fixture();
        reg.targets
            .insert("component:helper".into(), external("helper"));
        reg.targets
            .get_mut("component:swoole")
            .unwrap()
            .component_needs = vec!["helper".into()];
        reg.targets
            .get_mut("component:helper")
            .unwrap()
            .component_needs = vec!["swoole".into()];
        let sel = Selection::default();
        let err = resolve(
            &reg,
            "product:php@8.5.12",
            &sel,
            &BTreeMap::new(),
            &BTreeMap::new(),
        )
        .unwrap_err()
        .to_string();
        assert!(err.contains("依赖成环"), "{err}");
        assert!(err.contains("component:swoole"), "{err}");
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
        let err = resolve(&reg, "dep:a", &sel, &BTreeMap::new(), &BTreeMap::new())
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
        assert!(
            resolve(
                &reg,
                "product:php@8.5.12",
                &sel,
                &BTreeMap::new(),
                &BTreeMap::new()
            )
            .is_ok()
        );
    }

    #[test]
    fn active_missing_dependency_names_the_consumer_and_dep() {
        let reg =
            Registry::from_targets(vec![bundled("curl", &["nope"]), product(&["curl"])]).unwrap();
        let sel = Selection::default();
        let err = resolve(
            &reg,
            "product:php@8.5.12",
            &sel,
            &BTreeMap::new(),
            &BTreeMap::new(),
        )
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
        let err = resolve(
            &reg,
            "product:php@8.5.12",
            &sel,
            &BTreeMap::new(),
            &BTreeMap::new(),
        )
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
        let err = resolve(
            &reg,
            "product:php@8.5.12",
            &sel,
            &BTreeMap::new(),
            &BTreeMap::new(),
        )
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
        let err = resolve(
            &reg,
            "product:php@8.5.12",
            &sel,
            &features,
            &BTreeMap::new(),
        )
        .unwrap_err()
        .to_string();
        assert!(err.contains("feature cares"), "{err}");
        assert!(err.contains("dep:c-ares"), "{err}");

        // 不启用该 feature 时不做检查。
        let sel = selection(&reg, &["swoole"]);
        let features = sel.features(&reg);
        assert!(
            resolve(
                &reg,
                "product:php@8.5.12",
                &sel,
                &features,
                &BTreeMap::new()
            )
            .is_ok()
        );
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
        let err = resolve(&reg, "openssl", &sel, &BTreeMap::new(), &BTreeMap::new())
            .unwrap_err()
            .to_string();
        assert!(err.contains("有歧义"), "{err}");
        assert!(
            resolve(
                &reg,
                "dep:openssl",
                &sel,
                &BTreeMap::new(),
                &BTreeMap::new()
            )
            .is_ok()
        );
        assert!(
            resolve(
                &reg,
                "product:php@8.5.12",
                &sel,
                &BTreeMap::new(),
                &BTreeMap::new()
            )
            .is_ok()
        );
    }

    /// 造一个「当前环境不可用」的 feature：宿主没有这条命令（§14.3）。
    fn unavailable_quantum(reg: &mut Registry) {
        reg.targets.insert("dep:c-ares".into(), dep("c-ares", &[]));
        reg.targets.get_mut("dep:openssl").unwrap().features.insert(
            "quantum".into(),
            Feature {
                needs: vec!["c-ares".into()],
                requires: crate::recipe::Requires {
                    commands: vec!["definitely-not-a-phprt-command".into()],
                    ..Default::default()
                },
                ..feature(&[])
            },
        );
    }

    fn one_default(
        package: &str,
        feature: &str,
        source: BundleLayer,
        file: &str,
    ) -> DepFeatureDefaults {
        BTreeMap::from([(
            package.to_owned(),
            BTreeMap::from([(
                feature.to_owned(),
                DepFeatureDefault {
                    feature: feature.to_owned(),
                    negative: false,
                    source,
                    source_file: file.into(),
                    table: String::new(),
                },
            )]),
        )])
    }

    /// 全局默认不可用：warning 并跳过，不把它的 needs 拉进闭包。
    #[test]
    fn global_default_feature_unavailable_warns_and_is_skipped() {
        let mut reg = fixture();
        unavailable_quantum(&mut reg);
        let sel = Selection::default();
        let defaults = one_default("openssl", "quantum", BundleLayer::Global, "global.toml");
        let order = ids(&resolve(
            &reg,
            "product:php@8.5.12",
            &sel,
            &BTreeMap::new(),
            &defaults,
        )
        .unwrap());
        assert!(
            !order.contains(&"dep:c-ares".to_owned()),
            "全局不可用默认必须跳过，不引入依赖: {order:?}"
        );
    }

    /// Bundle 默认不可用：产品 / 系列层与全局层一致，提示并丢弃，不引入依赖。
    #[test]
    fn product_and_series_default_feature_unavailable_warn_and_skip() {
        for (source, file) in [
            (BundleLayer::Product, "bundles/php/defaults.toml"),
            (BundleLayer::Series, "bundles/php/8.5.toml"),
        ] {
            let mut reg = fixture();
            unavailable_quantum(&mut reg);
            let sel = Selection::default();
            let defaults = one_default("openssl", "quantum", source, file);
            let order = ids(&resolve(
                &reg,
                "product:php@8.5.12",
                &sel,
                &BTreeMap::new(),
                &defaults,
            )
            .unwrap());
            assert!(
                !order.contains(&"dep:c-ares".to_owned()),
                "产品/系列不可用默认必须丢弃: {order:?}"
            );
        }
    }

    /// `dep_options` 命中的默认不可用时提示并丢弃，不引入 needs。
    #[test]
    fn stronger_source_decides_the_unavailable_policy() {
        let mut reg = fixture();
        unavailable_quantum(&mut reg);
        let mut bundle = crate::bundle::Bundle::default();
        let mut resolved = crate::options::ResolvedDepOptions::default();
        resolved.features.insert(
            "quantum".into(),
            crate::options::OptionOrigin {
                layer: BundleLayer::Product,
                source_file: "bundle.toml".into(),
                table: "dep_options.openssl".into(),
            },
        );
        bundle.dep_options.insert(
            crate::options::DepOptionKey {
                slot: "openssl".into(),
                package: "openssl".into(),
                line: "3.5".into(),
            },
            resolved,
        );
        let mut bindings = crate::bind::Bindings::default();
        bindings.lines.insert(
            "openssl".into(),
            crate::bind::BoundLine {
                package: "openssl".into(),
                line: "3.5".into(),
                virtual_line: "3.5".into(),
            },
        );
        let defaults = crate::bind::resolve_dep_feature_defaults(&bundle, &bindings);

        let sel = Selection::default();
        let order = ids(&resolve(
            &reg,
            "product:php@8.5.12",
            &sel,
            &BTreeMap::new(),
            &defaults,
        )
        .unwrap());
        assert!(!order.contains(&"dep:c-ares".to_owned()));
    }

    /// 用户已明确选择的 Feature：Bundle 默认不再重复检查（用户来源优先级最高）。
    #[test]
    fn user_selection_outranks_bundle_default() {
        let mut reg = fixture();
        unavailable_quantum(&mut reg);
        let sel = Selection::default();
        // 用户显式选了 quantum（这里手工构造 features，绕过选择期的可用性检查）。
        let mut features = BTreeMap::from([("openssl".into(), vec!["quantum".to_owned()])]);
        // 产品默认也声明了 quantum；只应用一次，按用户来源不报错。
        let defaults = one_default(
            "openssl",
            "quantum",
            BundleLayer::Product,
            "bundles/php/defaults.toml",
        );
        let order = ids(&resolve(&reg, "product:php@8.5.12", &sel, &features, &defaults).unwrap());
        assert!(
            order.contains(&"dep:c-ares".to_owned()),
            "用户选择的 feature needs 仍要进闭包: {order:?}"
        );
        features.clear();
        // 同一默认在没有用户选择时按 Bundle 默认策略提示并丢弃。
        let order = ids(&resolve(&reg, "product:php@8.5.12", &sel, &features, &defaults).unwrap());
        assert!(
            !order.contains(&"dep:c-ares".to_owned()),
            "不可用的 Bundle 默认不应引入依赖: {order:?}"
        );
    }

    /// 构建用 Feature 表要带上已经进入最终依赖图的 Bundle 默认。
    #[test]
    fn build_features_include_defaults_for_deps_in_the_graph() {
        let reg = fixture();
        let sel = Selection::default();
        let defaults = one_default(
            "libcurl",
            "ssl",
            BundleLayer::Global,
            "bundles/defaults.toml",
        );
        let features = BTreeMap::new();
        let order = resolve(&reg, "dep:libcurl", &sel, &features, &defaults).unwrap();
        let effective = with_dep_defaults(&reg, &order, &features, &defaults).unwrap();
        assert_eq!(effective["libcurl"], vec!["ssl"]);
        // 原始输入不被修改；State 不记录 Bundle 默认。
        assert!(features.is_empty());
    }

    /// 未进入最终依赖闭包的 package 不消费默认，也不检查、不提示（§6）。
    #[test]
    fn default_for_package_outside_closure_is_not_consumed() {
        let mut reg = fixture();
        unavailable_quantum(&mut reg);
        let sel = Selection::default();
        // 空选择下 libcurl 的 nghttp2 feature 不启用，dep:nghttp2 不进闭包。
        let defaults = one_default("nghttp2", "quantum", BundleLayer::Product, "defaults.toml");
        assert!(
            resolve(
                &reg,
                "product:php@8.5.12",
                &sel,
                &BTreeMap::new(),
                &defaults
            )
            .is_ok(),
            "闭包外的包不消费默认 Feature"
        );
    }

    /// Recipe 顶层 PLATFORM 只在节点进入最终依赖图后检查（§9）。
    #[test]
    fn recipe_platform_is_checked_only_for_nodes_in_the_final_graph() {
        let mut component = external("x");
        component.platform = "cfg(target_os = \"macos\")".to_owned();

        // 产品没有启用这个组件：预加载的 recipe 不触发平台错误。
        let reg = Registry::from_targets([product(&[]), component.clone()]).unwrap();
        let sel = Selection::default();
        resolve(
            &reg,
            "product:php@8.5.12",
            &sel,
            &BTreeMap::new(),
            &BTreeMap::new(),
        )
        .unwrap();

        // 组件进入产品闭包后才检查。
        let reg = Registry::from_targets([product(&["x"]), component]).unwrap();
        let err = resolve(
            &reg,
            "product:php@8.5.12",
            &sel,
            &BTreeMap::new(),
            &BTreeMap::new(),
        )
        .unwrap_err()
        .to_string();
        assert!(err.starts_with("component:x 不支持当前平台"), "{err}");
    }

    #[test]
    fn bundled_or_system_source_drops_the_dep_from_the_build_graph() {
        let mut reg = fixture();
        let sel = Selection::default();
        let order = resolve(
            &reg,
            "product:php@8.5.12",
            &sel,
            &BTreeMap::new(),
            &BTreeMap::new(),
        )
        .unwrap();
        assert!(ids(&order).contains(&"dep:libcurl".to_owned()));

        for source in [DepSource::Bundled, DepSource::System] {
            reg.dep_sources.insert("libcurl".into(), source);
            let order = resolve(
                &reg,
                "product:php@8.5.12",
                &sel,
                &BTreeMap::new(),
                &BTreeMap::new(),
            )
            .unwrap();
            assert!(
                !ids(&order).contains(&"dep:libcurl".to_owned()),
                "{source} 不应生成 dep:libcurl 构建节点"
            );
        }
    }

    #[test]
    fn negative_default_in_a_stronger_layer_cancels_global_default() {
        let reg = fixture();
        let target = reg.get("dep:libcurl").unwrap();
        let def = |feature: &str, source: BundleLayer, negative: bool| DepFeatureDefault {
            feature: feature.into(),
            negative,
            source,
            source_file: "bundle.toml".into(),
            table: String::new(),
        };
        let mut defaults: DepFeatureDefaults = BTreeMap::new();
        let mut set: BTreeMap<String, DepFeatureDefault> = BTreeMap::new();
        set.insert("ssl".into(), def("ssl", BundleLayer::Global, false));
        set.insert("nghttp2".into(), def("nghttp2", BundleLayer::Global, false));
        // 系列层用负默认减掉全局的 ssl。
        set.insert("ssl".into(), def("ssl", BundleLayer::Series, true));
        defaults.insert("libcurl".into(), set);

        assert_eq!(
            eval_dep_features(&reg, target, &[], &defaults).unwrap(),
            ["nghttp2"]
        );
        // 显式开启可以抵消负默认，其余默认值保留。
        assert_eq!(
            eval_dep_features(&reg, target, &["ssl".into()], &defaults).unwrap(),
            ["nghttp2", "ssl"]
        );
        // 精确集合：-* 加上列出的项。
        assert_eq!(
            eval_dep_features(&reg, target, &["-*".into(), "ssl".into()], &defaults).unwrap(),
            ["ssl"]
        );
        // -* 连默认值一起清掉。
        assert!(
            eval_dep_features(&reg, target, &["-*".into()], &defaults)
                .unwrap()
                .is_empty()
        );
    }
}
