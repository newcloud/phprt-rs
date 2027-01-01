use std::collections::{BTreeMap, BTreeSet};
use std::path::PathBuf;

use anyhow::{Result, bail};

use crate::bundle::{Bundle, EffectiveBundle};
use crate::catalog::{Artifact, Catalog};
use crate::lock::EffectivePins;
use crate::platform::PlatformContext;
use crate::recipe::{Kind, RecipeMeta};

/// 三层 Bundle 的来源层；优先级永远是 Series > Product > Global。
#[derive(Debug, Clone, Copy, PartialEq, Eq, PartialOrd, Ord)]
pub enum BundleLayer {
    Global,
    Product,
    Series,
}

/// 一条默认依赖 Feature 及其来源；`EffectiveBundle` 不只保留去重后的名字。
#[derive(Debug, Clone)]
pub struct DepFeatureDefault {
    pub feature: String,
    /// `-名字`：在底层默认上减掉这个 feature。
    pub negative: bool,
    #[allow(dead_code)]
    pub source: BundleLayer,
    /// 声明这条默认的 Bundle 文件，用于错误信息指路。
    pub source_file: PathBuf,
    /// 声明这条默认的表名（`dep_options.<槽>."<作用域>"`）。
    pub table: String,
}

impl DepFeatureDefault {
    pub fn source_label(&self) -> String {
        if self.table.is_empty() {
            self.source_file.display().to_string()
        } else {
            format!("{} 的 [{}]", self.source_file.display(), self.table)
        }
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum Source {
    /// CLI 或 state 里显式指定，冲突时必须报错。
    Pinned,
    /// bundle 里的默认线，冲突且只有一个候选时可以自动改。
    Bundle,
    /// 组件只有一条线。
    Single,
    /// 约束求交后自动选出的唯一线。
    Auto,
}

#[derive(Debug, Clone)]
struct Choice {
    choice: SlotChoice,
    source: Source,
}

/// 抽象层的一个选择：依赖槽 -> 具体包 + 包的 catalog 线。
///
/// `package` 为空表示用默认提供者（同名包存在时就是它，否则是唯一候选），
/// 这样 `--dep zlib=1.3` 仍然表示上游 zlib。
#[derive(
    Debug, Clone, Default, PartialEq, Eq, PartialOrd, Ord, serde::Serialize, serde::Deserialize,
)]
pub struct SlotChoice {
    #[serde(default, skip_serializing_if = "String::is_empty")]
    pub package: String,
    pub line: String,
}

impl SlotChoice {
    pub fn bare(line: &str) -> Self {
        Self {
            package: String::new(),
            line: line.to_owned(),
        }
    }

    pub fn named(package: &str, line: &str) -> Self {
        Self {
            package: package.to_owned(),
            line: line.to_owned(),
        }
    }
}

/// 解析后的绑定：依赖槽、具体包、包的线，以及这次实际填的逻辑线。
#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub struct BoundLine {
    pub package: String,
    /// 包在源码段里的线，如 zlib-ng-compat 的 2.3。
    pub line: String,
    /// 依赖槽的逻辑线，如 zlib 的 1.3；非 provider 时等于 `line`。
    pub virtual_line: String,
}

/// 一次求解使用的版本线绑定。
///
/// 组件与依赖槽分开保存，允许同一个逻辑名同时出现在两个 namespace。
/// `lines` / `artifacts` 只放依赖槽；`component_lines` / `component_artifacts`
/// 放外部组件。
#[derive(Debug, Clone, Default)]
pub struct Bindings {
    /// 依赖槽 -> 选中的具体包；槽（逻辑名）仍然是 `needs` / state 的 key。
    pub lines: BTreeMap<String, BoundLine>,
    pub artifacts: BTreeMap<String, Artifact>,
    /// 外部组件逻辑名 -> 选中的版本线。
    pub component_lines: BTreeMap<String, BoundLine>,
    pub component_artifacts: BTreeMap<String, Artifact>,
    pub notes: Vec<String>,
}

impl Bindings {
    pub fn component_bound(&self, name: &str) -> Option<(&BoundLine, &Artifact)> {
        let bound = self.component_lines.get(name)?;
        let artifact = self.component_artifacts.get(name)?;
        Some((bound, artifact))
    }
}

/// 解析后的选择：包的线合法、确实能填这个槽，列出它能填的逻辑线。
#[derive(Debug, Clone)]
pub struct ResolvedChoice {
    pub package: String,
    /// 版本来源段（`CATALOG`），构建和下载都用它。
    pub catalog: String,
    pub line: String,
    pub provides: Vec<String>,
}

/// 一个包读哪个 catalog 段；没有同名 dep recipe 时按名字找段。
pub fn section_of<'a>(metas: &'a [RecipeMeta], package: &'a str) -> &'a str {
    metas
        .iter()
        .find(|meta| meta.kind == Kind::Dep && meta.name == package)
        .map(|meta| meta.catalog.as_str())
        .unwrap_or(package)
}

/// 只有源码段、没有同名包的段名（如 `zlib-ng`）；它本身不是依赖槽。
fn only_source_section(metas: &[RecipeMeta], name: &str) -> bool {
    !metas.iter().any(|meta| meta.name == name)
        && metas
            .iter()
            .any(|meta| meta.kind == Kind::Dep && meta.catalog == name)
}

/// 拆开 `包@线`；没有 `@` 时包为空。
pub fn parse_slot_value(value: &str) -> Result<SlotChoice> {
    match value.split_once('@') {
        Some((package, line)) if !package.is_empty() && !line.is_empty() => {
            Ok(SlotChoice::named(package, line))
        }
        Some(_) => bail!("版本线 {value} 写法不合法，应为 包@线"),
        None if !value.is_empty() => Ok(SlotChoice::bare(value)),
        None => bail!("版本线不能为空"),
    }
}

/// 一个依赖槽的默认提供者：同名包存在就用它，否则要求只有一个候选。
pub fn default_package(catalog: &Catalog, metas: &[RecipeMeta], slot: &str) -> Result<String> {
    if catalog.lines(slot).is_some() {
        return Ok(slot.to_owned());
    }
    let candidates: Vec<&str> = metas
        .iter()
        .filter(|meta| {
            meta.kind == Kind::Dep && meta.provides.values().any(|slots| slots.contains_key(slot))
        })
        .map(|meta| meta.name.as_str())
        .collect();
    match candidates.as_slice() {
        [one] => Ok((*one).to_owned()),
        [] => bail!("「{slot}」没有可用的提供者（catalog 和 PROVIDES 里都没有）"),
        _ => bail!(
            "「{slot}」有多个提供者（{}），请写成 包@线",
            candidates.join(", ")
        ),
    }
}

/// 校验一个槽 + 选择，解析成具体包的身份。
pub fn resolve_choice(
    catalog: &Catalog,
    metas: &[RecipeMeta],
    slot: &str,
    choice: &SlotChoice,
) -> Result<ResolvedChoice> {
    if choice.line.is_empty() {
        bail!("{slot} 的版本线不能为空");
    }
    let package = if choice.package.is_empty() {
        default_package(catalog, metas, slot)?
    } else {
        choice.package.clone()
    };
    let dep_meta = metas
        .iter()
        .find(|meta| meta.kind == Kind::Dep && meta.name == package);
    if dep_meta.is_none() && !metas.iter().any(|meta| meta.name == package) {
        let owners: Vec<&str> = metas
            .iter()
            .filter(|meta| meta.kind == Kind::Dep && meta.catalog == package)
            .map(|meta| meta.name.as_str())
            .collect();
        if !owners.is_empty() {
            bail!(
                "「{package}」是源码段名，不是包；填 {slot} 请用 {}",
                owners.join(" / ")
            );
        }
        bail!("「{package}」不是 recipe，不能填 {slot}");
    }
    // 变体包共用别的段；组件 / 产品没有 `CATALOG`，段名就是自己的名字。
    let section = dep_meta
        .map(|meta| meta.catalog.clone())
        .unwrap_or_else(|| package.clone());
    let Some(lines) = catalog.lines(&section) else {
        bail!("「{package}」的源码段 {section} 不在 catalog 里，不能填 {slot}");
    };
    if !lines.contains_key(&choice.line) {
        bail!(
            "「{package}」没有版本线 {}（可用：{}）",
            choice.line,
            lines.keys().cloned().collect::<Vec<_>>().join(", ")
        );
    }
    let provides = dep_meta
        .and_then(|meta| meta.provides.get(&choice.line))
        .and_then(|slots| slots.get(slot))
        .cloned();
    let provides = match provides {
        Some(lines) if !lines.is_empty() => lines,
        Some(_) => bail!("{package} 的 PROVIDES.{}.{slot} 不能为空", choice.line),
        None if package == slot => vec![choice.line.clone()],
        None => {
            if dep_meta.is_none() {
                bail!("{package} 不是 dep recipe");
            }
            bail!(
                "{package} 的线 {} 没有声明能填 {slot}（PROVIDES）",
                choice.line
            );
        }
    };
    Ok(ResolvedChoice {
        package,
        catalog: section,
        line: choice.line.clone(),
        provides,
    })
}

/// 解析一个外部组件的版本线选择。组件使用自己的源码段，不使用 dep 的
/// `default_package` / `PROVIDES` 语义；组件线与同名依赖槽互不影响。
pub fn resolve_component_line(
    catalog: &Catalog,
    meta: &RecipeMeta,
    line: &str,
) -> Result<ResolvedChoice> {
    if line.is_empty() {
        bail!("component:{} 的版本线不能为空", meta.name);
    }
    let section = if meta.catalog.is_empty() {
        meta.name.as_str()
    } else {
        meta.catalog.as_str()
    };
    let Some(lines) = catalog.lines(section) else {
        bail!("「{}」的源码段 {} 不在 catalog 里", meta.name, section);
    };
    if !lines.contains_key(line) {
        bail!(
            "component:{} 没有版本线 {line}（可用：{}）",
            meta.name,
            lines.keys().cloned().collect::<Vec<_>>().join(", ")
        );
    }
    Ok(ResolvedChoice {
        package: meta.name.clone(),
        catalog: section.to_owned(),
        line: line.to_owned(),
        provides: vec![line.to_owned()],
    })
}

/// 组件显式 pin 是否仍对当前 catalog / 组件元数据可用。
pub fn usable_component_choice(
    catalog: &Catalog,
    metas: &[RecipeMeta],
    product: &str,
    name: &str,
    line: &str,
) -> bool {
    metas
        .iter()
        .find(|meta| {
            meta.kind == Kind::Component
                && meta.product.as_deref() == Some(product)
                && meta.name == name
        })
        .is_some_and(|meta| resolve_component_line(catalog, meta, line).is_ok())
}

/// 判断一个绑定值在 catalog / PROVIDES 声明下是否可用；用于过滤 stale state。
pub fn usable_choice(
    catalog: &Catalog,
    metas: &[RecipeMeta],
    slot: &str,
    choice: &SlotChoice,
) -> bool {
    resolve_choice(catalog, metas, slot, choice).is_ok()
}

/// 一个名字是不是依赖槽：同名 dep，或任意 provider 声明了这个槽。
pub fn slot_exists(metas: &[RecipeMeta], slot: &str) -> bool {
    metas.iter().any(|meta| {
        meta.kind == Kind::Dep
            && (meta.name == slot || meta.provides.values().any(|slots| slots.contains_key(slot)))
    })
}

/// 一个依赖槽可能出现的逻辑线：同名包的 catalog 线，加上所有 provider 声明。
pub(crate) fn slot_lines(catalog: &Catalog, metas: &[RecipeMeta], slot: &str) -> BTreeSet<String> {
    let mut out: BTreeSet<String> = catalog
        .lines(section_of(metas, slot))
        .map(|lines| lines.keys().cloned().collect())
        .unwrap_or_default();
    for meta in metas.iter().filter(|meta| meta.kind == Kind::Dep) {
        for slots in meta.provides.values() {
            if let Some(lines) = slots.get(slot) {
                out.extend(lines.iter().cloned());
            }
        }
    }
    out
}

/// 把最终绑定命中的 `[dep_options]` 映射成「依赖槽 -> Feature -> 来源」。
///
/// 作用域按最终 `(slot, package, package_line)` 精确匹配；未绑定或换了
/// Provider / 包线的块不生效。同一槽在多个层里的块已在 `Bundle::effective`
/// 按层合并，保留每个生效 Feature 的最强来源。
pub fn resolve_dep_feature_defaults(
    bundle: &EffectiveBundle,
    bindings: &Bindings,
) -> BTreeMap<String, BTreeMap<String, DepFeatureDefault>> {
    let mut out: BTreeMap<String, BTreeMap<String, DepFeatureDefault>> = BTreeMap::new();
    for (key, options) in &bundle.dep_options {
        let Some(bound) = bindings.lines.get(&key.slot) else {
            continue;
        };
        if bound.package != key.package || bound.line != key.line {
            continue;
        }
        let entry = out.entry(key.slot.clone()).or_default();
        for (feature, origin) in &options.features {
            entry.insert(
                feature.clone(),
                DepFeatureDefault {
                    feature: feature.clone(),
                    negative: false,
                    source: origin.layer,
                    source_file: origin.source_file.clone(),
                    table: origin.table.clone(),
                },
            );
        }
    }
    out
}

/// 按最终绑定解析命中的依赖默认变体：依赖槽 -> 变体。
pub fn resolve_dep_variants(
    bundle: &EffectiveBundle,
    bindings: &Bindings,
) -> BTreeMap<String, String> {
    let mut out = BTreeMap::new();
    for (key, options) in &bundle.dep_options {
        let Some(bound) = bindings.lines.get(&key.slot) else {
            continue;
        };
        if bound.package != key.package || bound.line != key.line {
            continue;
        }
        if let Some((variant, _)) = &options.variant {
            out.insert(key.slot.clone(), variant.clone());
        }
    }
    out
}

/// Bundle 的 pin 必须属于声明的版本线，并且在 catalog 里真实存在。
fn validate_bundle_pin(
    catalog: &Catalog,
    name: &str,
    pin: &str,
    line: &str,
    section: &str,
) -> Result<()> {
    if !phprt_upstream::belongs_to_line(pin, line) {
        bail!("bundle 里 {name} 的 pin {pin} 不满足版本约束 {line}");
    }
    if catalog.artifact_for(section, line, pin).is_none() {
        let available: Vec<&str> = catalog
            .lines(section)
            .and_then(|lines| lines.get(line))
            .map(|artifacts| {
                artifacts
                    .iter()
                    .map(|artifact| artifact.version.as_str())
                    .collect()
            })
            .unwrap_or_default();
        let list = if available.is_empty() {
            "无".to_owned()
        } else {
            available.join(", ")
        };
        bail!("bundle 里 {name} 的 pin {pin} 不在 catalog（{section} 线 {line} 可用：{list}）");
    }
    Ok(())
}

#[allow(clippy::too_many_arguments)]
pub fn resolve(
    catalog: &Catalog,
    bundle: &Bundle,
    metas: &[RecipeMeta],
    product: &str,
    series: &str,
    selected_components: &[String],
    pins: &EffectivePins,
    platform: &PlatformContext,
    dep_sources: &BTreeMap<String, crate::recipe::DepSource>,
) -> Result<Bindings> {
    resolve_inner(
        catalog,
        bundle,
        metas,
        product,
        series,
        selected_components,
        pins,
        platform,
        dep_sources,
        None,
        None,
        None,
    )
}

/// Package 路径的分阶段解析：指定选中的 Product Package，避免同名产品包
/// 的内置组件元数据互相干扰。
#[allow(clippy::too_many_arguments)]
pub fn resolve_scoped_for_package(
    catalog: &Catalog,
    bundle: &Bundle,
    metas: &[RecipeMeta],
    product: &str,
    series: &str,
    selected_components: &[String],
    pins: &EffectivePins,
    platform: &PlatformContext,
    dep_sources: &BTreeMap<String, crate::recipe::DepSource>,
    active_components: &BTreeSet<String>,
    active_slots: &BTreeSet<String>,
    product_package_id: &str,
) -> Result<Bindings> {
    resolve_inner(
        catalog,
        bundle,
        metas,
        product,
        series,
        selected_components,
        pins,
        platform,
        dep_sources,
        Some(active_components),
        Some(active_slots),
        Some(product_package_id),
    )
}

#[allow(clippy::too_many_arguments)]
fn resolve_inner(
    catalog: &Catalog,
    bundle: &Bundle,
    metas: &[RecipeMeta],
    product: &str,
    series: &str,
    selected_components: &[String],
    pins: &EffectivePins,
    platform: &PlatformContext,
    dep_sources: &BTreeMap<String, crate::recipe::DepSource>,
    active_components: Option<&BTreeSet<String>>,
    active_slots: Option<&BTreeSet<String>>,
    package_id: Option<&str>,
) -> Result<Bindings> {
    let is_active_component = |name: &str| active_components.is_none_or(|set| set.contains(name));
    let is_active_slot = |name: &str| active_slots.is_none_or(|set| set.contains(name));
    // 非 managed 的槽不进入选线：不读 bundle / state / CLI 的线，不产生约束。
    let managed = |slot: &str| {
        dep_sources
            .get(slot)
            .copied()
            .unwrap_or(crate::recipe::DepSource::Managed)
            == crate::recipe::DepSource::Managed
    };

    // 1. 显式指定的线必须存在；provider 包不能直接当依赖槽选择。
    for (name, choice) in &pins.component_lines {
        if !is_active_component(name) {
            continue;
        }
        let Some(meta) = component_meta_of(metas, product, name, series, package_id) else {
            bail!("{name} 的显式版本线不合法：未知组件");
        };
        if meta.lines.is_empty() {
            bail!("component:{name} 是内置组件，没有自己的版本线");
        }
        resolve_component_line(catalog, meta, &choice.line)
            .map_err(|err| anyhow::anyhow!("{name} 的显式版本线不合法：{err}"))?;
    }
    for (name, choice) in &pins.lines {
        if !is_active_slot(name) || !managed(name) {
            continue;
        }
        reject_provider_slot(metas, name)?;
        let resolved = resolve_choice(catalog, metas, name, choice)
            .map_err(|err| anyhow::anyhow!("{name} 的显式版本线不合法：{err}"))?;
        check_line_platform(
            metas,
            product,
            series,
            package_id,
            &resolved.package,
            &resolved.line,
            platform,
        )?;
    }

    for (name, line) in &bundle.component_lines {
        if !is_active_component(name) {
            continue;
        }
        let Some(meta) = component_meta_of(metas, product, name, series, package_id) else {
            bail!("bundle 里的 {name} 不是组件");
        };
        if line.contains('@') {
            bail!("bundle 里的组件 {name} 不能用 provider 线 {line}");
        }
        if meta.lines.is_empty() {
            if metas
                .iter()
                .any(|meta| meta.kind == Kind::Dep && meta.name == *name)
            {
                bail!(
                    "bundle 里的 {name} 是内置组件，没有自己的版本线；\
                     依赖库 {name} 的默认线请写进 [deps]"
                );
            }
            bail!("bundle 里的 {name} 是内置组件，没有自己的版本线");
        }
        let section = component_section(meta);
        let Some(lines) = catalog.lines(section) else {
            bail!("bundle 里的 {name} 不在 catalog 中");
        };
        if !lines.contains_key(line) {
            bail!(
                "bundle 里的 {name} {line} 不在 catalog（可用：{}）",
                lines.keys().cloned().collect::<Vec<_>>().join(", ")
            );
        }
        if let Some(pin) = bundle.component_pins.get(name) {
            validate_bundle_pin(catalog, name, pin, line, section)?;
        }
        if !crate::recipe::line_supported(meta, line, platform)? {
            return Err(crate::recipe::line_unsupported(meta, line, platform));
        }
    }
    for (name, value) in &bundle.dep_lines {
        if !is_active_slot(name) || !managed(name) {
            continue;
        }
        reject_provider_slot(metas, name)?;
        if !slot_exists(metas, name) {
            if component_meta_of(metas, product, name, series, package_id).is_some() {
                bail!("bundle [deps] 里的 {name} 是组件，默认线请写在顶层");
            }
            bail!("bundle [deps] 里的 {name} 不是依赖槽");
        }
        let choice = parse_slot_value(value)
            .map_err(|err| anyhow::anyhow!("bundle [deps] 里的 {name} 不合法：{err}"))?;
        let resolved = resolve_choice(catalog, metas, name, &choice)
            .map_err(|err| anyhow::anyhow!("bundle [deps] 里的 {name} 不合法：{err}"))?;
        check_line_platform(
            metas,
            product,
            series,
            package_id,
            &resolved.package,
            &resolved.line,
            platform,
        )?;
        if let Some(pin) = bundle.dep_pins.get(name) {
            validate_bundle_pin(catalog, name, pin, &resolved.line, &resolved.catalog)?;
        }
    }

    // 组件默认线和依赖默认线分开，允许同一个名字同时出现在两张表。
    let component_defaults: BTreeMap<String, SlotChoice> = bundle
        .component_lines
        .iter()
        .map(|(name, line)| (name.clone(), SlotChoice::bare(line)))
        .collect();
    let dep_defaults: BTreeMap<String, SlotChoice> = bundle
        .dep_lines
        .iter()
        .map(|(name, value)| {
            parse_slot_value(value)
                .map(|choice| (name.clone(), choice))
                .map_err(|err| anyhow::anyhow!("bundle [deps] 里的 {name} 不合法：{err}"))
        })
        .collect::<Result<_>>()?;

    let product_names: BTreeSet<&str> = metas
        .iter()
        .filter(|meta| meta.kind == Kind::Product)
        .map(|meta| meta.name.as_str())
        .collect();

    let component_names: BTreeSet<String> = match active_components {
        Some(active) => active.iter().cloned().collect(),
        None => metas
            .iter()
            .filter(|meta| {
                meta.kind == Kind::Component
                    && meta.product.as_deref() == Some(product)
                    && !meta.builtin
                    && !meta.lines.is_empty()
            })
            .map(|meta| meta.name.clone())
            .collect(),
    };
    let dep_slot_names: BTreeSet<String> = match active_slots {
        Some(active) => active
            .iter()
            .filter(|name| !product_names.contains(name.as_str()))
            .cloned()
            .collect(),
        None => {
            let component_sections: BTreeSet<&str> = metas
                .iter()
                .filter(|meta| meta.kind == Kind::Component)
                .map(component_section)
                .collect();
            let mut names: BTreeSet<String> = catalog
                .components
                .keys()
                .filter(|name| !product_names.contains(name.as_str()))
                .filter(|name| !component_sections.contains(name.as_str()))
                .filter(|name| !only_source_section(metas, name))
                .cloned()
                .collect();
            for meta in metas.iter().filter(|meta| meta.kind == Kind::Dep) {
                names.insert(meta.name.clone());
                for slots in meta.provides.values() {
                    names.extend(
                        slots
                            .keys()
                            .filter(|slot| !product_names.contains(slot.as_str()))
                            .cloned(),
                    );
                }
            }
            names
        }
    };
    let mut component_choices: BTreeMap<String, Choice> = BTreeMap::new();
    let mut dep_choices: BTreeMap<String, Choice> = BTreeMap::new();
    // 只有一条线但平台不支持：留到第 4 步给准确的平台错误。
    let mut platform_skipped: BTreeMap<String, String> = BTreeMap::new();
    for name in &component_names {
        if !is_active_component(name) {
            continue;
        }
        let Some(meta) = component_meta_of(metas, product, name, series, package_id) else {
            continue;
        };
        if meta.lines.is_empty() {
            continue;
        }
        let choice = if let Some(choice) = pins.component_lines.get(name) {
            Some(Choice {
                choice: choice.clone(),
                source: Source::Pinned,
            })
        } else if let Some(choice) = component_defaults.get(name) {
            Some(Choice {
                choice: choice.clone(),
                source: Source::Bundle,
            })
        } else if meta.lines.len() == 1 {
            Some(Choice {
                choice: SlotChoice::bare(meta.lines.keys().next().expect("刚刚判断只有一条")),
                source: Source::Single,
            })
        } else {
            None
        };
        if let Some(choice) = choice {
            let resolved = resolve_component_line(catalog, meta, &choice.choice.line)
                .map_err(|err| anyhow::anyhow!("{name} 的版本线不合法：{err}"))?;
            if !crate::recipe::line_supported(meta, &resolved.line, platform)? {
                if matches!(choice.source, Source::Pinned | Source::Bundle) {
                    return Err(crate::recipe::line_unsupported(
                        meta,
                        &resolved.line,
                        platform,
                    ));
                }
                if choice.source == Source::Single {
                    platform_skipped.insert(name.clone(), resolved.line.clone());
                }
                continue;
            }
            component_choices.insert(name.clone(), choice);
        }
    }
    for name in &dep_slot_names {
        if !managed(name) {
            continue;
        }
        // provider 包只通过依赖槽进入方案，不自动绑定成自己的槽。
        if metas
            .iter()
            .any(|meta| meta.kind == Kind::Dep && meta.name == *name && meta.is_provider())
            && !pins.lines.contains_key(name)
            && !dep_defaults.contains_key(name)
        {
            continue;
        }
        let choice = if let Some(choice) = pins.lines.get(name) {
            Some(Choice {
                choice: choice.clone(),
                source: Source::Pinned,
            })
        } else if let Some(choice) = dep_defaults.get(name) {
            Some(Choice {
                choice: choice.clone(),
                source: Source::Bundle,
            })
        } else {
            let package = default_package(catalog, metas, name)?;
            let lines = catalog
                .lines(section_of(metas, &package))
                .expect("默认包一定有 catalog 线");
            if lines.len() == 1 {
                Some(Choice {
                    choice: SlotChoice::named(
                        &package,
                        lines.keys().next().expect("刚刚判断只有一条"),
                    ),
                    source: Source::Single,
                })
            } else {
                None
            }
        };
        if let Some(choice) = choice {
            let resolved = resolve_choice(catalog, metas, name, &choice.choice).map_err(|err| {
                let source = if choice.source == Source::Pinned {
                    "显式指定"
                } else {
                    "bundle 默认"
                };
                anyhow::anyhow!("{name} 的{source}线不合法：{err}")
            })?;
            if let Some(meta) =
                slot_meta(metas, product, series, package_id, name, &resolved.package)
                && !meta.lines.is_empty()
                && !crate::recipe::line_supported(meta, &resolved.line, platform)?
            {
                // 显式选择（CLI / state / bundle）不支持就直接报错；自动选线
                // 先排除不支持的线，不静默换线。
                if matches!(choice.source, Source::Pinned | Source::Bundle) {
                    return Err(crate::recipe::line_unsupported(
                        meta,
                        &resolved.line,
                        platform,
                    ));
                }
                if choice.source == Source::Single {
                    platform_skipped.insert(name.clone(), resolved.line.clone());
                }
                continue;
            }
            dep_choices.insert(name.clone(), choice);
        }
    }

    // 3. 每一条已绑定的组件线都要满足它自己的产品兼容表。
    // skipped 记录「只有一条线但不支持当前系列」的组件，供第 4 步给出准确报错。
    let mut skipped: BTreeMap<String, String> = BTreeMap::new();
    let mut notes = Vec::new();
    {
        for (name, choice) in component_choices.clone() {
            let Some(meta) = component_meta_of(metas, product, &name, series, package_id) else {
                continue;
            };
            if meta.lines.is_empty() {
                continue;
            }
            let allowed = allowed_lines(catalog, meta, series, platform)?;
            if allowed.contains(&choice.choice.line) {
                continue;
            }
            if choice.source == Source::Pinned {
                bail!(
                    "{name} {} 不支持产品 {series}（可用：{}）",
                    choice.choice.line,
                    list(&allowed)
                );
            }
            if choice.source == Source::Single {
                // catalog 里只有一条线的组件会被自动绑定；如果这条线不支持当前
                // 系列，就当作该系列没有这个组件，不加载它的 recipe。
                skipped.insert(name.clone(), choice.choice.line.clone());
                component_choices.remove(&name);
                continue;
            }
            if choice.source == Source::Bundle {
                bail!(
                    "bundle 里 {name} = {} 不支持产品 {series}（可用：{}）；\
                     改正 bundles/{product}/{series}.toml",
                    choice.choice.line,
                    list(&allowed)
                );
            }
            bail!(
                "{name} {} 不支持产品 {series}（可用：{}）",
                choice.choice.line,
                list(&allowed)
            );
        }
    }

    // 4. 收集被选组件和产品本身对依赖线的约束。未选中的内置组件不参与：
    //    它对应的扩展会被 bundled_disable 关掉，PRODUCT_LINES / PRODUCT_DEP_LINES
    //    描述的是「该扩展被编译时允许哪些线」。
    let product_meta = metas
        .iter()
        .find(|meta| {
            meta.kind == Kind::Product
                && meta.name == product
                && meta.series.as_deref() == Some(series)
                && package_id.is_none_or(|id| meta.package_id == id)
        })
        .ok_or_else(|| anyhow::anyhow!("没有找到产品 {product}@{series} 的 recipe 元数据"))?;
    let bundled = product_meta.bundled.clone();
    let considered: Vec<String> = selected_components.to_vec();
    let mut constraints: BTreeMap<String, Vec<Vec<String>>> = BTreeMap::new();

    // 产品自己的版本线可以约束依赖（如 nginx 1.29 允许哪些 OpenSSL / PCRE2）。
    if let Some(line_meta) = product_meta.lines.get(series) {
        if !crate::recipe::line_supported(product_meta, series, platform)? {
            return Err(crate::recipe::line_unsupported(
                product_meta,
                series,
                platform,
            ));
        }
        for (dep, allowed) in &line_meta.deps {
            if !is_active_slot(dep) || !managed(dep) {
                continue;
            }
            if !slot_exists(metas, dep) {
                bail!("产品 {product}@{series} 依赖 {dep}，但没有能填这个槽的 recipe");
            }
            constraints
                .entry(dep.clone())
                .or_default()
                .push(allowed.clone());
        }
    }

    for component_name in &considered {
        let Some(meta) = component_meta_of(metas, product, component_name, series, package_id)
        else {
            bail!("未知组件 component:{component_name}");
        };
        // 内置组件（如 component:openssl）没有自己的版本线，
        // 用 PRODUCT_LINES 约束同名的依赖库。
        if !meta.product_lines.is_empty() && is_active_component(&meta.name) {
            let Some(allowed) = meta.product_lines.get(series) else {
                bail!("component:{component_name} 没有声明产品 {series} 的兼容线");
            };
            if !catalog.components.contains_key(&meta.name)
                && !catalog.components.contains_key(component_section(meta))
            {
                bail!(
                    "component:{component_name} 声明了 PRODUCT_LINES，但 catalog 没有同名组件 {}",
                    meta.name
                );
            }
            constraints
                .entry(meta.name.clone())
                .or_default()
                .push(allowed.clone());
        }
        if !meta.product_dep_lines.is_empty() {
            let deps = if meta.builtin {
                // Package 内置组件的 deps 按产品系列声明；某系列未写表示无额外约束。
                meta.product_dep_lines.get(series)
            } else {
                Some(meta.product_dep_lines.get(series).ok_or_else(|| {
                    anyhow::anyhow!("component:{component_name} 没有声明产品 {series} 的依赖兼容线")
                })?)
            };
            if let Some(deps) = deps {
                for (dep, allowed) in deps {
                    if !is_active_slot(dep) || !managed(dep) {
                        continue;
                    }
                    if !slot_exists(metas, dep) {
                        bail!(
                            "component:{component_name} 的依赖线约束引用了没有 recipe 的依赖槽 {dep}"
                        );
                    }
                    constraints
                        .entry(dep.clone())
                        .or_default()
                        .push(allowed.clone());
                }
            }
        }
        if meta.lines.is_empty() {
            continue;
        }
        // 内置组件跟随产品补丁，不需要版本线；即使它的 recipe 为外部系列声明了
        // LINES，这条系列上也不参与选线和产品范围校验。
        if bundled.contains(component_name) {
            continue;
        }
        if let Some(line) = skipped.get(component_name) {
            bail!("component:{component_name} {line} 不支持产品 {series}，该系列不加载这个组件");
        }
        if let Some(line) = platform_skipped.get(component_name) {
            return Err(crate::recipe::line_unsupported(meta, line, platform));
        }
        let Some(choice) = component_choices.get(component_name) else {
            bail!(
                "请为组件 {component_name} 指定版本线，例如 --component {component_name}=version:{}",
                meta.lines.keys().next().cloned().unwrap_or_default()
            );
        };
        let Some(line_meta) = meta.lines.get(&choice.choice.line) else {
            bail!(
                "component:{component_name} 的 recipe 没有声明版本线 {}",
                choice.choice.line
            );
        };
        for (dep, allowed) in &line_meta.deps {
            if !is_active_slot(dep) || !managed(dep) {
                continue;
            }
            if !slot_exists(metas, dep) {
                bail!(
                    "component:{component_name} 的版本线 {} 依赖 {dep}，但没有能填这个槽的 recipe",
                    choice.choice.line
                );
            }
            constraints
                .entry(dep.clone())
                .or_default()
                .push(allowed.clone());
        }
    }

    // 5. 对每个被约束的依赖求交集，按硬 pin / 软默认 / 唯一候选处理。
    let mut allowed_by_slot: BTreeMap<String, BTreeSet<String>> = BTreeMap::new();
    for (dep, consumer_sets) in constraints {
        let mut allowed: BTreeSet<String> = slot_lines(catalog, metas, &dep);
        for set in consumer_sets {
            allowed.retain(|line| set.iter().any(|s| s == line));
        }
        allowed_by_slot.insert(dep.clone(), allowed.clone());

        let current = dep_choices.get(&dep).cloned();
        let compatible = match current.as_ref() {
            Some(choice) => {
                let resolved = resolve_choice(catalog, metas, &dep, &choice.choice)?;
                resolved.provides.iter().any(|line| allowed.contains(line))
            }
            None => false,
        };
        match current {
            Some(_choice) if compatible => {}
            Some(choice) if choice.source == Source::Pinned => {
                bail!(
                    "{dep} {} 与当前产品/组件选择冲突（可用：{}）",
                    choice.choice.line,
                    list(&allowed)
                );
            }
            Some(choice) => {
                if choice.source == Source::Bundle {
                    bail!(
                        "bundle 里 {dep} = {} 与当前产品/组件选择冲突（可用：{}）；\
                         改正 bundles/{product}/{series}.toml，或用 --dep {dep}=<线> 显式指定",
                        choice.choice.line,
                        list(&allowed)
                    );
                }
                bail!(
                    "{dep} {} 与当前产品/组件选择冲突（可用：{}）",
                    choice.choice.line,
                    list(&allowed)
                );
            }
            None => {
                if allowed.len() == 1 {
                    let line = allowed.iter().next().expect("刚刚判断只有一个").clone();
                    let package = default_package(catalog, metas, &dep)?;
                    let Some(choice) = package_line_for(catalog, metas, &dep, &package, &line)?
                    else {
                        bail!(
                            "没有能填 {dep} {line} 的 {package} 版本线；\
                             检查 PROVIDES 或 --dep {dep}=<包@线>"
                        );
                    };
                    notes.push(format!("{dep} 自动使用唯一可用线 {line}"));
                    dep_choices.insert(
                        dep.clone(),
                        Choice {
                            choice,
                            source: Source::Auto,
                        },
                    );
                } else if allowed.is_empty() {
                    bail!("没有 {dep} 版本线同时满足产品 {series} 和已选组件");
                } else {
                    bail!("请用 --dep {dep}=<线> 指定版本（可用：{}）", list(&allowed));
                }
            }
        }
    }

    // 分阶段模式下，所有有需求的 managed 槽都必须已经有明确绑定；没有
    // bundle / pin 默认值且有多条候选线时在这里要求显式指定。
    if let Some(active) = active_slots {
        for name in active {
            if !managed(name) || dep_choices.contains_key(name) {
                continue;
            }
            let allowed = slot_lines(catalog, metas, name);
            if allowed.is_empty() {
                bail!("「{name}」没有可用的版本线（catalog 和 PROVIDES 里都没有）");
            }
            bail!(
                "请用 --dep {name}=<线> 指定版本（可用：{}）",
                list(&allowed)
            );
        }
    }

    // 6. 生成最终绑定：组件与依赖槽分开保存。
    let mut bindings = Bindings {
        notes,
        ..Bindings::default()
    };
    for (name, choice) in component_choices {
        let Some(meta) = component_meta_of(metas, product, &name, series, package_id) else {
            bail!("未知组件 component:{name}");
        };
        let resolved = resolve_component_line(catalog, meta, &choice.choice.line)?;
        let artifact = match pins.component_versions.get(&name) {
            Some(version) => catalog
                .artifact_for(&resolved.catalog, &resolved.line, version)
                .ok_or_else(|| {
                    locked_patch_missing(
                        &name,
                        &resolved.catalog,
                        &resolved.line,
                        version,
                        catalog,
                        product,
                        series,
                    )
                })?,
            None => match bundle.component_pinned_version(&name, &resolved.line) {
                Some(pin) => catalog
                    .artifact_for(&resolved.catalog, &resolved.line, pin)
                    .ok_or_else(|| {
                        anyhow::anyhow!(
                            "bundle 里 {name} 的 pin {pin} 不在 catalog（{} 线 {}）",
                            resolved.catalog,
                            resolved.line
                        )
                    })?,
                None => catalog
                    .get(&resolved.catalog, &resolved.line)
                    .expect("组件版本线刚刚校验过")
                    .clone(),
            },
        };
        bindings.component_lines.insert(
            name.clone(),
            BoundLine {
                package: resolved.package,
                line: resolved.line.clone(),
                virtual_line: resolved.line,
            },
        );
        bindings.component_artifacts.insert(name, artifact);
    }
    for (name, choice) in dep_choices {
        let resolved = resolve_choice(catalog, metas, &name, &choice.choice)?;
        let virtual_line = resolved
            .provides
            .iter()
            .filter(|line| {
                allowed_by_slot
                    .get(&name)
                    .is_none_or(|allowed| allowed.contains(*line))
            })
            .max()
            .cloned()
            .or_else(|| resolved.provides.iter().max().cloned())
            .unwrap_or_else(|| resolved.line.clone());
        // 显式补丁（CLI / `--lock`）优先；其次 Bundle pin；都没有才取线内最新补丁。
        let artifact = match pins.versions.get(&name) {
            Some(version) => catalog
                .artifact_for(&resolved.catalog, &resolved.line, version)
                .ok_or_else(|| {
                    locked_patch_missing(
                        &name,
                        &resolved.catalog,
                        &resolved.line,
                        version,
                        catalog,
                        product,
                        series,
                    )
                })?,
            None => match bundle.dep_pinned_version(&name, &resolved.line) {
                Some(pin) => catalog
                    .artifact_for(&resolved.catalog, &resolved.line, pin)
                    .ok_or_else(|| {
                        let available: Vec<&str> = catalog
                            .lines(&resolved.catalog)
                            .and_then(|lines| lines.get(&resolved.line))
                            .map(|artifacts| {
                                artifacts
                                    .iter()
                                    .map(|artifact| artifact.version.as_str())
                                    .collect()
                            })
                            .unwrap_or_default();
                        let list = if available.is_empty() {
                            "无".to_owned()
                        } else {
                            available.join(", ")
                        };
                        anyhow::anyhow!(
                            "bundle 里 {name} 的 pin {pin} 不在 catalog（{} 线 {} 可用：{list}）",
                            resolved.catalog,
                            resolved.line
                        )
                    })?,
                None => catalog
                    .get(&resolved.catalog, &resolved.line)
                    .expect("第 2 步刚刚校验过")
                    .clone(),
            },
        };
        bindings.lines.insert(
            name.clone(),
            BoundLine {
                package: resolved.package,
                line: resolved.line,
                virtual_line,
            },
        );
        bindings.artifacts.insert(name, artifact);
    }
    Ok(bindings)
}

fn component_section(meta: &RecipeMeta) -> &str {
    if meta.catalog.is_empty() {
        &meta.name
    } else {
        &meta.catalog
    }
}

/// 给定唯一的逻辑线，找默认包里能填它的包线。
fn package_line_for(
    catalog: &Catalog,
    metas: &[RecipeMeta],
    slot: &str,
    package: &str,
    virtual_line: &str,
) -> Result<Option<SlotChoice>> {
    let Some(lines) = catalog.lines(section_of(metas, package)) else {
        return Ok(None);
    };
    for line in lines.keys() {
        let choice = SlotChoice::named(package, line);
        if let Ok(resolved) = resolve_choice(catalog, metas, slot, &choice)
            && resolved.provides.iter().any(|item| item == virtual_line)
        {
            return Ok(Some(choice));
        }
    }
    Ok(None)
}

fn reject_provider_slot(metas: &[RecipeMeta], name: &str) -> Result<()> {
    // 同名包仍然可以当依赖槽；只有“填别的槽”的 provider 包不能直接写。
    if let Some(meta) = metas
        .iter()
        .find(|meta| meta.kind == Kind::Dep && meta.name == name && meta.is_provider())
        && meta.provider_slot() != Some(name)
    {
        let slot = meta.provider_slot().unwrap_or("依赖名");
        bail!(
            "「{name}」是 provider 包，不能直接选择；\
             请用 --dep {slot}={name}@<线> 通过依赖槽选择"
        );
    }
    Ok(())
}

fn locked_patch_missing(
    name: &str,
    section: &str,
    line: &str,
    version: &str,
    catalog: &Catalog,
    product: &str,
    series: &str,
) -> anyhow::Error {
    let available: Vec<String> = catalog
        .lines(section)
        .and_then(|lines| lines.get(line))
        .map(|artifacts| {
            artifacts
                .iter()
                .map(|artifact| artifact.version.clone())
                .collect()
        })
        .unwrap_or_default();
    anyhow::anyhow!(
        "lock 里的 {name} {version} 不在 catalog（{section} 线 {line} 可用：{}）；\
         用 phprt update {product}@{series} 升级，或在 catalog 里保留旧补丁",
        available.join(", ")
    )
}

/// 生成注入给 recipe 的公共 ctx；每个 recipe 还会再补一个 self。
pub fn context(
    product: &str,
    product_series: &str,
    product_version: &str,
    bindings: &Bindings,
) -> serde_json::Value {
    let mut deps = serde_json::Map::new();
    for (name, artifact) in &bindings.artifacts {
        let bound = bindings.lines.get(name).expect("artifact 一定带着绑定");
        deps.insert(name.clone(), artifact_json(&bound.line, artifact));
    }
    let lines: BTreeMap<&str, &str> = bindings
        .lines
        .iter()
        .map(|(name, bound)| (name.as_str(), bound.line.as_str()))
        .collect();
    serde_json::json!({
        "product": product,
        "product_series": product_series,
        "product_version": product_version,
        "bindings": lines,
        "deps": deps,
    })
}

pub fn artifact_json(line: &str, artifact: &Artifact) -> serde_json::Value {
    serde_json::json!({
        "line": line,
        "version": artifact.version,
        "url": artifact.url,
        "sha256": artifact.sha256,
    })
}

/// 某产品下的组件元数据；同名依赖库不参与匹配。
///
/// Package 路径按选中的 Product Package 优先取内置组件，再取外部组件；
/// 这样多个同名产品包登记同一逻辑组件时不会互相干扰。
fn component_meta_of<'a>(
    metas: &'a [RecipeMeta],
    product: &str,
    name: &str,
    series: &str,
    package_id: Option<&str>,
) -> Option<&'a RecipeMeta> {
    let matches = |meta: &RecipeMeta| {
        meta.kind == Kind::Component
            && meta.name == name
            && meta.product.as_deref() == Some(product)
    };
    if let Some(id) = package_id
        && let Some(meta) = metas
            .iter()
            .find(|meta| matches(meta) && meta.builtin && meta.package_id == id)
    {
        return Some(meta);
    }
    metas
        .iter()
        .find(|meta| {
            matches(meta)
                && !meta.builtin
                && (meta.lines.is_empty()
                    || meta
                        .lines
                        .values()
                        .any(|line| line.product.iter().any(|item| item == series)))
        })
        .or_else(|| {
            if package_id.is_none() {
                metas.iter().find(|meta| matches(meta))
            } else {
                None
            }
        })
}

/// 一个槽（组件或依赖）对应的 recipe 元数据；用于平台线检查。
fn slot_meta<'a>(
    metas: &'a [RecipeMeta],
    product: &str,
    series: &str,
    package_id: Option<&str>,
    slot: &str,
    package: &str,
) -> Option<&'a RecipeMeta> {
    metas
        .iter()
        .find(|meta| meta.kind == Kind::Dep && meta.name == package)
        .or_else(|| component_meta_of(metas, product, slot, series, package_id))
        .or_else(|| component_meta_of(metas, product, package, series, package_id))
}

/// 显式选择的版本线必须支持当前平台。
fn check_line_platform(
    metas: &[RecipeMeta],
    product: &str,
    series: &str,
    package_id: Option<&str>,
    package: &str,
    line: &str,
    platform: &PlatformContext,
) -> Result<()> {
    let Some(meta) = metas
        .iter()
        .find(|meta| meta.kind == Kind::Dep && meta.name == package)
        .or_else(|| component_meta_of(metas, product, package, series, package_id))
    else {
        return Ok(());
    };
    if !crate::recipe::line_supported(meta, line, platform)? {
        return Err(crate::recipe::line_unsupported(meta, line, platform));
    }
    Ok(())
}

fn product_in(line: &crate::recipe::LineMeta, series: &str) -> bool {
    line.product.iter().any(|p| p == series)
}

fn allowed_lines(
    catalog: &Catalog,
    meta: &RecipeMeta,
    series: &str,
    platform: &PlatformContext,
) -> Result<BTreeSet<String>> {
    let lines = catalog
        .lines(component_section(meta))
        .cloned()
        .unwrap_or_default();
    let mut out = BTreeSet::new();
    for (line, lm) in &meta.lines {
        if lines.contains_key(line)
            && product_in(lm, series)
            && crate::recipe::line_supported(meta, line, platform)?
        {
            out.insert(line.clone());
        }
    }
    Ok(out)
}

fn list(lines: &BTreeSet<String>) -> String {
    if lines.is_empty() {
        "无".to_owned()
    } else {
        lines.iter().cloned().collect::<Vec<_>>().join(", ")
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::path::PathBuf;

    fn package_setup(product: &str, series: &str) -> (Catalog, Bundle, Vec<RecipeMeta>) {
        let root = PathBuf::from(env!("CARGO_MANIFEST_DIR"));
        let resources = crate::package::Resources::discover(&root).unwrap();
        let (packages, sources) = resources.load().unwrap();
        let catalog = sources.to_catalog();
        let platform = PlatformContext::default();
        let mut metas = crate::recipe::load_package_metas(
            &resources.packages_root,
            &packages,
            &catalog,
            &crate::recipe::DeclarationCache::default(),
            &platform,
        )
        .unwrap();
        let selected_id = packages
            .packages
            .iter()
            .find(|package| {
                package.kind == Kind::Product
                    && package.name == product
                    && package.series.iter().any(|item| item == series)
            })
            .map(|package| package.id.as_str());
        metas.retain(|meta| {
            !(meta.kind == Kind::Component && meta.builtin)
                || selected_id == Some(meta.package_id.as_str())
        });
        let index = crate::bundle::ProductBundleIndex::load(&resources.root, &packages).unwrap();
        let entry = index.resolve(product, series).unwrap();
        let bundle = crate::bundle::BundleLayers::load_package(
            &resources.root,
            entry,
            &packages,
            &metas,
            &platform,
        )
        .unwrap()
        .effective(&platform)
        .unwrap();
        (catalog, bundle, metas)
    }

    fn setup() -> (Catalog, Bundle, Vec<RecipeMeta>) {
        package_setup("php", "8.5")
    }

    #[test]
    fn component_name_may_match_another_product_name() {
        let (catalog, bundle, metas) = setup();
        let package_id = metas
            .iter()
            .find(|meta| {
                meta.kind == Kind::Product
                    && meta.name == "php"
                    && meta.series.as_deref() == Some("8.5")
            })
            .unwrap()
            .package_id
            .clone();
        let pins = EffectivePins {
            component_lines: BTreeMap::from([("redis".to_owned(), SlotChoice::bare("6.4"))]),
            component_versions: BTreeMap::new(),
            lines: BTreeMap::new(),
            versions: BTreeMap::new(),
        };
        let bindings = resolve_scoped_for_package(
            &catalog,
            &bundle,
            &metas,
            "php",
            "8.5",
            &["redis".to_owned()],
            &pins,
            &PlatformContext::default(),
            &BTreeMap::new(),
            &BTreeSet::from(["redis".to_owned()]),
            &BTreeSet::new(),
            &package_id,
        )
        .unwrap();
        assert!(bindings.component_lines.contains_key("redis"));
    }

    #[test]
    fn bundled_component_line_belongs_in_deps_table() {
        let (catalog, mut bundle, metas) = setup();
        bundle
            .component_lines
            .insert("openssl".to_owned(), "3.5".to_owned());
        let err = resolve(
            &catalog,
            &bundle,
            &metas,
            "php",
            "8.5",
            &[],
            &EffectivePins::default(),
            &PlatformContext::default(),
            &BTreeMap::new(),
        )
        .unwrap_err()
        .to_string();
        assert!(err.contains("[deps]"), "{err}");
    }

    #[test]
    fn bundled_component_does_not_need_a_version_line() {
        let (catalog, bundle, mut metas) = package_setup("php", "7.4");
        // ssh2 的 LINES 只覆盖 8.0+；把它当成 7.4 的内置扩展时，
        // 不应再要求版本线，也不该拿 LINES 的产品范围去校验。
        metas
            .iter_mut()
            .find(|meta| meta.kind == Kind::Product && meta.series.as_deref() == Some("7.4"))
            .unwrap()
            .bundled
            .push("ssh2".to_owned());
        let bindings = resolve(
            &catalog,
            &bundle,
            &metas,
            "php",
            "7.4",
            &["ssh2".to_owned()],
            &EffectivePins::default(),
            &PlatformContext::default(),
            &BTreeMap::new(),
        )
        .unwrap();
        assert!(!bindings.lines.contains_key("ssh2"));
    }

    #[test]
    fn provider_package_fills_the_slot() {
        let (catalog, bundle, metas) = setup();
        let pins = EffectivePins {
            component_lines: BTreeMap::new(),
            component_versions: BTreeMap::new(),
            lines: BTreeMap::from([(
                "zlib".to_owned(),
                SlotChoice::named("zlib-ng-compat", "2.3"),
            )]),
            versions: BTreeMap::new(),
        };
        let bindings = resolve(
            &catalog,
            &bundle,
            &metas,
            "php",
            "8.5",
            &[],
            &pins,
            &PlatformContext::default(),
            &BTreeMap::new(),
        )
        .unwrap();
        let bound = &bindings.lines["zlib"];
        assert_eq!(bound.package, "zlib-ng-compat");
        assert_eq!(bound.line, "2.3");
        assert_eq!(bound.virtual_line, "1.3");
        assert_eq!(bindings.artifacts["zlib"].version, "2.3.3");
    }

    #[test]
    fn bundle_pin_uses_exact_patch_and_skips_latest() {
        let (catalog, mut bundle, metas) = setup();
        assert_eq!(catalog.get("openssl", "3.5").unwrap().version, "3.5.10");
        let unpinned = resolve(
            &catalog,
            &bundle,
            &metas,
            "php",
            "8.5",
            &[],
            &EffectivePins::default(),
            &PlatformContext::default(),
            &BTreeMap::new(),
        )
        .unwrap();
        assert_eq!(unpinned.artifacts["openssl"].version, "3.5.10");

        bundle.dep_pins.insert("openssl".into(), "3.5.9".into());
        let pinned = resolve(
            &catalog,
            &bundle,
            &metas,
            "php",
            "8.5",
            &[],
            &EffectivePins::default(),
            &PlatformContext::default(),
            &BTreeMap::new(),
        )
        .unwrap();
        assert_eq!(pinned.artifacts["openssl"].version, "3.5.9");
        assert_eq!(pinned.lines["openssl"].line, "3.5");

        // 显式补丁（CLI / --lock）优先于 Bundle pin。
        let explicit = EffectivePins {
            component_lines: BTreeMap::new(),
            component_versions: BTreeMap::new(),
            lines: BTreeMap::new(),
            versions: BTreeMap::from([("openssl".to_owned(), "3.5.8".to_owned())]),
        };
        let overridden = resolve(
            &catalog,
            &bundle,
            &metas,
            "php",
            "8.5",
            &[],
            &explicit,
            &PlatformContext::default(),
            &BTreeMap::new(),
        )
        .unwrap();
        assert_eq!(overridden.artifacts["openssl"].version, "3.5.8");
    }

    #[test]
    fn bundle_pin_must_match_constraint_and_exist() {
        let (catalog, mut bundle, metas) = setup();
        bundle.dep_pins.insert("openssl".into(), "4.0.0".into());
        let err = resolve(
            &catalog,
            &bundle,
            &metas,
            "php",
            "8.5",
            &[],
            &EffectivePins::default(),
            &PlatformContext::default(),
            &BTreeMap::new(),
        )
        .unwrap_err()
        .to_string();
        assert!(err.contains("pin 4.0.0"), "{err}");
        assert!(err.contains("不满足版本约束 3.5"), "{err}");

        bundle.dep_pins.insert("openssl".into(), "3.5.99".into());
        let err = resolve(
            &catalog,
            &bundle,
            &metas,
            "php",
            "8.5",
            &[],
            &EffectivePins::default(),
            &PlatformContext::default(),
            &BTreeMap::new(),
        )
        .unwrap_err()
        .to_string();
        assert!(err.contains("pin 3.5.99"), "{err}");
        assert!(err.contains("不在 catalog"), "{err}");
    }

    #[test]
    fn different_bundles_can_pin_different_patches_and_components() {
        let (catalog, mut a, metas) = setup();
        a.dep_pins.insert("openssl".into(), "3.5.9".into());
        let mut b = a.clone();
        b.dep_pins.insert("openssl".into(), "3.5.8".into());
        assert_eq!(
            resolve(
                &catalog,
                &a,
                &metas,
                "php",
                "8.5",
                &[],
                &EffectivePins::default(),
                &PlatformContext::default(),
                &BTreeMap::new(),
            )
            .unwrap()
            .artifacts["openssl"]
                .version,
            "3.5.9"
        );
        assert_eq!(
            resolve(
                &catalog,
                &b,
                &metas,
                "php",
                "8.5",
                &[],
                &EffectivePins::default(),
                &PlatformContext::default(),
                &BTreeMap::new(),
            )
            .unwrap()
            .artifacts["openssl"]
                .version,
            "3.5.8"
        );

        // 顶层有独立版本线的组件同样支持 pin。
        a.component_lines.insert("swoole".into(), "6.2".into());
        a.component_pins.insert("swoole".into(), "6.2.5".into());
        let bindings = resolve(
            &catalog,
            &a,
            &metas,
            "php",
            "8.5",
            &["swoole".to_owned()],
            &EffectivePins::default(),
            &PlatformContext::default(),
            &BTreeMap::new(),
        )
        .unwrap();
        assert_eq!(bindings.component_artifacts["swoole"].version, "6.2.5");
    }

    #[test]
    fn source_section_name_is_not_a_package() {
        let (catalog, bundle, metas) = setup();
        let pins = EffectivePins {
            component_lines: BTreeMap::new(),
            component_versions: BTreeMap::new(),
            lines: BTreeMap::from([("zlib".to_owned(), SlotChoice::named("zlib-ng", "2.3"))]),
            versions: BTreeMap::new(),
        };
        let err = resolve(
            &catalog,
            &bundle,
            &metas,
            "php",
            "8.5",
            &[],
            &pins,
            &PlatformContext::default(),
            &BTreeMap::new(),
        )
        .unwrap_err()
        .to_string();
        assert!(err.contains("源码段名"), "{err}");
        assert!(err.contains("zlib-ng-compat"), "{err}");
    }

    #[test]
    fn bare_line_uses_the_same_named_package() {
        let (catalog, bundle, metas) = setup();
        let pins = EffectivePins {
            component_lines: BTreeMap::new(),
            component_versions: BTreeMap::new(),
            lines: BTreeMap::from([("zlib".to_owned(), SlotChoice::bare("1.3"))]),
            versions: BTreeMap::new(),
        };
        let bindings = resolve(
            &catalog,
            &bundle,
            &metas,
            "php",
            "8.5",
            &[],
            &pins,
            &PlatformContext::default(),
            &BTreeMap::new(),
        )
        .unwrap();
        let bound = &bindings.lines["zlib"];
        assert_eq!(bound.package, "zlib");
        assert_eq!(bound.line, "1.3");
        assert_eq!(bound.virtual_line, "1.3");
    }

    fn add_provider_line(
        catalog: &mut Catalog,
        metas: &mut [RecipeMeta],
        package: &str,
        slot: &str,
        line: &str,
    ) {
        catalog.components.get_mut(package).unwrap().insert(
            line.to_owned(),
            vec![Artifact {
                version: format!("{line}.0"),
                url: format!("https://example.com/{package}-{line}.tar.gz"),
                sha256: String::new(),
            }],
        );
        metas
            .iter_mut()
            .find(|meta| meta.kind == Kind::Dep && meta.name == package)
            .unwrap()
            .provides
            .insert(
                line.to_owned(),
                BTreeMap::from([(slot.to_owned(), vec![line.to_owned()])]),
            );
    }

    #[test]
    fn provider_only_slot_uses_bundle_default() {
        let (catalog, bundle, metas) = setup();
        let bindings = resolve(
            &catalog,
            &bundle,
            &metas,
            "php",
            "8.5",
            &[],
            &EffectivePins::default(),
            &PlatformContext::default(),
            &BTreeMap::new(),
        )
        .unwrap();
        let bound = &bindings.lines["jpeg"];
        assert_eq!(bound.package, "libjpeg-turbo");
        assert_eq!(bound.line, "3.1");
        assert_eq!(bound.virtual_line, "3.1");
        assert!(
            !bindings.notes.iter().any(|note| note.contains("jpeg")),
            "{:?}",
            bindings.notes
        );
    }

    #[test]
    fn provider_only_slot_accepts_bare_and_named_lines() {
        for choice in [
            SlotChoice::bare("3.1"),
            SlotChoice::named("libjpeg-turbo", "3.1"),
        ] {
            let (catalog, bundle, metas) = setup();
            let pins = EffectivePins {
                component_lines: BTreeMap::new(),
                component_versions: BTreeMap::new(),
                lines: BTreeMap::from([("jpeg".to_owned(), choice)]),
                versions: BTreeMap::new(),
            };
            let bindings = resolve(
                &catalog,
                &bundle,
                &metas,
                "php",
                "8.5",
                &[],
                &pins,
                &PlatformContext::default(),
                &BTreeMap::new(),
            )
            .unwrap();
            let bound = &bindings.lines["jpeg"];
            assert_eq!(bound.package, "libjpeg-turbo");
            assert_eq!(bound.line, "3.1");
        }
    }

    #[test]
    fn provider_package_cannot_fill_a_provider_only_slot() {
        let (catalog, bundle, metas) = setup();
        let pins = EffectivePins {
            component_lines: BTreeMap::new(),
            component_versions: BTreeMap::new(),
            lines: BTreeMap::from([(
                "libjpeg-turbo".to_owned(),
                SlotChoice::named("libjpeg-turbo", "3.1"),
            )]),
            versions: BTreeMap::new(),
        };
        let err = resolve(
            &catalog,
            &bundle,
            &metas,
            "php",
            "8.5",
            &[],
            &pins,
            &PlatformContext::default(),
            &BTreeMap::new(),
        )
        .unwrap_err()
        .to_string();
        assert!(err.contains("provider 包"), "{err}");
        assert!(err.contains("--dep jpeg=libjpeg-turbo@"), "{err}");
    }

    #[test]
    fn provider_only_slot_prefers_bundle_default_over_other_lines() {
        let (mut catalog, bundle, mut metas) = setup();
        add_provider_line(&mut catalog, &mut metas, "libjpeg-turbo", "jpeg", "3.2");
        let bindings = resolve(
            &catalog,
            &bundle,
            &metas,
            "php",
            "8.5",
            &["gd".to_owned()],
            &EffectivePins::default(),
            &PlatformContext::default(),
            &BTreeMap::new(),
        )
        .unwrap();
        assert_eq!(bindings.lines["jpeg"].line, "3.1");
    }

    #[test]
    fn provider_only_slot_without_default_asks_for_dep() {
        let (mut catalog, mut bundle, mut metas) = setup();
        add_provider_line(&mut catalog, &mut metas, "libjpeg-turbo", "jpeg", "3.2");
        bundle.dep_lines.remove("jpeg");
        metas
            .iter_mut()
            .find(|meta| {
                meta.kind == Kind::Component
                    && meta.name == "gd"
                    && meta.product_dep_lines.contains_key("8.5")
            })
            .unwrap()
            .product_dep_lines
            .get_mut("8.5")
            .unwrap()
            .insert("jpeg".to_owned(), vec!["3.1".to_owned(), "3.2".to_owned()]);
        let err = resolve(
            &catalog,
            &bundle,
            &metas,
            "php",
            "8.5",
            &["gd".to_owned()],
            &EffectivePins::default(),
            &PlatformContext::default(),
            &BTreeMap::new(),
        )
        .unwrap_err()
        .to_string();
        assert!(err.contains("--dep jpeg"), "{err}");
    }

    #[test]
    fn provider_only_slot_is_bound_without_product_dep_lines() {
        let (catalog, mut bundle, mut metas) = setup();
        bundle.dep_lines.remove("jpeg");
        metas
            .iter_mut()
            .find(|meta| {
                meta.kind == Kind::Component
                    && meta.name == "gd"
                    && meta.product_dep_lines.contains_key("8.5")
            })
            .unwrap()
            .product_dep_lines
            .get_mut("8.5")
            .unwrap()
            .remove("jpeg");
        let bindings = resolve(
            &catalog,
            &bundle,
            &metas,
            "php",
            "8.5",
            &["gd".to_owned()],
            &EffectivePins::default(),
            &PlatformContext::default(),
            &BTreeMap::new(),
        )
        .unwrap();
        assert_eq!(bindings.lines["jpeg"].package, "libjpeg-turbo");
        assert_eq!(bindings.lines["jpeg"].line, "3.1");
    }

    #[test]
    fn provider_package_is_not_a_dependency_slot() {
        let (catalog, bundle, metas) = setup();
        let pins = EffectivePins {
            component_lines: BTreeMap::new(),
            component_versions: BTreeMap::new(),
            lines: BTreeMap::from([(
                "zlib-ng-compat".to_owned(),
                SlotChoice::named("zlib-ng-compat", "2.3"),
            )]),
            versions: BTreeMap::new(),
        };
        let err = resolve(
            &catalog,
            &bundle,
            &metas,
            "php",
            "8.5",
            &[],
            &pins,
            &PlatformContext::default(),
            &BTreeMap::new(),
        )
        .unwrap_err()
        .to_string();
        assert!(err.contains("provider 包"), "{err}");
        assert!(err.contains("--dep zlib=zlib-ng-compat@"), "{err}");
    }

    #[test]
    fn package_that_does_not_provide_the_slot_is_rejected() {
        let (catalog, bundle, metas) = setup();
        let pins = EffectivePins {
            component_lines: BTreeMap::new(),
            component_versions: BTreeMap::new(),
            lines: BTreeMap::from([("zlib".to_owned(), SlotChoice::named("openssl", "3.5"))]),
            versions: BTreeMap::new(),
        };
        let err = resolve(
            &catalog,
            &bundle,
            &metas,
            "php",
            "8.5",
            &[],
            &pins,
            &PlatformContext::default(),
            &BTreeMap::new(),
        )
        .unwrap_err()
        .to_string();
        assert!(err.contains("没有声明能填 zlib"), "{err}");
    }

    #[test]
    fn dependency_line_must_not_name_a_component() {
        let (catalog, mut bundle, metas) = setup();
        bundle
            .dep_lines
            .insert("swoole".to_owned(), "6.2".to_owned());
        let err = resolve(
            &catalog,
            &bundle,
            &metas,
            "php",
            "8.5",
            &[],
            &EffectivePins::default(),
            &PlatformContext::default(),
            &BTreeMap::new(),
        )
        .unwrap_err()
        .to_string();
        assert!(err.contains("是组件"), "{err}");
    }

    #[test]
    fn bundle_line_for_the_wrong_series_is_an_error() {
        let (catalog, mut bundle, metas) = package_setup("php", "7.4");
        bundle
            .component_lines
            .insert("xdebug".to_owned(), "3.5".to_owned());
        let err = resolve(
            &catalog,
            &bundle,
            &metas,
            "php",
            "7.4",
            &[],
            &EffectivePins::default(),
            &PlatformContext::default(),
            &BTreeMap::new(),
        )
        .unwrap_err()
        .to_string();
        assert!(
            err.contains("bundle 里 xdebug = 3.5 不支持产品 7.4"),
            "{err}"
        );
        assert!(err.contains("3.1"), "{err}");
    }

    #[test]
    fn single_line_component_not_for_this_series_is_skipped() {
        let (catalog, bundle, metas) = package_setup("php", "7.4");
        let bindings = resolve(
            &catalog,
            &bundle,
            &metas,
            "php",
            "7.4",
            &[],
            &EffectivePins::default(),
            &PlatformContext::default(),
            &BTreeMap::new(),
        )
        .expect("7.4 加载成功，只是不绑定 protobuf");
        assert!(!bindings.component_lines.contains_key("protobuf"));

        let err = resolve(
            &catalog,
            &bundle,
            &metas,
            "php",
            "7.4",
            &["protobuf".to_owned()],
            &EffectivePins::default(),
            &PlatformContext::default(),
            &BTreeMap::new(),
        )
        .unwrap_err()
        .to_string();
        assert!(
            err.contains("component:protobuf 5.36 不支持产品 7.4"),
            "{err}"
        );
    }

    fn dep_option_block(
        bundle: &mut Bundle,
        slot: &str,
        package: &str,
        line: &str,
        features: &[(&str, BundleLayer, &str)],
    ) {
        use crate::options::{DepOptionKey, OptionOrigin, ResolvedDepOptions};
        let mut resolved = ResolvedDepOptions::default();
        for (feature, layer, file) in features {
            resolved.features.insert(
                (*feature).to_owned(),
                OptionOrigin {
                    layer: *layer,
                    source_file: PathBuf::from(*file),
                    table: format!("dep_options.{slot}"),
                },
            );
        }
        bundle.dep_options.insert(
            DepOptionKey {
                slot: slot.to_owned(),
                package: package.to_owned(),
                line: line.to_owned(),
            },
            resolved,
        );
    }

    #[test]
    fn dep_options_match_bound_slot_package_and_line() {
        let mut bundle = Bundle::default();
        dep_option_block(
            &mut bundle,
            "libcurl",
            "libcurl",
            "8.4",
            &[("ssl", BundleLayer::Series, "bundle.toml")],
        );
        dep_option_block(
            &mut bundle,
            "jpeg",
            "libjpeg-turbo",
            "3.1",
            &[("turbo", BundleLayer::Product, "bundle.toml")],
        );
        // 另一条线、以及未绑定的槽都不生效。
        dep_option_block(
            &mut bundle,
            "libcurl",
            "libcurl",
            "8.3",
            &[("nghttp2", BundleLayer::Product, "bundle.toml")],
        );
        dep_option_block(
            &mut bundle,
            "phantom",
            "phantom",
            "1.0",
            &[("ghost", BundleLayer::Product, "bundle.toml")],
        );

        let mut bindings = Bindings::default();
        bindings.lines.insert(
            "libcurl".into(),
            BoundLine {
                package: "libcurl".into(),
                line: "8.4".into(),
                virtual_line: "8.4".into(),
            },
        );
        bindings.lines.insert(
            "jpeg".into(),
            BoundLine {
                package: "libjpeg-turbo".into(),
                line: "3.1".into(),
                virtual_line: "3.1".into(),
            },
        );
        let out = resolve_dep_feature_defaults(&bundle, &bindings);
        assert_eq!(out["libcurl"]["ssl"].source, BundleLayer::Series);
        assert!(!out["libcurl"].contains_key("nghttp2"));
        assert_eq!(out["jpeg"]["turbo"].source, BundleLayer::Product);
        assert!(out.values().all(|set| !set.contains_key("ghost")));
    }

    #[test]
    fn dep_options_map_provider_slot_by_final_binding() {
        let mut bundle = Bundle::default();
        dep_option_block(
            &mut bundle,
            "jpeg",
            "libjpeg-turbo",
            "3.1",
            &[("turbo", BundleLayer::Product, "bundles/php/php@8.5.toml")],
        );
        let mut bindings = Bindings::default();
        bindings.lines.insert(
            "jpeg".into(),
            BoundLine {
                package: "libjpeg-turbo".into(),
                line: "3.1".into(),
                virtual_line: "3.1".into(),
            },
        );
        let out = resolve_dep_feature_defaults(&bundle, &bindings);
        assert!(out.contains_key("jpeg"), "{out:?}");
        assert_eq!(
            out["jpeg"]["turbo"].source_file,
            PathBuf::from("bundles/php/php@8.5.toml")
        );
        // 包名不是 slot key，不会把 provider 当成独立槽。
        assert!(!out.contains_key("libjpeg-turbo"));
    }

    fn platform_meta(line: &str, expr: &str) -> RecipeMeta {
        let mut lines = BTreeMap::new();
        lines.insert(
            line.to_owned(),
            crate::recipe::LineMeta {
                product: vec!["8.5".to_owned()],
                platform: Some(expr.to_owned()),
                deps: BTreeMap::new(),
            },
        );
        RecipeMeta {
            kind: Kind::Component,
            name: "swoole".to_owned(),
            product: Some("php".to_owned()),
            catalog: "php-swoole".to_owned(),
            source: PathBuf::from("recipes/components/php/swoole.star"),
            lines,
            ..RecipeMeta::default()
        }
    }

    /// 自动选线只保留当前平台支持的版本线（§9）。
    #[test]
    fn allowed_lines_filters_by_platform() {
        let (catalog, _, _) = setup();
        let ctx = PlatformContext::default();

        let macos = platform_meta("6.0", "cfg(target_os = \"macos\")");
        assert!(
            allowed_lines(&catalog, &macos, "8.5", &ctx)
                .unwrap()
                .is_empty()
        );

        let linux = platform_meta("6.0", "cfg(target_os = \"linux\")");
        assert!(
            allowed_lines(&catalog, &linux, "8.5", &ctx)
                .unwrap()
                .contains("6.0")
        );
    }

    /// 显式指定不支持的线直接报错，信息用 LINES 字段名（§9）。
    #[test]
    fn explicit_line_on_unsupported_platform_is_an_error() {
        let (_, _, metas) = setup();
        let mut metas = metas;
        let meta = metas
            .iter_mut()
            .find(|meta| meta.kind == Kind::Component && meta.name == "swoole")
            .unwrap();
        meta.lines.get_mut("6.0").unwrap().platform = Some("cfg(target_os = \"macos\")".to_owned());

        let err = check_line_platform(
            &metas,
            "php",
            "8.5",
            None,
            "swoole",
            "6.0",
            &PlatformContext::default(),
        )
        .unwrap_err()
        .to_string();
        assert!(err.starts_with("component:swoole 不支持当前平台"), "{err}");
        assert!(
            err.contains("声明：LINES.6.0.platform = `cfg(target_os = \"macos\")`"),
            "{err}"
        );
    }
}
