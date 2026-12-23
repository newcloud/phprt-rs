//! `--lock` 的解析输入：从 state 生成 resolver 用的版本 pin。
//!
//! 关键约束：pin 只在“当前待解析方案”里生成。state 里已经被 remove 的组件
//! 和它们的历史依赖不参与当前解析，所以调用方必须先算当前方案的节点闭包，
//! 再和 state 求交，不能直接把整份 state 铺成 pin。
//!
//! 数据流：
//!
//! ```text
//! CLI / current scheme -> desired components -> 当前依赖闭包
//!   -> 与 state 求交 -> EffectivePins -> bind::resolve -> plan
//! ```

use std::collections::{BTreeMap, BTreeSet};

use anyhow::{Result, bail};

use crate::bind::{Bindings, SlotChoice};
use crate::catalog::Catalog;
use crate::state::ProjectState;

/// CLI 对一个依赖槽给出的新选择：包身份加线，可能再带精确补丁。
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct CliPin {
    pub choice: SlotChoice,
    /// `Some` 表示显式补丁。
    pub version: Option<String>,
}

/// 命令行 `--dep` 的一条选择。
///
/// `provider` / `version` 决定版本线；`source` / `variant` 是显式构建意图；
/// `features` 是依赖自己的开关，不改变绑定。
#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub struct DepSpec {
    pub name: String,
    /// 实际提供该依赖槽的包；None 表示默认提供者（同名包或唯一候选）。
    pub provider: Option<String>,
    pub version: Option<String>,
    /// `[f1,-f2]`：启用 / 显式关闭依赖自己的 feature。
    pub features: Vec<String>,
    /// 显式库形态：shared / static；None 表示按 link unit 自动推导。
    pub variant: Option<String>,
    /// 依赖来源：managed / bundled / system；None 表示按默认链决定。
    pub source: Option<String>,
}

impl DepSpec {
    /// 只有带 provider / version 时才需要生成版本 pin。
    pub fn needs_pin(&self) -> bool {
        self.provider.is_some() || self.version.is_some()
    }

    /// 旧写法 `包@线` / `线`，用于错误信息和兼容测试。
    pub fn render_value(&self) -> String {
        match (&self.provider, &self.version) {
            (Some(provider), Some(version)) => format!("{provider}@{version}"),
            (None, Some(version)) => version.clone(),
            _ => String::new(),
        }
    }
}

/// 解析所有 `--dep` 参数；参数之间和单个参数用 `;` 分隔都等价。
pub fn parse_dep_specs(args: &[String]) -> Result<Vec<DepSpec>> {
    let list = crate::spec::parse_spec_list(args)?;
    let mut out = Vec::new();
    for spec in list.specs {
        let mut dep = DepSpec {
            name: spec.name.clone(),
            ..DepSpec::default()
        };
        if spec.bare.is_none() && spec.attributes.is_empty() {
            anyhow::bail!(
                "--dep {} 写法不合法，应为 槽=版本线 或 槽=属性:值",
                spec.name
            );
        }
        if let Some(bare) = &spec.bare {
            if bare.is_empty() {
                anyhow::bail!("--dep {} 的版本线不能为空", spec.name);
            }
            match bare.split_once('@') {
                Some((package, line)) if !package.is_empty() && !line.is_empty() => {
                    dep.provider = Some(package.to_owned());
                    dep.version = Some(line.to_owned());
                }
                Some(_) => anyhow::bail!("{} 的版本线 {bare} 写法不合法，应为 包@线", spec.name),
                None => dep.version = Some(bare.clone()),
            }
            out.push(dep);
            continue;
        }
        for attr in &spec.attributes {
            match attr.key.as_str() {
                "provider" => {
                    let crate::spec::SpecValue::Scalar(value) = &attr.value else {
                        anyhow::bail!("--dep {} 的 provider: 只接受一个包名", spec.name);
                    };
                    if value.is_empty() {
                        anyhow::bail!("--dep {} 的 provider: 后面缺少包名", spec.name);
                    }
                    dep.provider = Some(value.clone());
                }
                "version" => {
                    let crate::spec::SpecValue::Scalar(value) = &attr.value else {
                        anyhow::bail!("--dep {} 的 version: 只接受一个版本线", spec.name);
                    };
                    if value.is_empty() {
                        anyhow::bail!("--dep {} 的 version: 后面缺少版本线", spec.name);
                    }
                    dep.version = Some(value.clone());
                }
                "feature" => {
                    let crate::spec::SpecValue::List(items) = &attr.value else {
                        anyhow::bail!(
                            "--dep {} 的 feature: 后面必须写方括号，例如 feature:[-brotli]",
                            spec.name
                        );
                    };
                    let expr = crate::spec::FeatureExpr::from_list(items).map_err(|err| {
                        anyhow::anyhow!("--dep {} 的 feature 表达式不合法：{err}", spec.name)
                    })?;
                    dep.features = expr.to_tokens();
                }
                "variant" => {
                    let crate::spec::SpecValue::Scalar(value) = &attr.value else {
                        anyhow::bail!("--dep {} 的 variant: 只接受 shared 或 static", spec.name);
                    };
                    if !matches!(value.as_str(), "shared" | "static") {
                        anyhow::bail!(
                            "--dep {} 的 variant:{value} 不合法，只能是 shared 或 static",
                            spec.name
                        );
                    }
                    dep.variant = Some(value.clone());
                }
                "source" => {
                    let crate::spec::SpecValue::Scalar(value) = &attr.value else {
                        anyhow::bail!(
                            "--dep {} 的 source: 只接受 managed / bundled / system",
                            spec.name
                        );
                    };
                    if !matches!(value.as_str(), "managed" | "bundled" | "system") {
                        anyhow::bail!(
                            "--dep {} 的 source:{value} 不合法，只能是 managed / bundled / system",
                            spec.name
                        );
                    }
                    dep.source = Some(value.clone());
                }
                other => anyhow::bail!(
                    "--dep {} 里有未知属性 {other}\
                     （只支持 source: / provider: / version: / variant: / feature:）",
                    spec.name
                ),
            }
        }
        if dep.provider.is_some() && dep.version.is_none() {
            anyhow::bail!("--dep {} 的 provider: 需要和 version: 一起用", spec.name);
        }
        out.push(dep);
    }
    Ok(out)
}

/// CLI `--component` / `--dep` 显式线的集合；组件与依赖分开保存，允许同名。
#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub struct CliPins {
    pub components: BTreeMap<String, CliPin>,
    pub deps: BTreeMap<String, CliPin>,
}

/// resolver 的锁定输入。组件与依赖各自保存，`lines` / `versions` 是依赖槽。
#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub struct EffectivePins {
    pub lines: BTreeMap<String, SlotChoice>,
    pub component_lines: BTreeMap<String, SlotChoice>,
    pub versions: BTreeMap<String, String>,
    pub component_versions: BTreeMap<String, String>,
}

/// 把 CLI 值规范成线或补丁。
///
/// 写法是 `[包@]线` 或 `[包@]补丁`；省略包名时用依赖槽的默认提供者。
#[cfg(test)]
pub fn cli_pin(
    catalog: &Catalog,
    metas: &[crate::recipe::RecipeMeta],
    name: &str,
    value: &str,
) -> Result<CliPin> {
    let value = value.strip_prefix("version:").unwrap_or(value);
    let (provider, version) = match value.split_once('@') {
        Some((package, line)) if !package.is_empty() && !line.is_empty() => {
            (Some(package.to_owned()), line.to_owned())
        }
        Some(_) => bail!("{name} 的版本线 {value} 写法不合法，应为 包@线"),
        None if !value.is_empty() => (None, value.to_owned()),
        None => bail!("{name} 的版本线不能为空"),
    };
    pin(
        catalog,
        metas,
        &DepSpec {
            name: name.to_owned(),
            provider,
            version: Some(version),
            features: Vec::new(),
            variant: None,
            source: None,
        },
    )
}

/// 把 CLI `--component 组件=version:...` 规范成组件版本 pin。
///
/// 组件使用产品限定后的 catalog 段；这里不把组件 pin 当成依赖 provider 解析。
pub fn cli_component_pin(
    catalog: &Catalog,
    metas: &[crate::recipe::RecipeMeta],
    product: &str,
    name: &str,
    value: &str,
) -> Result<CliPin> {
    let value = value.strip_prefix("version:").unwrap_or(value);
    if value.is_empty() {
        bail!("{name} 的版本线不能为空");
    }
    let meta = metas
        .iter()
        .find(|meta| {
            meta.kind == crate::recipe::Kind::Component
                && meta.product.as_deref() == Some(product)
                && meta.name == name
        })
        .ok_or_else(|| anyhow::anyhow!("未知组件 component:{name}"))?;
    let section = if meta.catalog.is_empty() {
        name
    } else {
        meta.catalog.as_str()
    };
    let lines = catalog
        .lines(section)
        .ok_or_else(|| anyhow::anyhow!("「{name}」没有可选版本（catalog 里没有这个组件）"))?;
    if lines.contains_key(value) {
        return Ok(CliPin {
            choice: SlotChoice::bare(value),
            version: None,
        });
    }
    for (line, artifacts) in lines {
        if artifacts.iter().any(|artifact| artifact.version == value) {
            return Ok(CliPin {
                choice: SlotChoice::bare(line),
                version: Some(value.to_owned()),
            });
        }
    }
    let labels: Vec<String> = lines
        .iter()
        .map(|(line, artifacts)| {
            let versions: Vec<&str> = artifacts
                .iter()
                .map(|artifact| artifact.version.as_str())
                .collect();
            format!("{line}（{}）", versions.join("/"))
        })
        .collect();
    bail!(
        "{name} 的版本 {value} 不在组件 catalog（{section}，可用：{}）",
        labels.join(", ")
    )
}

/// 把一条解析好的 `--dep` 选择规范成线或补丁。
pub fn pin(
    catalog: &Catalog,
    metas: &[crate::recipe::RecipeMeta],
    spec: &DepSpec,
) -> Result<CliPin> {
    let name = spec.name.as_str();
    let Some(version) = spec.version.as_deref() else {
        bail!("{name} 的版本线不能为空");
    };
    let explicit = spec.provider.is_some();
    let package = match &spec.provider {
        Some(package) => package.clone(),
        None => crate::bind::default_package(catalog, metas, name)?,
    };
    let value = version.to_owned();
    let lines = catalog
        .lines(crate::bind::section_of(metas, &package))
        .ok_or_else(|| anyhow::anyhow!("「{package}」没有可选版本（catalog 里没有这个包）"))?;
    let choice = |line: &str| {
        if explicit {
            SlotChoice::named(&package, line)
        } else {
            SlotChoice::bare(line)
        }
    };
    if lines.contains_key(&value) {
        return Ok(CliPin {
            choice: choice(&value),
            version: None,
        });
    }
    for (line, artifacts) in lines {
        if artifacts.iter().any(|artifact| artifact.version == value) {
            return Ok(CliPin {
                choice: choice(line),
                version: Some(value.clone()),
            });
        }
    }
    let labels: Vec<String> = lines
        .iter()
        .map(|(line, artifacts)| {
            let versions: Vec<&str> = artifacts
                .iter()
                .map(|artifact| artifact.version.as_str())
                .collect();
            format!("{line}（{}）", versions.join("/"))
        })
        .collect();
    bail!(
        "{name} 的版本 {value} 不在 {package} 的 catalog（可用：{}）",
        labels.join(", ")
    )
}

/// 生成 resolver 输入。
///
/// `desired` 是当前方案的组件 + 当前依赖闭包；组件与依赖分别写入
/// `component_lines` / `lines`，同名时互不覆盖。
#[cfg(test)]
pub fn effective_pins(
    state: &ProjectState,
    desired: &BTreeSet<String>,
    bundled: &BTreeSet<String>,
    cli: &BTreeMap<String, CliPin>,
    lock: bool,
) -> EffectivePins {
    let mut pins = EffectivePins::default();
    for name in desired {
        if let Some(component) = state.components.get(name)
            && !bundled.contains(name)
        {
            if !component.line.is_empty() {
                pins.component_lines
                    .insert(name.clone(), SlotChoice::bare(&component.line));
            }
            if lock && !component.version.is_empty() {
                pins.component_versions
                    .insert(name.clone(), component.version.clone());
            }
        }
        if let Some(dep) = state.deps.get(name) {
            if !dep.line.is_empty() {
                pins.lines.insert(
                    name.clone(),
                    SlotChoice::named(dep.package_name(name), &dep.line),
                );
            }
            if lock && !dep.version.is_empty() {
                pins.versions.insert(name.clone(), dep.version.clone());
            }
        }
    }
    // 用户显式钉过的线仍然有效；它和 state 记录一致时不会改变结果。
    for (name, choice) in &state.component_bindings {
        if desired.contains(name) && !choice.line.is_empty() {
            pins.component_lines
                .insert(name.clone(), choice.clone());
        }
    }
    for (name, choice) in &state.bindings {
        if desired.contains(name) && !choice.line.is_empty() {
            pins.lines.insert(name.clone(), choice.clone());
        }
    }
    // CLI 是完整覆盖：选了新线就丢掉同名的旧补丁，不能留下旧 line 的约束。
    for (name, pin) in cli {
        pins.lines.insert(name.clone(), pin.choice.clone());
        match &pin.version {
            Some(version) => {
                pins.versions.insert(name.clone(), version.clone());
            }
            None => {
                pins.versions.remove(name);
            }
        }
    }
    pins
}

/// `scheme --lock` 导出的精确补丁表：组件与依赖分开。
#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub struct ExactVersions {
    pub components: BTreeMap<String, String>,
    pub deps: BTreeMap<String, String>,
}

/// `scheme --lock` 导出用的精确补丁表。
///
/// 版本来源按优先级取：state 记录的实际版本 > 本次解析选中的 artifact。
///
/// - bundled 组件的 `version` 是产品补丁，不是它自己的源码版本，跳过；
///   同名的依赖库（如 dep openssl）仍有独立版本，照常导出；
/// - `desired_components` / `desired_deps` 是当前闭包，已删除组件或不在闭包
///   里的历史依赖不导出；
/// - state 里记录的旧补丁必须仍能在 catalog 里找到，否则直接报错，不静默回落；
/// - 闭包内没有 state 记录的节点用 `resolved` 补齐，不能整条 pin 都漏掉。
#[allow(clippy::too_many_arguments)]
pub fn exact_versions(
    catalog: &Catalog,
    metas: &[crate::recipe::RecipeMeta],
    state: &ProjectState,
    product: &str,
    bundled: &BTreeSet<String>,
    desired_components: &BTreeSet<String>,
    desired_deps: &BTreeSet<String>,
    resolved: &Bindings,
) -> Result<ExactVersions> {
    let mut exact = ExactVersions::default();

    // 组件：只有外部组件有独立源码版本；bundled 组件的 version 是产品补丁。
    for name in desired_components {
        if name == product || bundled.contains(name) {
            continue;
        }
        let version = state
            .components
            .get(name)
            .map(|component| component.version.clone())
            .filter(|version| !version.is_empty())
            .or_else(|| {
                resolved
                    .component_artifacts
                    .get(name)
                    .map(|artifact| artifact.version.clone())
            });
        let Some(version) = version else {
            bail!("闭包里的组件 {name} 没有解析出 artifact，无法生成可复现的 lock");
        };
        let meta = metas.iter().find(|meta| {
            meta.kind == crate::recipe::Kind::Component
                && meta.product.as_deref() == Some(product)
                && meta.name == *name
        });
        let Some(meta) = meta else {
            bail!("闭包里的组件 {name} 没有 recipe 元数据，无法生成 lock");
        };
        let line = state
            .components
            .get(name)
            .map(|component| component.line.clone())
            .filter(|line| !line.is_empty())
            .or_else(|| {
                resolved
                    .component_lines
                    .get(name)
                    .map(|bound| bound.line.clone())
            })
            .unwrap_or_default();
        let section = if meta.catalog.is_empty() {
            name.as_str()
        } else {
            meta.catalog.as_str()
        };
        if line.is_empty() || catalog.artifact_for(section, &line, &version).is_none() {
            let versions: Vec<&str> = catalog
                .lines(section)
                .and_then(|lines| lines.get(&line))
                .map(|artifacts| {
                    artifacts
                        .iter()
                        .map(|artifact| artifact.version.as_str())
                        .collect()
                })
                .unwrap_or_default();
            bail!(
                "lock 里的组件 {name} {version} 不在 catalog（{section} 线 {} 可用：{}）；\
                 用 phprt update {}@{} 升级，或在 catalog 里保留旧补丁",
                line,
                versions.join(", "),
                state.product,
                state.series
            );
        }
        exact.components.insert(name.clone(), version);
    }

    // 依赖：按依赖槽取 state.deps 或本次解析绑定。
    for name in desired_deps {
        if name == product {
            continue;
        }
        let version = state
            .deps
            .get(name)
            .map(|dep| dep.version.clone())
            .filter(|version| !version.is_empty())
            .or_else(|| {
                resolved
                    .artifacts
                    .get(name)
                    .map(|artifact| artifact.version.clone())
            });
        let Some(version) = version else {
            bail!("闭包里的依赖 {name} 没有解析出 artifact，无法生成可复现的 lock");
        };
        let package = state
            .deps
            .get(name)
            .map(|dep| dep.package_name(name).to_owned())
            .or_else(|| {
                resolved
                    .lines
                    .get(name)
                    .map(|bound| bound.package.clone())
            })
            .unwrap_or_else(|| name.clone());
        let line = state
            .deps
            .get(name)
            .map(|dep| dep.line.clone())
            .filter(|line| !line.is_empty())
            .or_else(|| resolved.lines.get(name).map(|bound| bound.line.clone()))
            .unwrap_or_default();
        let section = crate::bind::section_of(metas, &package);
        if line.is_empty() || catalog.artifact_for(section, &line, &version).is_none() {
            let versions: Vec<&str> = catalog
                .lines(section)
                .and_then(|lines| lines.get(&line))
                .map(|artifacts| {
                    artifacts
                        .iter()
                        .map(|artifact| artifact.version.as_str())
                        .collect()
                })
                .unwrap_or_default();
            bail!(
                "lock 里的 {name} {version} 不在 catalog（{package} 线 {} 可用：{}）；\
                 用 phprt update {}@{} 升级，或在 catalog 里保留旧补丁",
                line,
                versions.join(", "),
                state.product,
                state.series
            );
        }
        exact.deps.insert(name.clone(), version);
    }
    Ok(exact)
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::state::{ComponentState, DepState};
    use std::collections::BTreeMap;

    fn package_catalog() -> Catalog {
        let root = std::path::PathBuf::from(env!("CARGO_MANIFEST_DIR"));
        let resources = crate::package::Resources::discover(&root).unwrap();
        resources.load().unwrap().1.to_catalog()
    }

    fn package_metas(catalog: &Catalog) -> Vec<crate::recipe::RecipeMeta> {
        let root = std::path::PathBuf::from(env!("CARGO_MANIFEST_DIR"));
        let resources = crate::package::Resources::discover(&root).unwrap();
        let (packages, _) = resources.load().unwrap();
        crate::recipe::load_package_metas(
            &resources.packages_root,
            &packages,
            catalog,
            &crate::recipe::DeclarationCache::default(),
            &crate::platform::PlatformContext::default(),
        )
        .unwrap()
    }

    fn state() -> ProjectState {
        let mut state = ProjectState {
            version: 4,
            active: true,
            product: "php".into(),
            series: "8.5".into(),
            installed_version: "8.5.12".into(),
            ..ProjectState::default()
        };
        state.components.insert(
            "swoole".into(),
            ComponentState {
                line: "6.2".into(),
                version: "6.2.5".into(),
                mode: "shared".into(),
                ..Default::default()
            },
        );
        state.components.insert(
            "redis".into(),
            ComponentState {
                line: "6.3".into(),
                version: "6.3.1".into(),
                mode: "shared".into(),
                ..Default::default()
            },
        );
        state.deps.insert(
            "openssl".into(),
            DepState {
                package: "openssl".into(),
                line: "3.5".into(),
                version: "3.5.9".into(),
                ..Default::default()
            },
        );
        state.deps.insert(
            "zlib".into(),
            DepState {
                package: "zlib".into(),
                line: "1.3".into(),
                version: "1.3.2".into(),
                ..Default::default()
            },
        );
        state.deps.insert(
            "hiredis".into(),
            DepState {
                package: "hiredis".into(),
                line: "1.2".into(),
                version: "1.2.0".into(),
                ..Default::default()
            },
        );
        state
    }

    fn names(items: &[&str]) -> BTreeSet<String> {
        items.iter().map(|s| s.to_string()).collect()
    }

    #[test]
    fn pins_only_cover_the_current_scheme_closure() {
        // 当前方案只剩 php + swoole；redis 和它带来的 hiredis 只是历史记录。
        let pins = effective_pins(
            &state(),
            &names(&["php", "swoole", "openssl"]),
            &names(&["openssl"]),
            &BTreeMap::new(),
            true,
        );
        assert_eq!(pins.component_lines["swoole"].line, "6.2");
        assert_eq!(pins.component_versions["swoole"], "6.2.5");
        assert_eq!(pins.versions["openssl"], "3.5.9");
        assert!(!pins.component_lines.contains_key("redis"));
        assert!(!pins.component_versions.contains_key("redis"));
        assert!(!pins.lines.contains_key("hiredis"));
        assert!(!pins.versions.contains_key("hiredis"));
    }

    #[test]
    fn without_lock_only_lines_are_pinned() {
        let pins = effective_pins(
            &state(),
            &names(&["swoole", "openssl", "zlib"]),
            &names(&["openssl"]),
            &BTreeMap::new(),
            false,
        );
        assert_eq!(pins.component_lines["swoole"].line, "6.2");
        assert_eq!(pins.lines["zlib"].line, "1.3");
        assert!(pins.versions.is_empty());
    }

    #[test]
    fn bundled_component_version_is_not_a_source_patch() {
        let mut state = state();
        state.components.insert(
            "openssl".into(),
            ComponentState {
                line: "3.5".into(),
                version: "8.5.12".into(),
                mode: "static".into(),
                ..Default::default()
            },
        );
        let pins = effective_pins(
            &state,
            &names(&["openssl"]),
            &names(&["openssl"]),
            &BTreeMap::new(),
            true,
        );
        // 组件 openssl 跟随产品补丁；同名依赖库的 3.5.9 仍然要锁。
        assert_eq!(pins.versions["openssl"], "3.5.9");
    }

    #[test]
    fn stale_bindings_of_removed_components_are_not_pinned() {
        let mut state = state();
        state
            .bindings
            .insert("redis".into(), SlotChoice::bare("6.3"));
        state
            .bindings
            .insert("openssl".into(), SlotChoice::bare("3.5"));
        let pins = effective_pins(
            &state,
            &names(&["php", "swoole", "openssl"]),
            &names(&["openssl"]),
            &BTreeMap::new(),
            true,
        );
        assert!(!pins.lines.contains_key("redis"));
        assert_eq!(pins.lines["openssl"].line, "3.5");
    }

    #[test]
    fn cli_line_replaces_the_whole_binding() {
        let cli = BTreeMap::from([(
            "openssl".to_owned(),
            CliPin {
                choice: SlotChoice::bare("4.0"),
                version: None,
            },
        )]);
        let pins = effective_pins(
            &state(),
            &names(&["openssl"]),
            &names(&["openssl"]),
            &cli,
            true,
        );
        assert_eq!(pins.lines["openssl"].line, "4.0");
        assert!(!pins.versions.contains_key("openssl"));
    }

    #[test]
    fn cli_patch_replaces_the_whole_binding() {
        let cli = BTreeMap::from([(
            "openssl".to_owned(),
            CliPin {
                choice: SlotChoice::bare("4.0"),
                version: Some("4.0.0".to_owned()),
            },
        )]);
        let pins = effective_pins(
            &state(),
            &names(&["openssl"]),
            &names(&["openssl"]),
            &cli,
            true,
        );
        assert_eq!(pins.lines["openssl"].line, "4.0");
        assert_eq!(pins.versions["openssl"], "4.0.0");
    }

    #[test]
    fn updated_state_is_the_next_lock_baseline() {
        let mut state = state();
        // 模拟一次成功的 update：线不变，版本跟着 catalog 前进。
        state.deps.get_mut("openssl").unwrap().version = "3.5.10".into();
        let pins = effective_pins(
            &state,
            &names(&["openssl"]),
            &names(&["openssl"]),
            &BTreeMap::new(),
            true,
        );
        assert_eq!(pins.versions["openssl"], "3.5.10");
    }

    #[test]
    fn exact_versions_only_cover_the_current_closure() {
        let catalog = package_catalog();
        let metas = package_metas(&catalog);
        let mut state = state();
        // 已删除组件留下的历史依赖，而且这个补丁已经不在 catalog。
        state.deps.insert(
            "libxml2".into(),
            DepState {
                package: "libxml2".into(),
                line: "2.15".into(),
                version: "2.15.0".into(),
                ..Default::default()
            },
        );
        let bundled = names(&["openssl"]);
        let resolved = Bindings::default();
        let exact = exact_versions(
            &catalog,
            &metas,
            &state,
            "php",
            &bundled,
            &names(&["swoole"]),
            &names(&["openssl"]),
            &resolved,
        )
        .unwrap();
        assert_eq!(exact.components["swoole"], "6.2.5");
        assert_eq!(exact.deps["openssl"], "3.5.9");
        assert!(!exact.components.contains_key("php"));
        assert!(!exact.deps.contains_key("libxml2"));

        // 真把它算进闭包时才报错，而且不改成 catalog 的当前补丁。
        let err = exact_versions(
            &catalog,
            &metas,
            &state,
            "php",
            &bundled,
            &names(&["swoole"]),
            &names(&["openssl", "libxml2"]),
            &resolved,
        )
        .unwrap_err()
        .to_string();
        assert!(err.contains("libxml2 2.15.0"), "{err}");
    }

    #[test]
    fn dep_specs_accept_shorthand_and_attributes() {
        let specs = parse_dep_specs(&[
            "zlib=provider:zlib-ng-compat,version:2.3;".to_owned()
                + "icu=source:system,variant:static,feature:[-simd]",
            "openssl=3.5".to_owned(),
        ])
        .unwrap();
        assert_eq!(specs.len(), 3);
        assert_eq!(specs[0].name, "zlib");
        assert_eq!(specs[0].provider.as_deref(), Some("zlib-ng-compat"));
        assert_eq!(specs[0].version.as_deref(), Some("2.3"));
        assert_eq!(specs[1].name, "icu");
        assert_eq!(specs[1].source.as_deref(), Some("system"));
        assert_eq!(specs[1].variant.as_deref(), Some("static"));
        assert_eq!(specs[1].features, ["-simd"]);
        assert_eq!(specs[2].name, "openssl");
        assert_eq!(specs[2].version.as_deref(), Some("3.5"));
        assert!(specs[2].provider.is_none());
    }

    #[test]
    fn dep_spec_rejects_bad_source_variant_and_lonely_provider() {
        for (text, want) in [
            ("icu=source:host", "source:host 不合法"),
            ("icu=variant:dynamic", "variant:dynamic 不合法"),
            ("zlib=provider:zlib-ng-compat", "需要和 version: 一起用"),
            ("icu=feature:[-simd,]", "feature 列表里有空项"),
            ("icu=unknown:1", "未知属性"),
            ("openssl", "写法不合法"),
            ("jpeg=feature:[simd,-simd]", "不能同时开关 simd"),
        ] {
            let err = parse_dep_specs(&[text.to_owned()]).unwrap_err().to_string();
            assert!(err.contains(want), "{text}: {err}");
        }
    }

    #[test]
    fn exact_versions_fill_nodes_without_state_record() {
        let catalog = package_catalog();
        let metas = package_metas(&catalog);
        let mut state = state();
        // state 没有 zlib 的版本记录：不能因此整条 pin 都漏掉。
        state.deps.remove("zlib");
        let mut resolved = Bindings::default();
        let artifact = catalog.get("zlib", "1.3").unwrap().clone();
        resolved.lines.insert(
            "zlib".into(),
            crate::bind::BoundLine {
                package: "zlib".into(),
                line: "1.3".into(),
                virtual_line: "1.3".into(),
            },
        );
        resolved.artifacts.insert("zlib".into(), artifact.clone());

        let exact = exact_versions(
            &catalog,
            &metas,
            &state,
            "php",
            &names(&["openssl"]),
            &names(&["swoole"]),
            &names(&["openssl", "zlib"]),
            &resolved,
        )
        .unwrap();
        assert_eq!(exact.deps["zlib"], artifact.version.as_str());
        // bundled 组件本身没有源码版本，同名的依赖库才有。
        assert!(!exact.components.contains_key("php"));
        assert!(!exact.deps.contains_key("swoole"));
    }

    #[test]
    fn cli_value_matches_line_before_patch() {
        let catalog = package_catalog();
        let metas = package_metas(&catalog);
        assert_eq!(
            cli_pin(&catalog, &metas, "openssl", "4.0").unwrap(),
            CliPin {
                choice: SlotChoice::bare("4.0"),
                version: None
            }
        );
        assert_eq!(
            cli_pin(&catalog, &metas, "openssl", "3.5.9").unwrap(),
            CliPin {
                choice: SlotChoice::bare("3.5"),
                version: Some("3.5.9".into())
            }
        );
        let err = cli_pin(&catalog, &metas, "openssl", "3.5.99")
            .unwrap_err()
            .to_string();
        assert!(err.contains("3.5.9"), "{err}");
    }
}
