//! Platform / Product Bundle 按固定顺序合并成一个 `EffectiveBundle`。
//!
//! - `bundles/platform/*.toml`：跨产品共用的依赖默认与工具链偏好；按 `--platform-bundle`
//!   选择，没选时要求唯一的 `default = true`。
//! - `bundles/product/<产品>/*.toml`：仓库维护的产品形态配置，由 `ProductBundleIndex` 索引和选择。
//!
//! 合并顺序固定为「全局基础 → 全局命中平台 → 产品基础 → 产品命中平台 →
//! 系列基础 → 系列命中平台」，优先级永远是系列 > 产品 > 平台表达式更具体与否无关。
//! 三层各有独立的顶层字段白名单，缺文件只对前两层按空配置处理。

use std::collections::{BTreeMap, BTreeSet};
use std::fs;
use std::path::{Path, PathBuf};

use anyhow::{Context, Result, anyhow, bail};
use cargo_platform::Platform;

use crate::bind::BundleLayer;
use crate::catalog::Catalog;
use crate::lock::EffectivePins;
use crate::options::{
    ComponentOptionKey, ComponentOptions, DepOptionKey, DepOptions, OptionOrigin,
    ResolvedComponentOptions, ResolvedDepOptions, apply_component_options, apply_dep_options,
    parse_dep_scope,
};
use crate::platform::{PlatformContext, PlatformDecl, Scope};
use crate::recipe::{ComponentSpec, DepSource, Kind, RecipeMeta, Registry, Selection};
use crate::strip::{
    GnuStripParamsDeclaration, StripConfig, StripDeclaration, apply_strip_declaration,
};

/// 块级 Options 声明：键、原始内容和来源。
#[derive(Debug, Clone)]
pub struct ScopedComponentBlock {
    pub key: ComponentOptionKey,
    pub options: ComponentOptions,
    pub origin: OptionOrigin,
}

#[derive(Debug, Clone)]
pub struct ScopedDepBlock {
    pub key: DepOptionKey,
    pub options: DepOptions,
    pub origin: OptionOrigin,
}

/// 三层合并后的有效 Bundle；Resolver 和后续流程只读这一份。
#[derive(Debug, Clone, Default)]
pub struct Bundle {
    pub product: String,
    pub component_lines: BTreeMap<String, String>,
    /// 有独立版本线的组件 -> 固定补丁版本（Bundle pin）。
    pub component_pins: BTreeMap<String, String>,
    /// 默认启用的产品 feature；空表示一个都不开。
    pub features: Vec<String>,
    /// 每个产品 feature 的来源层和声明文件。
    pub feature_source: BTreeMap<String, Sourced>,
    pub dep_lines: BTreeMap<String, String>,
    /// 依赖槽 -> 固定补丁版本（Bundle pin）。
    pub dep_pins: BTreeMap<String, String>,
    /// 每条依赖默认线的来源层和声明文件。
    pub dep_line_source: BTreeMap<String, Sourced>,
    /// 依赖槽 -> 默认来源（managed / bundled / system）。
    pub dep_sources: BTreeMap<String, String>,
    /// 默认安装的组件名集合；Options 不在这里。
    pub default_components: BTreeSet<String>,
    /// 组件 Options：按组件 + 作用域（组件线或 bundled 产品系列）合并。
    pub component_options: BTreeMap<ComponentOptionKey, ResolvedComponentOptions>,
    /// 依赖 / Provider Options：按槽 + 最终 `(package, line)` 合并。
    pub dep_options: BTreeMap<DepOptionKey, ResolvedDepOptions>,
    /// `domain` 段名 -> 段默认值，原样保存（如 `[sapi] default`、`[thread_safety] default`）。
    /// 段里怎么写由产品模块解释，通用层只按段名校验。
    pub domain: BTreeMap<String, toml::Value>,
    /// 全局层的 Linker 偏好；None 表示不表达偏好，按 `system` 处理。
    pub linker: Option<String>,
    /// 全局层的 Linker 回退链；第一项是第一备选。
    pub linker_fallback: Vec<String>,
    /// 全局层的编译器族偏好；None 表示沿用默认 CC / CXX 行为。
    pub compiler: Option<String>,
    /// 全局层的编译器族回退链；第一项是首选 compiler 之后的第一备选。
    pub compiler_fallback: Vec<String>,
    /// 其余默认值的来源：`default_components.<名>` / `domain.<段>`。
    pub sources: BTreeMap<String, Sourced>,
    /// Build Environment LTO 有效值（平台 `[toolchain.lto]` 默认；Dep）。
    pub build_environment_lto: bool,
    /// `build_environment_lto` 来自哪一层：`platform_bundle`。
    pub build_environment_lto_origin: Option<String>,
    /// Product LTO 有效值（只取 Product / Series Bundle `[product_build.lto]`；
    /// 未配置时按关闭，不受 Platform `[toolchain.lto]` 影响）。
    pub product_lto: bool,
    /// `product_lto` 来自哪一层：`product_bundle`；未配置时 None。
    pub product_lto_origin: Option<String>,
    /// Build Environment Strip 的有效策略（Dep / Tool）。
    pub build_environment_strip: StripConfig,
    /// Product Strip 的有效策略（Product / Extension）。
    pub product_strip: StripConfig,
}

/// 合并后一项默认值的来源层和声明文件。
#[derive(Debug, Clone)]
pub struct Sourced {
    pub source: BundleLayer,
    pub source_file: PathBuf,
}

pub type EffectiveBundle = Bundle;

/// 全局 Bundle：只放跨产品共用的依赖默认。
#[derive(Debug, Clone, Default)]
pub struct GlobalBundle {
    pub source_file: PathBuf,
    /// 依赖槽 -> 默认版本线。
    pub deps: BTreeMap<String, String>,
    /// 依赖槽 -> 固定补丁版本（Bundle pin）。
    pub dep_pins: BTreeMap<String, String>,
    /// 依赖槽 -> 默认来源。
    pub dep_sources: BTreeMap<String, String>,
    /// 依赖 / Provider Options 块。
    pub dep_options: Vec<ScopedDepBlock>,
    /// Linker 偏好；只在全局层允许。
    pub linker: Option<String>,
    /// Linker 回退链；只在全局层允许。
    pub linker_fallback: Vec<String>,
    /// 编译器族偏好；只在全局层允许，`None` 表示沿用默认行为。
    pub compiler: Option<String>,
    /// 编译器族回退链。
    pub compiler_fallback: Vec<String>,
    /// Platform Bundle `[toolchain.lto].enabled`；只作为 Build Environment LTO 默认。
    pub lto: Option<bool>,
    /// `[build_environment.strip]` 声明；同时作为 Product Strip 的默认值。
    pub build_environment_strip: Option<StripDeclaration>,
    pub target: Vec<TargetTable>,
}

/// 产品默认 Bundle 与产品系列 Bundle 共用的 schema。
#[derive(Debug, Clone, Default)]
pub struct ProductBundle {
    pub source_file: PathBuf,
    pub product: String,
    pub component_lines: BTreeMap<String, String>,
    /// 有独立版本线的组件 -> 固定补丁版本（Bundle pin）。
    pub component_pins: BTreeMap<String, String>,
    pub features: Vec<String>,
    /// 依赖槽 -> 默认版本线。
    pub deps: BTreeMap<String, String>,
    /// 依赖槽 -> 固定补丁版本（Bundle pin）。
    pub dep_pins: BTreeMap<String, String>,
    /// 依赖槽 -> 默认来源。
    pub dep_sources: BTreeMap<String, String>,
    pub component_options: Vec<ScopedComponentBlock>,
    pub dep_options: Vec<ScopedDepBlock>,
    pub default_components: BTreeSet<String>,
    pub domain: BTreeMap<String, toml::Value>,
    /// `[product_build.strip]` 声明；只作用于 Product Strip。
    pub product_build_strip: Option<StripDeclaration>,
    /// `[product_build.lto].enabled`；Product LTO 默认值，不写按关闭。
    pub product_build_lto: Option<bool>,
    pub target: Vec<TargetTable>,
}

/// 系列层与产品默认层同 schema。
pub type SeriesBundle = ProductBundle;

/// 一张 `[target.<表达式>]` 表；解析期就完成语法、cfg 白名单和子字段校验，
/// 是否命中当前平台留到合并时判断。
#[derive(Debug, Clone)]
pub struct TargetTable {
    /// 原始键：`cfg(...)` 表达式或精确 triple。
    pub expr: String,
    /// 诊断用表名，如 `[target.'cfg(distro = "fedora")']`。
    pub table: String,
    pub decl: PlatformDecl,
    pub platform: Platform,
    pub deps: BTreeMap<String, String>,
    pub dep_pins: BTreeMap<String, String>,
    pub dep_options: Vec<ScopedDepBlock>,
    pub component_options: Vec<ScopedComponentBlock>,
    pub default_components: BTreeSet<String>,
    pub domain: BTreeMap<String, toml::Value>,
}

/// Platform Bundle 索引条目：只记录名称、默认标记和文件位置。
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct PlatformBundleEntry {
    pub name: String,
    pub default: bool,
    pub source_file: PathBuf,
}

/// 全部 Platform Bundle 的身份索引。
#[derive(Debug, Clone, Default)]
pub struct PlatformBundleIndex {
    pub entries: Vec<PlatformBundleEntry>,
}

impl PlatformBundleIndex {
    /// 扫描 `bundles/platform/*.toml`，只读取并校验 Header（name / default）和名称唯一性。
    pub fn load(resources_root: &Path) -> Result<Self> {
        let platform_root = resources_root.join("bundles").join("platform");
        let mut entries = Vec::new();
        let mut seen: BTreeMap<String, PathBuf> = BTreeMap::new();
        for path in collect_toml_files(&platform_root)? {
            let raw = read_toml_table(&path)?;
            let header = platform_header(&raw, &path)?;
            if let Some(previous) = seen.insert(header.name.clone(), path.clone()) {
                bail!(
                    "{}: Platform Bundle 的 name={:?} 重复（已由 {} 声明）",
                    path.display(),
                    header.name,
                    previous.display()
                );
            }
            entries.push(PlatformBundleEntry {
                name: header.name,
                default: header.default,
                source_file: path,
            });
        }
        entries.sort_by(|a, b| {
            a.name
                .cmp(&b.name)
                .then_with(|| a.source_file.cmp(&b.source_file))
        });
        Ok(Self { entries })
    }

    /// 选择 Platform Bundle：显式名字优先，否则要求恰好一个 `default = true`。
    pub fn resolve(&self, requested: Option<&str>) -> Result<&PlatformBundleEntry> {
        if let Some(name) = requested {
            return self
                .entries
                .iter()
                .find(|entry| entry.name == name)
                .ok_or_else(|| {
                    anyhow!(
                        "找不到 Platform Bundle {name:?}（可用：{}）",
                        self.available_text()
                    )
                });
        }
        let defaults: Vec<&PlatformBundleEntry> =
            self.entries.iter().filter(|entry| entry.default).collect();
        match defaults.as_slice() {
            [entry] => Ok(*entry),
            [] if self.entries.is_empty() => bail!(
                "没有找到任何 Platform Bundle（bundles/platform/*.toml）；\
                 请添加 default = true 或使用 --platform-bundle <名字>"
            ),
            [] => bail!(
                "没有 default = true 的 Platform Bundle（可用：{}）；\
                 请保留一个默认，或用 --platform-bundle <名字> 指定",
                self.available_text()
            ),
            _ => bail!(
                "多个 Platform Bundle 声明了 default = true（{}）；\
                 请只保留一个默认，或用 --platform-bundle <名字> 指定",
                defaults
                    .iter()
                    .map(|entry| entry.name.as_str())
                    .collect::<Vec<_>>()
                    .join(", ")
            ),
        }
    }

    fn available_text(&self) -> String {
        if self.entries.is_empty() {
            return "无".to_owned();
        }
        self.entries
            .iter()
            .map(|entry| {
                if entry.default {
                    format!("{}（默认）", entry.name)
                } else {
                    entry.name.clone()
                }
            })
            .collect::<Vec<_>>()
            .join(", ")
    }
}

/// Product Bundle 索引条目：只记录身份信息，不解析 Bundle 内容。
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct ProductBundleEntry {
    pub product: String,
    pub series: String,
    pub package_name: String,
    pub tag: String,
    pub target_name: String,
    pub source_file: PathBuf,
}

/// 全部 Product Bundle 的身份索引。
#[derive(Debug, Clone, Default)]
pub struct ProductBundleIndex {
    pub entries: Vec<ProductBundleEntry>,
}

impl ProductBundleIndex {
    /// 扫描 `bundles/product/**/*.toml`，只校验 Header、目录、Package 引用和唯一性。
    pub fn load(resources_root: &Path, packages: &crate::package::PackageIndex) -> Result<Self> {
        let product_root = resources_root.join("bundles").join("product");
        let mut entries = Vec::new();
        let mut seen_tags: BTreeMap<(String, String, String), PathBuf> = BTreeMap::new();
        let mut seen_targets: BTreeMap<(String, String), PathBuf> = BTreeMap::new();
        for path in collect_toml_files(&product_root)? {
            let raw = read_toml_table(&path)?;
            let header = product_bundle_header(&raw, &path)?;
            check_product_bundle_dir(&path, &header.product)?;
            let package = match packages.product_named_series(&header.package_name, &header.series)
            {
                Some(package) => package,
                None => {
                    if let Some(other) = packages.packages.iter().find(|package| {
                        package.kind != Kind::Product && package.name == header.package_name
                    }) {
                        bail!(
                            "{}: Product Bundle 的 package_name={:?} 类型是 {}，必须是 product",
                            path.display(),
                            header.package_name,
                            other.kind.as_str()
                        );
                    }
                    bail!(
                        "{}: Product Bundle 的 package_name={:?} 与 series={} 在 Package Index 中找不到匹配的 product package",
                        path.display(),
                        header.package_name,
                        header.series
                    );
                }
            };
            let logical_product = package.product.as_deref().unwrap_or(&package.name);
            if logical_product != header.product {
                bail!(
                    "{}: Product Bundle 的 product={} 与 package {:?} 的 product={} 不一致",
                    path.display(),
                    header.product,
                    header.package_name,
                    logical_product
                );
            }
            if !package.series.iter().any(|item| item == &header.series) {
                bail!(
                    "{}: Product Bundle 的 series={} 不在 package {:?} 的 series 里（{}）",
                    path.display(),
                    header.series,
                    header.package_name,
                    package.series.join(", ")
                );
            }
            let target_name = generate_target(&header.product, &header.tag);
            let tag_key = (
                header.product.clone(),
                header.series.clone(),
                header.tag.clone(),
            );
            if let Some(previous) = seen_tags.insert(tag_key, path.clone()) {
                bail!(
                    "{}: Product Bundle 的 tag={:?} 在 {}@{} 下重复（已由 {} 声明）",
                    path.display(),
                    header.tag,
                    header.product,
                    header.series,
                    previous.display()
                );
            }
            let target_key = (target_name.clone(), header.series.clone());
            if let Some(previous) = seen_targets.insert(target_key, path.clone()) {
                bail!(
                    "{}: 安装目标 {}@{} 与 {} 冲突",
                    path.display(),
                    target_name,
                    header.series,
                    previous.display()
                );
            }
            entries.push(ProductBundleEntry {
                product: header.product,
                series: header.series,
                package_name: header.package_name,
                tag: header.tag,
                target_name,
                source_file: path,
            });
        }
        entries.sort_by(|a, b| {
            (&a.product, &a.series, &a.tag, &a.source_file).cmp(&(
                &b.product,
                &b.series,
                &b.tag,
                &b.source_file,
            ))
        });
        Ok(Self { entries })
    }

    /// 返回同一逻辑 Product（可限定 Series）下的全部 Bundle。
    pub fn filter(&self, product: &str, series: Option<&str>) -> Vec<&ProductBundleEntry> {
        self.entries
            .iter()
            .filter(|entry| {
                entry.product == product && series.is_none_or(|series| entry.series == series)
            })
            .collect()
    }

    /// 返回生成目标名等于 `target_name` 的全部 Bundle（跨 Series）。
    pub fn entries_by_target(&self, target_name: &str) -> Vec<&ProductBundleEntry> {
        self.entries
            .iter()
            .filter(|entry| entry.target_name == target_name)
            .collect()
    }

    /// 按安装目标名和 Series 解析唯一 Bundle 条目。
    pub fn resolve(&self, target_name: &str, series: &str) -> Result<&ProductBundleEntry> {
        let matches: Vec<&ProductBundleEntry> = self
            .entries
            .iter()
            .filter(|entry| entry.target_name == target_name && entry.series == series)
            .collect();
        match matches.as_slice() {
            [entry] => Ok(*entry),
            [] => {
                let available: Vec<String> = self
                    .filter_by_series(series)
                    .into_iter()
                    .map(|entry| format!("{}@{}", entry.target_name, entry.series))
                    .collect();
                let hint = if available.is_empty() {
                    String::new()
                } else {
                    format!("（可用：{}）", available.join(", "))
                };
                bail!("找不到安装目标 {target_name}@{series}{hint}")
            }
            _ => bail!("安装目标 {target_name}@{series} 匹配到多个 Product Bundle"),
        }
    }

    fn filter_by_series(&self, series: &str) -> Vec<&ProductBundleEntry> {
        self.entries
            .iter()
            .filter(|entry| entry.series == series)
            .collect()
    }
}

/// 由逻辑 Product 与 Bundle Tag 生成不带 `@series` 的安装目标名。
pub fn generate_target(product: &str, tag: &str) -> String {
    if tag == "default" {
        product.to_owned()
    } else {
        format!("{product}-{tag}")
    }
}

/// 一次命令解析出的安装目标身份：用户目标与逻辑产品分离。
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct InstallTarget {
    /// 用户可见安装目标名（不带 `@series`），如 `php`、`php-zts-embed`。
    pub target: String,
    /// 逻辑 Product，如 `php`。
    pub product: String,
    pub series: String,
    /// Bundle Tag，如 `default`、`zts-embed`。
    pub tag: String,
    /// Product Package 自然定义名，如 `php`。
    pub package_name: String,
}

impl InstallTarget {
    pub fn from_entry(entry: &ProductBundleEntry) -> Self {
        Self {
            target: entry.target_name.clone(),
            product: entry.product.clone(),
            series: entry.series.clone(),
            tag: entry.tag.clone(),
            package_name: entry.package_name.clone(),
        }
    }

    pub fn label(&self) -> String {
        format!("{}@{}", self.target, self.series)
    }

    pub fn validate(&self) -> Result<()> {
        let expected = generate_target(&self.product, &self.tag);
        if self.target != expected {
            bail!(
                "安装目标身份不一致：requested_target={:?}，但 logical_product={:?} 与 tag={:?} 生成 {:?}",
                self.target,
                self.product,
                self.tag,
                expected
            );
        }
        Ok(())
    }
}

/// 按 `@` 后的 Series 或显式补丁版本解析唯一 Product Bundle。
///
/// 补丁归属只基于候选条目引用的 Product Package 判断，不按逻辑 Product 猜测。
pub fn resolve_bundle_request<'a>(
    index: &'a ProductBundleIndex,
    packages: &crate::package::PackageIndex,
    catalog: &Catalog,
    metas: &[RecipeMeta],
    requested_target: &str,
    requested_version: &str,
) -> Result<&'a ProductBundleEntry> {
    let candidates = index.entries_by_target(requested_target);
    if candidates.is_empty() {
        let available: Vec<String> = index
            .entries
            .iter()
            .map(|entry| format!("{}@{}", entry.target_name, entry.series))
            .collect();
        let hint = if available.is_empty() {
            String::new()
        } else {
            format!("（可用：{}）", available.join(", "))
        };
        bail!("找不到安装目标 {requested_target}@{requested_version}{hint}");
    }
    if candidates
        .iter()
        .any(|entry| entry.series == requested_version)
    {
        return index.resolve(requested_target, requested_version);
    }

    let matches: Vec<&ProductBundleEntry> = candidates
        .iter()
        .copied()
        .filter_map(|entry| {
            let package = packages.product_named_series(&entry.package_name, &entry.series)?;
            let logical_product = package.product.as_deref().unwrap_or(&package.name);
            let in_catalog =
                [logical_product, package.catalog.as_str()]
                    .into_iter()
                    .any(|section| {
                        catalog
                            .artifact_for(section, &entry.series, requested_version)
                            .is_some()
                    });
            let in_recipe = metas.iter().any(|meta| {
                meta.kind == Kind::Product
                    && meta.name == logical_product
                    && meta.series.as_deref() == Some(entry.series.as_str())
                    && meta.package_id == package.id
                    && meta.version == requested_version
            });
            (in_catalog || in_recipe).then_some(entry)
        })
        .collect();
    match matches.as_slice() {
        [entry] => Ok(*entry),
        [] => {
            let available: Vec<String> = candidates
                .iter()
                .map(|entry| format!("{}@{}", entry.target_name, entry.series))
                .collect();
            bail!(
                "找不到 {}@{} 对应的 Product Bundle（候选系列：{}）",
                requested_target,
                requested_version,
                available.join(", ")
            )
        }
        _ => {
            let hits: Vec<String> = matches
                .iter()
                .map(|entry| format!("{}@{}", entry.target_name, entry.series))
                .collect();
            bail!(
                "{}@{} 同时匹配多个 Product Bundle（{}），无法确定 Series",
                requested_target,
                requested_version,
                hits.join(", ")
            )
        }
    }
}

fn check_product_bundle_dir(path: &Path, expected_product: &str) -> Result<()> {
    let dir = path
        .parent()
        .and_then(|parent| parent.file_name())
        .and_then(|name| name.to_str());
    if dir != Some(expected_product) {
        bail!(
            "{}: Product Bundle 所在目录必须与 product={:?} 一致",
            path.display(),
            expected_product
        );
    }
    Ok(())
}

/// 三层文件的加载结果；`effective()` 才按当前平台合并。
#[derive(Debug, Clone)]
pub struct BundleLayers {
    pub global: GlobalBundle,
    pub product: Option<ProductBundle>,
    pub series: SeriesBundle,
    /// 新布局选中的 Product Bundle 关联的 Product Package 内部键；旧布局为空。
    pub product_package_id: Option<String>,
}

impl BundleLayers {
    /// 按三层固定路径加载：
    /// `<root>/defaults.toml`、`<root>/bundles/<产品>/defaults.toml`、
    /// `<root>/bundles/<产品>/<系列>.toml`（必需）。
    ///
    /// 前两层缺失按空配置处理；其他读取 / 解析 / schema 错误原样报错。
    #[cfg(test)]
    pub fn load(
        root: &Path,
        product: &str,
        series: &str,
        metas: &[RecipeMeta],
        ctx: &PlatformContext,
    ) -> Result<Self> {
        let global = load_global(root, ctx)?;
        validate_global_keys(&global, metas)?;

        let product_layer = match load_product_layer(root, product, ctx)? {
            Some(layer) => {
                validate_declared_keys(&layer, metas)?;
                Some(layer)
            }
            None => None,
        };

        let series_layer = load_series_layer(root, product, series, ctx)?;
        validate_declared_keys(&series_layer, metas)?;

        Ok(Self {
            global,
            product: product_layer,
            series: series_layer,
            product_package_id: None,
        })
    }

    /// 按新 Repository 布局加载：默认 Platform Bundle + 由 Product Bundle Index 选中的
    /// Product Bundle 条目。
    #[cfg(test)]
    pub fn load_package(
        resources_root: &Path,
        entry: &ProductBundleEntry,
        packages: &crate::package::PackageIndex,
        metas: &[RecipeMeta],
        ctx: &PlatformContext,
    ) -> Result<Self> {
        let index = PlatformBundleIndex::load(resources_root)?;
        let platform_bundle = index.resolve(None)?;
        Self::load_package_selected(entry, platform_bundle, packages, metas, ctx)
    }

    /// 按显式选中的 Platform Bundle 和 Product Bundle 条目加载。
    ///
    /// 只完整解析选中的 Bundle；未选中的文件只读取身份声明。Product Bundle
    /// 的 `package_name` 按自然名与 `series` 匹配 Package Index 中的 Product Package。
    pub fn load_package_selected(
        entry: &ProductBundleEntry,
        platform_bundle: &PlatformBundleEntry,
        packages: &crate::package::PackageIndex,
        metas: &[RecipeMeta],
        ctx: &PlatformContext,
    ) -> Result<Self> {
        let path = &platform_bundle.source_file;
        let mut raw = read_toml_table(path)?;
        let header = platform_header(&raw, path)?;
        if header.name != platform_bundle.name || header.default != platform_bundle.default {
            bail!(
                "{}: Platform Bundle Header 与索引条目不一致",
                path.display()
            );
        }
        raw.remove("name");
        raw.remove("default");
        let global =
            parse_layer(path, raw, BundleLayer::Global, ctx, None, None)?.into_global(path);
        validate_global_keys(&global, metas)?;

        let path = &entry.source_file;
        let raw = read_toml_table(path)?;
        let header = product_bundle_header(&raw, path)?;
        if header.product != entry.product
            || header.series != entry.series
            || header.package_name != entry.package_name
            || header.tag != entry.tag
        {
            bail!(
                "{}: Product Bundle 的 Header 与索引条目不一致",
                path.display()
            );
        }
        let package = packages
            .product_named_series(&entry.package_name, &entry.series)
            .ok_or_else(|| {
                anyhow!(
                    "{}: Product Bundle 的 package_name={:?} 与 series={} 在 Package Index 中找不到匹配的 product package",
                    path.display(),
                    entry.package_name,
                    entry.series
                )
            })?;
        let series_layer = parse_layer(
            path,
            raw,
            BundleLayer::Series,
            ctx,
            Some(&entry.product),
            Some(&entry.series),
        )?
        .into_product(path);
        validate_declared_keys(&series_layer, metas)?;
        validate_bundled_scopes(
            &series_layer,
            metas,
            packages,
            &entry.product,
            &entry.series,
            &package.id,
        )?;

        Ok(Self {
            global,
            product: None,
            series: series_layer,
            product_package_id: Some(package.id.clone()),
        })
    }

    /// 只加载 Platform Bundle：`lib:` 单独构建依赖时没有 Product Bundle，
    /// 依赖默认线、`[dep_options]`、toolchain 偏好都只来自平台层。
    pub fn load_platform_only(
        platform_bundle: &PlatformBundleEntry,
        metas: &[RecipeMeta],
        ctx: &PlatformContext,
    ) -> Result<Self> {
        let path = &platform_bundle.source_file;
        let mut raw = read_toml_table(path)?;
        let header = platform_header(&raw, path)?;
        if header.name != platform_bundle.name || header.default != platform_bundle.default {
            bail!(
                "{}: Platform Bundle Header 与索引条目不一致",
                path.display()
            );
        }
        raw.remove("name");
        raw.remove("default");
        let global =
            parse_layer(path, raw, BundleLayer::Global, ctx, None, None)?.into_global(path);
        validate_global_keys(&global, metas)?;
        Ok(Self {
            global,
            product: None,
            series: SeriesBundle::default(),
            product_package_id: None,
        })
    }

    /// 按固定顺序合并三层，产出当前平台下的有效配置。
    pub fn effective(&self, ctx: &PlatformContext) -> Result<EffectiveBundle> {
        let mut merged = Merged::default();
        merged.apply_global(&self.global, ctx)?;
        if let Some(product) = &self.product {
            merged.apply_layer(product, ctx, BundleLayer::Product)?;
        }
        merged.apply_layer(&self.series, ctx, BundleLayer::Series)?;
        merged.finish()
    }
}

impl Bundle {
    /// 兼容入口：只加载一个系列文件，按空的全局 / 产品默认层合并。
    ///
    /// 生产路径用 [`BundleLayers::load`]；这个入口保留给测试和只关心单文件的调用。
    #[cfg(test)]
    pub fn load(path: &Path) -> Result<Self> {
        let ctx = PlatformContext::current()?;
        let raw = read_required(path)?;
        let series =
            parse_layer(path, raw, BundleLayer::Series, &ctx, None, None)?.into_product(path);
        BundleLayers {
            global: GlobalBundle::default(),
            product: None,
            series,
            product_package_id: None,
        }
        .effective(&ctx)
    }

    pub fn check_product(&self, product: &str) -> Result<()> {
        if self.product != product {
            bail!(
                "bundle 的 product={} 与当前产品 {product} 不一致",
                self.product
            );
        }
        Ok(())
    }

    /// 某组件当前作用域下合并后的 Options；未匹配返回 None。
    pub fn component_options_for(
        &self,
        component: &str,
        scope: &str,
    ) -> Option<&ResolvedComponentOptions> {
        self.component_options.get(&ComponentOptionKey {
            component: component.to_owned(),
            scope: scope.to_owned(),
        })
    }

    /// 某个依赖默认线的来源；错误信息用它指出版本线来自哪一层。
    #[cfg(test)]
    pub fn dep_line_origin(&self, slot: &str) -> Option<&Sourced> {
        self.dep_line_source.get(slot)
    }

    /// Bundle 为这个组件声明的固定补丁版本；只匹配组件默认线。
    pub fn component_pinned_version(&self, name: &str, line: &str) -> Option<&str> {
        self.component_pins
            .get(name)
            .filter(|_| {
                self.component_lines
                    .get(name)
                    .is_some_and(|declared| declared == line)
            })
            .map(String::as_str)
    }

    /// Bundle 为这个依赖槽声明的固定补丁版本；只匹配依赖默认线。
    pub fn dep_pinned_version(&self, slot: &str, line: &str) -> Option<&str> {
        self.dep_pins
            .get(slot)
            .filter(|_| {
                self.dep_lines.get(slot).is_some_and(|declared| {
                    crate::bind::parse_slot_value(declared).is_ok_and(|choice| choice.line == line)
                })
            })
            .map(String::as_str)
    }
}

/// 加载全局层；文件缺失按空配置处理。
///
/// 全局层也放在 `bundles/` 下，和产品默认层、系列文件同一目录：
/// `bundles/defaults.toml` → `bundles/<产品>/defaults.toml` → `bundles/<产品>/<系列>.toml`。
#[cfg(test)]
fn load_global(root: &Path, ctx: &PlatformContext) -> Result<GlobalBundle> {
    let path = root.join("bundles").join("defaults.toml");
    let Some(raw) = read_optional(&path)? else {
        return Ok(GlobalBundle::default());
    };
    Ok(parse_layer(&path, raw, BundleLayer::Global, ctx, None, None)?.into_global(&path))
}

/// 加载产品默认层；文件缺失返回 `None`（空产品层，跳过跨系列 pass）。
#[cfg(test)]
fn load_product_layer(
    root: &Path,
    product: &str,
    ctx: &PlatformContext,
) -> Result<Option<ProductBundle>> {
    let path = root.join("bundles").join(product).join("defaults.toml");
    let Some(raw) = read_optional(&path)? else {
        return Ok(None);
    };
    let layer = parse_layer(&path, raw, BundleLayer::Product, ctx, Some(product), None)?
        .into_product(&path);
    Ok(Some(layer))
}

/// 加载系列层；文件必需。
#[cfg(test)]
fn load_series_layer(
    root: &Path,
    product: &str,
    series: &str,
    ctx: &PlatformContext,
) -> Result<ProductBundle> {
    let path = root
        .join("bundles")
        .join(product)
        .join(format!("{series}.toml"));
    let raw = read_required(&path)?;
    Ok(parse_layer(
        &path,
        raw,
        BundleLayer::Series,
        ctx,
        Some(product),
        Some(series),
    )?
    .into_product(&path))
}

fn collect_toml_files(dir: &Path) -> Result<Vec<PathBuf>> {
    let mut out = Vec::new();
    if !dir.is_dir() {
        return Ok(out);
    }
    let mut entries: Vec<PathBuf> = fs::read_dir(dir)
        .with_context(|| format!("读不到目录 {}", dir.display()))?
        .map(|entry| entry.map(|entry| entry.path()))
        .collect::<Result<_, _>>()?;
    entries.sort();
    for path in entries {
        if path.is_dir() {
            out.extend(collect_toml_files(&path)?);
        } else if path.extension().and_then(|ext| ext.to_str()) == Some("toml") {
            out.push(path);
        }
    }
    Ok(out)
}

fn check_default_components_last(path: &Path, text: &str) -> Result<()> {
    fn header_name(line: &str) -> Option<&str> {
        let trimmed = line.trim();
        if !trimmed.starts_with('[') {
            return None;
        }
        let end = trimmed.find(']')?;
        let rest = trimmed[end + 1..].trim_start();
        if !rest.is_empty() && !rest.starts_with('#') {
            return None;
        }
        Some(trimmed[1..end].trim())
    }
    let mut seen = false;
    for line in text.lines() {
        let Some(name) = header_name(line) else {
            continue;
        };
        if seen {
            bail!(
                "{}: [default_components] 必须是 Bundle 文件最后一个表（后面不能再跟 [{name}]）",
                path.display()
            );
        }
        if name == "default_components" {
            seen = true;
        }
    }
    Ok(())
}

fn read_toml_table(path: &Path) -> Result<toml::Table> {
    let text = fs::read_to_string(path).with_context(|| format!("读不到 {}", path.display()))?;
    check_default_components_last(path, &text)?;
    toml::from_str(&text).with_context(|| format!("{} 不是合法的 TOML", path.display()))
}

struct PlatformHeader {
    name: String,
    default: bool,
}

struct ProductBundleHeader {
    product: String,
    series: String,
    package_name: String,
    tag: String,
    features: Vec<String>,
}

fn string_field(table: &toml::Table, key: &str, path: &Path) -> Result<String> {
    let value = table
        .get(key)
        .ok_or_else(|| anyhow!("{}: Bundle 声明缺少 {key}", path.display()))?;
    let text = value
        .as_str()
        .ok_or_else(|| anyhow!("{}: Bundle 的 {key} 必须是字符串", path.display()))?;
    if text.trim().is_empty() {
        bail!("{}: Bundle 的 {key} 不能为空", path.display());
    }
    Ok(text.to_owned())
}

fn bool_field(table: &toml::Table, key: &str, path: &Path) -> Result<bool> {
    match table.get(key) {
        Some(value) => value
            .as_bool()
            .ok_or_else(|| anyhow!("{}: Bundle 的 {key} 必须是布尔值", path.display())),
        None => Ok(false),
    }
}

fn platform_header(table: &toml::Table, path: &Path) -> Result<PlatformHeader> {
    for forbidden in ["product", "series", "package"] {
        if table.contains_key(forbidden) {
            bail!(
                "{}: Platform Bundle 不能声明 {forbidden}（只允许 name / default 和平台默认字段）",
                path.display()
            );
        }
    }
    let name = string_field(table, "name", path)?;
    if !valid_platform_bundle_name(&name) {
        bail!(
            "{}: Platform Bundle 的 name={name:?} 含非法字符（只允许 ASCII 字母、数字、点、下划线、连字符，且不能是 . 或 ..）",
            path.display()
        );
    }
    Ok(PlatformHeader {
        name,
        default: bool_field(table, "default", path)?,
    })
}

fn valid_platform_bundle_name(value: &str) -> bool {
    !value.is_empty()
        && value != "."
        && value != ".."
        && !value.starts_with('.')
        && !value.ends_with('.')
        && value
            .chars()
            .all(|ch| ch.is_ascii_alphanumeric() || matches!(ch, '.' | '_' | '-'))
}

/// 取 Product Bundle 的 `[product]` 表；旧顶层裸键给出迁移错误。
fn product_table<'a>(raw: &'a toml::Table, path: &Path) -> Result<&'a toml::Table> {
    for forbidden in ["name", "default", "package"] {
        if raw.contains_key(forbidden) {
            bail!(
                "{}: Product Bundle 不能声明旧字段 {forbidden}（固定 Header 为 product / series / package_name / tag）",
                path.display()
            );
        }
    }
    for old in ["series", "package_name", "tag"] {
        if raw.contains_key(old) {
            bail!(
                "{}: Product Bundle 的 {old} 必须写在 [product] 表里，不再使用顶层裸键",
                path.display()
            );
        }
    }
    if raw.get("features").is_some() {
        bail!(
            "{}: 产品 features 必须写在 [product] 表的 features，不再使用顶层 features",
            path.display()
        );
    }
    match raw.get("product") {
        Some(toml::Value::Table(table)) => Ok(table),
        Some(toml::Value::String(_)) => bail!(
            "{}: Product Bundle 的 product 必须写在 [product] 表里（例如 product = \"php\" 应放进 [product]）",
            path.display()
        ),
        Some(_) => bail!("{}: [product] 必须是表", path.display()),
        None => bail!("{}: Product Bundle 缺少 [product] 表", path.display()),
    }
}

fn product_bundle_header(raw: &toml::Table, path: &Path) -> Result<ProductBundleHeader> {
    let table = product_table(raw, path)?;
    let mut allowed = ["product", "series", "package_name", "tag", "features"]
        .into_iter()
        .collect::<BTreeSet<_>>();
    for key in table.keys() {
        if !allowed.remove(key.as_str()) {
            if matches!(key.as_str(), "name" | "default" | "package") {
                bail!(
                    "{}: Product Bundle 不能声明旧字段 {key}（固定 Header 为 product / series / package_name / tag）",
                    path.display()
                );
            }
            bail!(
                "{}: [product] 里未知字段 {key}（允许：product、series、package_name、tag、features）",
                path.display()
            );
        }
    }
    let product = string_field(table, "product", path)?;
    let series = string_field(table, "series", path)?;
    let package_name = string_field(table, "package_name", path)?;
    let tag = string_field(table, "tag", path)?;
    validate_product_identifier(&product, "product", path)?;
    validate_series_identifier(&series, "series", path)?;
    validate_tag(&tag, path)?;
    let features = match table.get("features") {
        Some(value) => parse_features(value.clone(), path)?,
        None => Vec::new(),
    };
    Ok(ProductBundleHeader {
        product,
        series,
        package_name,
        tag,
        features,
    })
}

/// `product` / `series` 必须能安全用于目录名和安装目标路径。
fn validate_name_identifier(value: &str, field: &str, path: &Path) -> Result<()> {
    let valid = !value.is_empty()
        && value != "."
        && value != ".."
        && value
            .chars()
            .all(|ch| ch.is_ascii_alphanumeric() || matches!(ch, '.' | '_' | '-'))
        && !value.starts_with('.')
        && !value.ends_with('.');
    if !valid {
        bail!(
            "{}: Product Bundle 的 {field}={value:?} 含非法字符（只允许 ASCII 字母、数字、点、下划线、连字符，且不能是 . 或 ..）",
            path.display()
        );
    }
    Ok(())
}

fn validate_product_identifier(value: &str, field: &str, path: &Path) -> Result<()> {
    validate_name_identifier(value, field, path)
}

fn validate_series_identifier(value: &str, field: &str, path: &Path) -> Result<()> {
    validate_name_identifier(value, field, path)
}

fn validate_tag(value: &str, path: &Path) -> Result<()> {
    let bytes = value.as_bytes();
    let valid = !bytes.is_empty()
        && bytes
            .iter()
            .all(|byte| byte.is_ascii_lowercase() || byte.is_ascii_digit() || *byte == b'-')
        && bytes.first() != Some(&b'-')
        && bytes.last() != Some(&b'-')
        && !value.contains("--");
    if !valid {
        bail!(
            "{}: Product Bundle 的 tag={value:?} 不合法（只允许小写 ASCII 字母、数字和单个连字符，不能为空或首尾/连续连字符）",
            path.display()
        );
    }
    Ok(())
}

#[cfg(test)]
fn read_required(path: &Path) -> Result<toml::Table> {
    let text = fs::read_to_string(path).with_context(|| format!("读不到 {}", path.display()))?;
    check_default_components_last(path, &text)?;
    toml::from_str(&text).with_context(|| format!("{} 不是合法的 bundle", path.display()))
}

/// 可选层只把 `NotFound` 视为空配置；权限 / 读取 / TOML / schema 错误原样报错。
#[cfg(test)]
fn read_optional(path: &Path) -> Result<Option<toml::Table>> {
    match fs::read_to_string(path) {
        Ok(text) => {
            Ok(Some(toml::from_str(&text).with_context(|| {
                format!("{} 不是合法的 bundle", path.display())
            })?))
        }
        Err(err) if err.kind() == std::io::ErrorKind::NotFound => Ok(None),
        Err(err) => Err(err).with_context(|| format!("读不到 {}", path.display())),
    }
}

/// 一次解析出来的层内容；顶层字段白名单在 [`parse_layer`] 里按层区分。
#[derive(Debug, Default)]
struct ParsedLayer {
    product: Option<String>,
    component_lines: BTreeMap<String, String>,
    component_pins: BTreeMap<String, String>,
    features: Vec<String>,
    deps: BTreeMap<String, String>,
    dep_pins: BTreeMap<String, String>,
    dep_sources: BTreeMap<String, String>,
    component_options: Vec<ScopedComponentBlock>,
    dep_options: Vec<ScopedDepBlock>,
    default_components: BTreeSet<String>,
    linker: Option<String>,
    linker_fallback: Vec<String>,
    compiler: Option<String>,
    compiler_fallback: Vec<String>,
    lto: Option<bool>,
    build_environment_strip: Option<StripDeclaration>,
    product_build_strip: Option<StripDeclaration>,
    product_build_lto: Option<bool>,
    domain: BTreeMap<String, toml::Value>,
    target: Vec<TargetTable>,
}

impl ParsedLayer {
    fn into_global(self, path: &Path) -> GlobalBundle {
        GlobalBundle {
            source_file: path.to_path_buf(),
            deps: self.deps,
            dep_pins: self.dep_pins,
            dep_sources: self.dep_sources,
            dep_options: self.dep_options,
            linker: self.linker,
            linker_fallback: self.linker_fallback,
            compiler: self.compiler,
            compiler_fallback: self.compiler_fallback,
            lto: self.lto,
            build_environment_strip: self.build_environment_strip,
            target: self.target,
        }
    }

    fn into_product(self, path: &Path) -> ProductBundle {
        ProductBundle {
            source_file: path.to_path_buf(),
            product: self.product.unwrap_or_default(),
            component_lines: self.component_lines,
            component_pins: self.component_pins,
            features: self.features,
            deps: self.deps,
            dep_pins: self.dep_pins,
            dep_sources: self.dep_sources,
            component_options: self.component_options,
            dep_options: self.dep_options,
            default_components: self.default_components,
            domain: self.domain,
            product_build_strip: self.product_build_strip,
            product_build_lto: self.product_build_lto,
            target: self.target,
        }
    }
}

/// 解析一个 Bundle 文件；每一层有独立的顶层字段白名单。
fn parse_layer(
    path: &Path,
    raw: toml::Table,
    layer: BundleLayer,
    ctx: &PlatformContext,
    expected_product: Option<&str>,
    expected_series: Option<&str>,
) -> Result<ParsedLayer> {
    let mut out = ParsedLayer::default();

    if layer == BundleLayer::Global {
        for (key, value) in raw {
            match key.as_str() {
                "deps" => {
                    let parsed = parse_dep_lines(value, path, "[deps]")?;
                    out.deps = parsed.lines;
                    out.dep_pins = parsed.pins;
                }
                "dep_sources" => out.dep_sources = parse_dep_sources(value, path)?,
                "dep_options" => {
                    out.dep_options =
                        parse_dep_options_table(value, path, layer, "dep_options", "")?;
                }
                "dep_features" => bail!(
                    "{}: [dep_features] 已被 [dep_options.<槽>.\"<包@线>\"] 取代；\
                     请按实际支持的包线迁移",
                    path.display()
                ),
                "toolchain" => {
                    let parsed = parse_toolchain(value, path)?;
                    out.linker = parsed.linker;
                    out.linker_fallback = parsed.linker_fallback;
                    out.lto = parsed.lto;
                    out.compiler = parsed.compiler;
                    out.compiler_fallback = parsed.compiler_fallback;
                }
                "build_environment" => {
                    out.build_environment_strip = Some(parse_build_environment_strip(value, path)?);
                }
                "target" => {
                    out.target = parse_target(value, path, ctx, layer, None)?;
                }
                _ => bail!(
                    "{} 的 {key} 不是全局 Bundle 允许的字段（允许：[toolchain]、[build_environment]、[deps]、[dep_sources]、[dep_options]、[target...]）",
                    path.display()
                ),
            }
        }
        return Ok(out);
    }

    // Product / Series 层必须有 [product] 表；Header 与产品 features 都从这里读。
    let header = product_bundle_header(&raw, path)?;
    if let Some(expected) = expected_product
        && header.product != expected
    {
        bail!(
            "{} 的 product={} 与目录 {expected} 不一致",
            path.display(),
            header.product
        );
    }
    if let Some(expected) = expected_series
        && header.series != expected
    {
        bail!(
            "{} 的 [product].series={} 与当前系列 {expected} 不一致",
            path.display(),
            header.series
        );
    }
    out.product = Some(header.product);
    out.features = header.features;

    for (key, value) in raw {
        match key.as_str() {
            "product" => continue,
            "toolchain" => bail!(
                "{} 的 [toolchain] 只写在 Platform Bundle bundles/platform/*.toml，\
                 不放在产品 / 系列层",
                path.display()
            ),
            "features" => bail!(
                "{}: 产品 features 必须写在 [product] 表的 features，不再使用顶层 features",
                path.display()
            ),
            "components" => {
                let table = value
                    .as_table()
                    .ok_or_else(|| anyhow!("{} 的 [components] 必须是表", path.display()))?;
                for (name, spec) in table {
                    if name.is_empty() {
                        bail!("{} 的 [components] 里有空名字", path.display());
                    }
                    if spec.as_table().is_some_and(|t| t.is_empty()) {
                        bail!(
                            "{} 的 [components] 里 {name} 必须是版本线字符串或 {{ version, pin }} 表",
                            path.display()
                        );
                    }
                    let decl =
                        parse_line_decl(spec.clone(), path, &format!("[components].{name}"))?;
                    out.component_lines.insert(name.clone(), decl.line);
                    if let Some(pin) = decl.pin {
                        out.component_pins.insert(name.clone(), pin);
                    }
                }
            }
            "deps" => {
                let parsed = parse_dep_lines(value, path, "[deps]")?;
                out.deps = parsed.lines;
                out.dep_pins = parsed.pins;
            }
            "dep_sources" => out.dep_sources = parse_dep_sources(value, path)?,
            "component_options" => {
                out.component_options =
                    parse_component_options_table(value, path, layer, "component_options", "")?;
            }
            "dep_options" => {
                out.dep_options = parse_dep_options_table(value, path, layer, "dep_options", "")?;
            }
            "default_components" => {
                out.default_components =
                    parse_default_components(value, path, "default_components")?;
            }
            "dep_features" => bail!(
                "{}: [dep_features] 已被 [dep_options.<槽>.\"<包@线>\"] 取代；\
                 请按实际支持的包线迁移",
                path.display()
            ),
            "dep_variants" => bail!(
                "{}: [dep_variants] 已被 [dep_options.<槽>.\"<包@线>\"] 的 variant 取代",
                path.display()
            ),
            "component_presets" => bail!(
                "{}: [component_presets] 已被 [component_options.<组件>.\"<作用域>\"] 取代",
                path.display()
            ),
            "targets" => bail!(
                "{} 的 [targets] 已改名为 [sapi]：产品段名就是命令行参数名",
                path.display()
            ),
            "product_build" => {
                let (strip, lto) = parse_product_build(value, path)?;
                out.product_build_strip = strip;
                out.product_build_lto = lto;
            }
            "build_environment" => bail!(
                "{} 的 [build_environment] 只写在 Platform Bundle bundles/platform/*.toml，\
                 不放在产品 / 系列层",
                path.display()
            ),
            "target" => {
                let product = out.product.clone();
                out.target = parse_target(value, path, ctx, layer, product.as_deref())?;
            }
            _ => match value {
                toml::Value::String(_) => bail!(
                    "{}: 组件默认线 {key} 必须写在 [components] 表里，不再使用顶层裸键",
                    path.display()
                ),
                toml::Value::Table(table)
                    if table.contains_key("version") || table.contains_key("pin") =>
                {
                    bail!(
                        "{}: 组件默认线 {key} 必须写在 [components] 表里，不再使用顶层裸键",
                        path.display()
                    )
                }
                toml::Value::Table(_) => {
                    out.domain.insert(key, value);
                }
                _ => bail!(
                    "{} 的 {key} 必须是表：组件默认线写在 [components]，依赖库默认线写在 [deps]，\
                     组件选项写在 [component_options]，依赖选项写在 [dep_options]，\
                     默认组件写在 [default_components]，产品段默认值写成 [段名]",
                    path.display()
                ),
            },
        }
    }
    Ok(out)
}

fn parse_build_environment_strip(value: toml::Value, path: &Path) -> Result<StripDeclaration> {
    parse_strip_section(value, path, "build_environment", "strip")
}

/// `[product_build]` 目前允许 `strip` 与 `lto` 两张子表；两者都必须非空。
fn parse_product_build(
    value: toml::Value,
    path: &Path,
) -> Result<(Option<StripDeclaration>, Option<bool>)> {
    let table = value
        .as_table()
        .ok_or_else(|| anyhow!("{} 的 [product_build] 必须是表", path.display()))?;
    for key in table.keys() {
        if !matches!(key.as_str(), "strip" | "lto") {
            bail!(
                "{} 的 [product_build] 里未知字段 {key}（只允许 strip、lto）",
                path.display()
            );
        }
    }
    if table.is_empty() {
        bail!("{} 的 [product_build] 不能为空", path.display());
    }
    let strip = match table.get("strip") {
        Some(value) => Some(parse_strip_declaration(
            value,
            path,
            "[product_build.strip]",
        )?),
        None => None,
    };
    let lto = match table.get("lto") {
        Some(value) => Some(parse_lto_declaration(value, path, "[product_build.lto]")?),
        None => None,
    };
    Ok((strip, lto))
}

/// `[toolchain.lto]` 与 `[product_build.lto]` 共用：只允许 enabled 布尔值。
fn parse_lto_declaration(value: &toml::Value, path: &Path, field: &str) -> Result<bool> {
    let table = value
        .as_table()
        .ok_or_else(|| anyhow!("{} 的 {field} 必须是表", path.display()))?;
    for key in table.keys() {
        if !crate::lto::ALLOWED_FIELDS.contains(&key.as_str()) {
            bail!(
                "{} 的 {field} 里未知字段 {key}（只允许 enabled）",
                path.display()
            );
        }
    }
    let enabled = table
        .get("enabled")
        .ok_or_else(|| anyhow!("{} 的 {field} 缺少 enabled", path.display()))?;
    enabled
        .as_bool()
        .ok_or_else(|| anyhow!("{} 的 {field}.enabled 必须是布尔值", path.display()))
}

fn parse_strip_section(
    value: toml::Value,
    path: &Path,
    section: &str,
    inner: &str,
) -> Result<StripDeclaration> {
    let table = value
        .as_table()
        .ok_or_else(|| anyhow!("{} 的 [{section}] 必须是表", path.display()))?;
    for key in table.keys() {
        if key != inner {
            bail!(
                "{} 的 [{section}] 里未知字段 {key}（只允许 {inner}）",
                path.display()
            );
        }
    }
    let strip = table.get(inner).ok_or_else(|| {
        anyhow!(
            "{} 的 [{section}] 缺少 [{section}.{inner}] 表",
            path.display()
        )
    })?;
    parse_strip_declaration(strip, path, &format!("[{section}.{inner}]"))
}

fn parse_strip_declaration(
    value: &toml::Value,
    path: &Path,
    field: &str,
) -> Result<StripDeclaration> {
    let table = value
        .as_table()
        .ok_or_else(|| anyhow!("{} 的 {field} 必须是表", path.display()))?;
    for key in table.keys() {
        if !matches!(key.as_str(), "enabled" | "gnu" | "llvm") {
            bail!(
                "{} 的 {field} 里未知字段 {key}（只允许 enabled / gnu / llvm）",
                path.display()
            );
        }
    }
    let enabled = match table.get("enabled") {
        Some(value) => Some(
            value
                .as_bool()
                .ok_or_else(|| anyhow!("{} 的 {field}.enabled 必须是布尔值", path.display()))?,
        ),
        None => None,
    };
    let gnu = match table.get("gnu") {
        Some(value) => Some(parse_gnu_strip_declaration(
            value,
            path,
            &format!("{field}.gnu"),
        )?),
        None => None,
    };
    let llvm = match table.get("llvm") {
        Some(value) => Some(parse_gnu_strip_declaration(
            value,
            path,
            &format!("{field}.llvm"),
        )?),
        None => None,
    };
    if enabled.is_none() && gnu.is_none() && llvm.is_none() {
        bail!(
            "{} 的 {field} 不能为空（至少声明 enabled、gnu 或 llvm）",
            path.display()
        );
    }
    Ok(StripDeclaration { enabled, gnu, llvm })
}

fn parse_gnu_strip_declaration(
    value: &toml::Value,
    path: &Path,
    field: &str,
) -> Result<GnuStripParamsDeclaration> {
    let table = value
        .as_table()
        .ok_or_else(|| anyhow!("{} 的 {field} 必须是表", path.display()))?;
    for key in table.keys() {
        if !matches!(
            key.as_str(),
            "executable_args" | "shared_library_args" | "static_library_args"
        ) {
            bail!(
                "{} 的 {field} 里未知字段 {key}（只允许 executable_args / shared_library_args / static_library_args）",
                path.display()
            );
        }
    }
    let parse_args = |key: &str, target: &mut Option<String>| -> Result<()> {
        if let Some(value) = table.get(key) {
            let text = value
                .as_str()
                .ok_or_else(|| anyhow!("{} 的 {field}.{key} 必须是字符串", path.display()))?;
            let normalized = crate::strip::normalize_gnu_args(
                text,
                &format!("{} 的 {field}.{key}", path.display()),
            )?;
            *target = Some(normalized);
        }
        Ok(())
    };
    let mut out = GnuStripParamsDeclaration::default();
    parse_args("executable_args", &mut out.executable_args)?;
    parse_args("shared_library_args", &mut out.shared_library_args)?;
    parse_args("static_library_args", &mut out.static_library_args)?;
    if out.executable_args.is_none()
        && out.shared_library_args.is_none()
        && out.static_library_args.is_none()
    {
        bail!(
            "{} 的 {field} 不能为空（至少声明 executable_args / shared_library_args / static_library_args 之一）",
            path.display()
        );
    }
    Ok(out)
}

fn parse_features(value: toml::Value, path: &Path) -> Result<Vec<String>> {
    let list = value
        .as_array()
        .ok_or_else(|| anyhow!("{} 的 features 必须是数组", path.display()))?;
    let mut out: Vec<String> = Vec::new();
    for item in list {
        let name = item
            .as_str()
            .ok_or_else(|| anyhow!("{} 的 features 里必须是字符串", path.display()))?;
        if name.is_empty() {
            bail!("{} 的 features 里有空名字", path.display());
        }
        if out.iter().any(|item| item == name) {
            bail!("{} 的 features 重复: {name}", path.display());
        }
        out.push(name.to_owned());
    }
    Ok(out)
}

/// 一层里所有版本线声明解析结果：原来的字符串形式保持原样，pin 单独存。
#[derive(Debug, Default)]
struct ParsedLines {
    lines: BTreeMap<String, String>,
    pins: BTreeMap<String, String>,
}

/// 一条版本线声明：`"2.1"` 或 `{ version = "2.1", pin = "2.1-20261107" }`。
struct LineDecl {
    line: String,
    pin: Option<String>,
}

fn parse_line_decl(value: toml::Value, path: &Path, label: &str) -> Result<LineDecl> {
    match value {
        toml::Value::String(text) => Ok(LineDecl {
            line: text,
            pin: None,
        }),
        toml::Value::Table(table) => {
            for key in table.keys() {
                if key != "version" && key != "pin" {
                    bail!(
                        "{} 的 {label} 只支持 version、pin（未知字段 {key}）",
                        path.display()
                    );
                }
            }
            let version = table.get("version").ok_or_else(|| {
                anyhow!(
                    "{} 的 {label} 缺少 version（pin 必须和 version 一起写）",
                    path.display()
                )
            })?;
            let version = version.as_str().ok_or_else(|| {
                anyhow!("{} 的 {label}.version 必须是版本线字符串", path.display())
            })?;
            if version.is_empty() {
                bail!("{} 的 {label}.version 不能为空", path.display());
            }
            let pin = match table.get("pin") {
                None => None,
                Some(value) => {
                    let pin = value.as_str().ok_or_else(|| {
                        anyhow!("{} 的 {label}.pin 必须是版本字符串", path.display())
                    })?;
                    if pin.is_empty() {
                        bail!("{} 的 {label}.pin 不能为空", path.display());
                    }
                    Some(pin.to_owned())
                }
            };
            Ok(LineDecl {
                line: version.to_owned(),
                pin,
            })
        }
        _ => bail!(
            "{} 的 {label} 必须是版本线字符串或 {{ version = \"...\", pin = \"...\" }} 表",
            path.display()
        ),
    }
}

fn parse_dep_lines(value: toml::Value, path: &Path, label: &str) -> Result<ParsedLines> {
    let table = value.as_table().ok_or_else(|| {
        anyhow!(
            "{} 的 {label} 必须是「依赖库名 -> 版本线字符串或 {{ version, pin }}」表",
            path.display()
        )
    })?;
    let mut out = ParsedLines::default();
    for (slot, value) in table {
        if slot.is_empty() {
            bail!("{} 的 {label} 里有空名字", path.display());
        }
        let decl = parse_line_decl(value.clone(), path, &format!("{label}.{slot}"))?;
        out.lines.insert(slot.clone(), decl.line);
        if let Some(pin) = decl.pin {
            out.pins.insert(slot.clone(), pin);
        }
    }
    Ok(out)
}

/// `[dep_sources]`：依赖槽 -> managed / bundled / system。
fn parse_dep_sources(value: toml::Value, path: &Path) -> Result<BTreeMap<String, String>> {
    let table = value
        .as_table()
        .ok_or_else(|| anyhow!("{} 的 [dep_sources] 必须是表", path.display()))?;
    let mut out = BTreeMap::new();
    for (slot, value) in table {
        if slot.is_empty() {
            bail!("{} 的 [dep_sources] 里有空名字", path.display());
        }
        let source = value
            .as_str()
            .ok_or_else(|| anyhow!("{} 的 [dep_sources] 里 {slot} 必须是字符串", path.display()))?;
        if DepSource::parse(source).is_none() {
            bail!(
                "{} 的 [dep_sources] 里 {slot}={source} 不合法，                 只能是 managed / bundled / system",
                path.display()
            );
        }
        out.insert(slot.clone(), source.to_owned());
    }
    Ok(out)
}

/// 解析 Options 里的集合表达式；空数组是显式空集合。
fn parse_bundle_features(
    value: toml::Value,
    path: &Path,
    label: &str,
) -> Result<crate::spec::FeatureExpr> {
    let list = value
        .as_array()
        .ok_or_else(|| anyhow!("{} 的 {label}.features 必须是数组", path.display()))?;
    if list.is_empty() {
        bail!(
            "{} 的 {label}.features = [] 不再表示清空；清空写 [\"-*\"]，不改默认就删掉这一行",
            path.display()
        );
    }
    let mut items = Vec::new();
    for item in list {
        let name = item
            .as_str()
            .ok_or_else(|| anyhow!("{} 的 {label}.features 里必须是字符串", path.display()))?;
        if name.trim().is_empty() {
            bail!("{} 的 {label}.features 里有空名字", path.display());
        }
        if items.iter().any(|other: &String| other == name) {
            bail!("{} 的 {label}.features 重复: {name}", path.display());
        }
        items.push(name.to_owned());
    }
    crate::spec::FeatureExpr::parse(&items)
        .map_err(|err| anyhow!("{} 的 {label}.features 不合法：{err}", path.display()))
}

fn parse_component_options_table(
    value: toml::Value,
    path: &Path,
    layer: BundleLayer,
    prefix: &str,
    container: &str,
) -> Result<Vec<ScopedComponentBlock>> {
    let table_prefix = if container.is_empty() {
        prefix.to_owned()
    } else {
        format!("{container}.{prefix}")
    };
    let table = value
        .as_table()
        .ok_or_else(|| anyhow!("{} 的 [{table_prefix}] 必须是表", path.display()))?;
    let mut out = Vec::new();
    for (component, scopes) in table {
        if component.is_empty() {
            bail!("{} 的 [{table_prefix}] 里有空组件名", path.display());
        }
        let scopes = scopes.as_table().ok_or_else(|| {
            anyhow!(
                "{} 的 [{table_prefix}.{component}] 必须是「作用域 -> Options」表",
                path.display()
            )
        })?;
        for (scope, body) in scopes {
            if scope.trim().is_empty() {
                bail!(
                    "{} 的 [{table_prefix}.{component}] 里有空作用域",
                    path.display()
                );
            }
            let table = body.as_table().ok_or_else(|| {
                anyhow!(
                    "{} 的 [{table_prefix}.{component}.\"{scope}\"] 必须是表",
                    path.display()
                )
            })?;
            let label = format!("{table_prefix}.{component}.\"{scope}\"");
            let mut options = ComponentOptions::default();
            for (key, value) in table {
                match key.as_str() {
                    "features" => {
                        options.features =
                            Some(parse_bundle_features(value.clone(), path, &label)?);
                    }
                    "mode" => {
                        let mode = value.as_str().ok_or_else(|| {
                            anyhow!("{} 的 [{label}].mode 必须是字符串", path.display())
                        })?;
                        if mode.trim().is_empty() {
                            bail!("{} 的 [{label}].mode 不能为空", path.display());
                        }
                        options.mode = Some(mode.to_owned());
                    }
                    "deps" => {
                        let deps = value.as_table().ok_or_else(|| {
                            anyhow!("{} 的 [{label}].deps 必须是表", path.display())
                        })?;
                        let mut map = BTreeMap::new();
                        for (slot, value) in deps {
                            if slot.is_empty() {
                                bail!("{} 的 [{label}].deps 里有空依赖槽名", path.display());
                            }
                            let list = value.as_array().ok_or_else(|| {
                                anyhow!(
                                    "{} 的 [{label}].deps.{slot} 必须是 feature 名数组",
                                    path.display()
                                )
                            })?;
                            let mut features = Vec::new();
                            for item in list {
                                let name = item.as_str().ok_or_else(|| {
                                    anyhow!(
                                        "{} 的 [{label}].deps.{slot} 里必须是字符串",
                                        path.display()
                                    )
                                })?;
                                if name.is_empty()
                                    || name.starts_with('-')
                                    || name == "..."
                                    || name == "[]"
                                {
                                    bail!(
                                        "{} 的 [{label}].deps.{slot} 里只接受 feature 名，不支持表达式 {name:?}",
                                        path.display()
                                    );
                                }
                                if features.iter().any(|other| other == name) {
                                    bail!(
                                        "{} 的 [{label}].deps.{slot} 重复: {name}",
                                        path.display()
                                    );
                                }
                                features.push(name.to_owned());
                            }
                            map.insert(slot.clone(), features);
                        }
                        options.deps = Some(map);
                    }
                    "component_deps" => {
                        let deps = value.as_table().ok_or_else(|| {
                            anyhow!("{} 的 [{label}].component_deps 必须是表", path.display())
                        })?;
                        let mut map = BTreeMap::new();
                        for (component, value) in deps {
                            if component.is_empty() {
                                bail!(
                                    "{} 的 [{label}].component_deps 里有空组件名",
                                    path.display()
                                );
                            }
                            let list = value.as_array().ok_or_else(|| {
                                anyhow!(
                                    "{} 的 [{label}].component_deps.{component} 必须是 feature 名数组",
                                    path.display()
                                )
                            })?;
                            let mut features = Vec::new();
                            for item in list {
                                let name = item.as_str().ok_or_else(|| {
                                    anyhow!(
                                        "{} 的 [{label}].component_deps.{component} 里必须是字符串",
                                        path.display()
                                    )
                                })?;
                                if name.is_empty()
                                    || name.starts_with('-')
                                    || name == "..."
                                    || name == "[]"
                                {
                                    bail!(
                                        "{} 的 [{label}].component_deps.{component} 里只接受 feature 名，不支持表达式 {name:?}",
                                        path.display()
                                    );
                                }
                                if features.iter().any(|other| other == name) {
                                    bail!(
                                        "{} 的 [{label}].component_deps.{component} 重复: {name}",
                                        path.display()
                                    );
                                }
                                features.push(name.to_owned());
                            }
                            map.insert(component.clone(), features);
                        }
                        options.component_deps = Some(map);
                    }
                    other => bail!(
                        "{} 的 [{label}] 里未知字段 {other}（允许：features、mode、deps、component_deps）",
                        path.display()
                    ),
                }
            }
            out.push(ScopedComponentBlock {
                key: ComponentOptionKey {
                    component: component.clone(),
                    scope: scope.clone(),
                },
                options,
                origin: OptionOrigin {
                    layer,
                    source_file: path.to_path_buf(),
                    table: label,
                },
            });
        }
    }
    Ok(out)
}

fn parse_dep_options_table(
    value: toml::Value,
    path: &Path,
    layer: BundleLayer,
    prefix: &str,
    container: &str,
) -> Result<Vec<ScopedDepBlock>> {
    let table_prefix = if container.is_empty() {
        prefix.to_owned()
    } else {
        format!("{container}.{prefix}")
    };
    let table = value
        .as_table()
        .ok_or_else(|| anyhow!("{} 的 [{table_prefix}] 必须是表", path.display()))?;
    let mut out = Vec::new();
    let mut seen: BTreeSet<DepOptionKey> = BTreeSet::new();
    for (slot, scopes) in table {
        if slot.is_empty() {
            bail!("{} 的 [{table_prefix}] 里有空依赖槽名", path.display());
        }
        let scopes = scopes.as_table().ok_or_else(|| {
            anyhow!(
                "{} 的 [{table_prefix}.{slot}] 必须是「作用域 -> Options」表",
                path.display()
            )
        })?;
        for (scope, body) in scopes {
            let (package, line) =
                parse_dep_scope(slot, scope).map_err(|err| anyhow!("{}: {err}", path.display()))?;
            let table = body.as_table().ok_or_else(|| {
                anyhow!(
                    "{} 的 [{table_prefix}.{slot}.\"{scope}\"] 必须是表",
                    path.display()
                )
            })?;
            let label = format!("{table_prefix}.{slot}.\"{scope}\"");
            let mut options = DepOptions::default();
            for (key, value) in table {
                match key.as_str() {
                    "features" => {
                        options.features =
                            Some(parse_bundle_features(value.clone(), path, &label)?);
                    }
                    "variant" => {
                        let variant = value.as_str().ok_or_else(|| {
                            anyhow!("{} 的 [{label}].variant 必须是字符串", path.display())
                        })?;
                        if !matches!(variant, "shared" | "static") {
                            bail!(
                                "{} 的 [{label}].variant={variant} 不合法，只能是 shared / static",
                                path.display()
                            );
                        }
                        options.variant = Some(variant.to_owned());
                    }
                    other => bail!(
                        "{} 的 [{label}] 里未知字段 {other}（允许：features、variant）",
                        path.display()
                    ),
                }
            }
            let key = DepOptionKey {
                slot: slot.clone(),
                package,
                line,
            };
            if !seen.insert(key.clone()) {
                bail!(
                    "{} 的 [{table_prefix}.{slot}] 里重复声明了同一作用域 {}@{}",
                    path.display(),
                    key.package,
                    key.line
                );
            }
            out.push(ScopedDepBlock {
                key,
                options,
                origin: OptionOrigin {
                    layer,
                    source_file: path.to_path_buf(),
                    table: label,
                },
            });
        }
    }
    Ok(out)
}

fn parse_default_components(
    value: toml::Value,
    path: &Path,
    label: &str,
) -> Result<BTreeSet<String>> {
    let table = value
        .as_table()
        .ok_or_else(|| anyhow!("{} 的 [{label}] 必须是表", path.display()))?;
    let mut out = BTreeSet::new();
    for (name, value) in table {
        if name.is_empty() {
            bail!("{} 的 [{label}] 里有空名字", path.display());
        }
        let body = value.as_table().ok_or_else(|| {
            anyhow!(
                "{} 的 [{label}].{name} 必须是空表 {{}}；Options 请写在 [component_options]",
                path.display()
            )
        })?;
        if !body.is_empty() {
            let keys: Vec<&str> = body.keys().map(String::as_str).collect();
            bail!(
                "{} 的 [{label}].{name} 只保留默认安装集合，不支持内联字段 {}；\
                 请把 Options 移到 [component_options.<组件>.\"<作用域>\"]",
                path.display(),
                keys.join("、")
            );
        }
        out.insert(name.clone());
    }
    Ok(out)
}

/// 全局层的 `[toolchain]`：Linker 偏好和有序回退。
#[derive(Debug, Default)]
struct ParsedToolchain {
    linker: Option<String>,
    linker_fallback: Vec<String>,
    compiler: Option<String>,
    compiler_fallback: Vec<String>,
    lto: Option<bool>,
}

fn parse_toolchain(value: toml::Value, path: &Path) -> Result<ParsedToolchain> {
    let table = value
        .as_table()
        .ok_or_else(|| anyhow!("{} 的 [toolchain] 必须是表", path.display()))?;
    let mut linker: Option<String> = None;
    let mut fallback: Vec<String> = Vec::new();
    let mut compiler: Option<String> = None;
    let mut compiler_fallback: Vec<String> = Vec::new();
    let mut lto: Option<bool> = None;
    for (key, value) in table {
        match key.as_str() {
            "linker" => {
                let text = value.as_str().ok_or_else(|| {
                    anyhow!("{} 的 toolchain.linker 必须是字符串", path.display())
                })?;
                if text.is_empty() {
                    bail!(
                        "{} 的 toolchain.linker 不能为空；要跟随系统默认写 system",
                        path.display()
                    );
                }
                linker = Some(text.to_owned());
            }
            "linker_fallback" => {
                let list = value.as_array().ok_or_else(|| {
                    anyhow!("{} 的 toolchain.linker_fallback 必须是数组", path.display())
                })?;
                for item in list {
                    let text = item.as_str().ok_or_else(|| {
                        anyhow!(
                            "{} 的 toolchain.linker_fallback 里必须是字符串",
                            path.display()
                        )
                    })?;
                    if text.is_empty() {
                        bail!("{} 的 toolchain.linker_fallback 里有空值", path.display());
                    }
                    if fallback.iter().any(|other| other == text) {
                        bail!(
                            "{} 的 toolchain.linker_fallback 重复指定了 {text}",
                            path.display()
                        );
                    }
                    fallback.push(text.to_owned());
                }
            }
            "compiler" => {
                let text = value.as_str().ok_or_else(|| {
                    anyhow!("{} 的 toolchain.compiler 必须是字符串", path.display())
                })?;
                let text = text.trim();
                if text.is_empty() {
                    bail!("{} 的 toolchain.compiler 不能为空", path.display());
                }
                compiler = Some(text.to_owned());
            }
            "compiler_fallback" => {
                let list = value.as_array().ok_or_else(|| {
                    anyhow!(
                        "{} 的 toolchain.compiler_fallback 必须是数组",
                        path.display()
                    )
                })?;
                for item in list {
                    let text = item.as_str().ok_or_else(|| {
                        anyhow!(
                            "{} 的 toolchain.compiler_fallback 里必须是字符串",
                            path.display()
                        )
                    })?;
                    let text = text.trim();
                    if text.is_empty() {
                        bail!("{} 的 toolchain.compiler_fallback 里有空值", path.display());
                    }
                    if compiler_fallback.iter().any(|other| other == text) {
                        bail!(
                            "{} 的 toolchain.compiler_fallback 重复指定了 {text}",
                            path.display()
                        );
                    }
                    compiler_fallback.push(text.to_owned());
                }
            }
            "lto" => {
                lto = Some(parse_lto_declaration(value, path, "[toolchain.lto]")?);
            }
            other => bail!(
                "{} 的 toolchain.{other} 不是允许的字段（允许：linker、linker_fallback、compiler、compiler_fallback、lto）",
                path.display()
            ),
        }
    }

    if !compiler_fallback.is_empty() {
        let Some(first) = &compiler else {
            bail!(
                "{} 写了 toolchain.compiler_fallback，但没有 toolchain.compiler",
                path.display()
            );
        };
        if compiler_fallback.iter().any(|item| item == first) {
            bail!(
                "{} 的 toolchain.compiler_fallback 重复了首选 {first}",
                path.display()
            );
        }
    }
    if !fallback.is_empty() {
        let Some(first) = &linker else {
            bail!(
                "{} 写了 toolchain.linker_fallback，但没有 toolchain.linker",
                path.display()
            );
        };
        if first == "system" {
            bail!(
                "{} 的 toolchain.linker=system 时不允许写 linker_fallback",
                path.display()
            );
        }
        if fallback.iter().any(|item| item == first) {
            bail!(
                "{} 的 toolchain.linker_fallback 重复了首选 {first}",
                path.display()
            );
        }
        for (index, item) in fallback.iter().enumerate() {
            if item == "system" && index + 1 != fallback.len() {
                bail!(
                    "{} 的 toolchain.linker_fallback 里 system 只能放在最后一项",
                    path.display()
                );
            }
        }
    }
    Ok(ParsedToolchain {
        linker,
        linker_fallback: fallback,
        compiler,
        compiler_fallback,
        lto,
    })
}

/// 诊断用的 target 表名：cfg 表达式用单引号，triple 用双引号。
fn target_table_name(expr: &str) -> String {
    if expr.starts_with("cfg(") {
        format!("[target.'{expr}']")
    } else {
        format!("[target.\"{expr}\"]")
    }
}

/// 解析并静态校验 `[target...]`：先完成全部表的语法、cfg 白名单和子字段检查，
/// 命中与否留到合并阶段，非当前平台的表同样要报配置错误。
fn parse_target(
    value: toml::Value,
    path: &Path,
    ctx: &PlatformContext,
    layer: BundleLayer,
    product: Option<&str>,
) -> Result<Vec<TargetTable>> {
    let table = value
        .as_table()
        .ok_or_else(|| anyhow!("{} 的 [target] 必须是表", path.display()))?;

    let mut fields: Vec<String> = vec!["deps".to_owned(), "dep_options".to_owned()];
    if layer != BundleLayer::Global {
        fields.push("default_components".to_owned());
        fields.push("component_options".to_owned());
        for section in crate::domain::target_section_fields(product.unwrap_or_default()) {
            fields.push((*section).to_owned());
        }
    }

    let mut out: Vec<TargetTable> = Vec::new();
    for (expr, body) in table {
        let name = target_table_name(expr);
        let decl = PlatformDecl::new(path.display().to_string(), "target", expr.clone())
            .table(name.clone());
        let platform = ctx.parse(&decl, Scope::Bundle)?;
        let body = body
            .as_table()
            .ok_or_else(|| anyhow!("{} 的 {name} 必须是表", path.display()))?;
        for key in body.keys() {
            match key.as_str() {
                "dep_features" => bail!(
                    "{} 的 {name} 的 [dep_features] 已被 [dep_options.<槽>.\"<包@线>\"] 取代",
                    path.display()
                ),
                "dep_variants" => bail!(
                    "{} 的 {name} 的 [dep_variants] 已被 [dep_options.<槽>.\"<包@线>\"] 的 variant 取代",
                    path.display()
                ),
                "component_presets" => bail!(
                    "{} 的 {name} 的 [component_presets] 已被 [component_options.<组件>.\"<作用域>\"] 取代",
                    path.display()
                ),
                _ => {}
            }
            if !fields.iter().any(|field| field == key) {
                bail!(
                    "{} 的 {name} 里未知字段 {key}（允许：{}）",
                    path.display(),
                    fields.join("、")
                );
            }
        }

        let mut parsed = TargetTable {
            expr: expr.clone(),
            table: name.clone(),
            decl,
            platform,
            deps: BTreeMap::new(),
            dep_pins: BTreeMap::new(),
            dep_options: Vec::new(),
            component_options: Vec::new(),
            default_components: BTreeSet::new(),
            domain: BTreeMap::new(),
        };
        for (key, body) in body {
            if key == "deps" {
                let label = format!("{name} 的 [deps]");
                let parsed_deps = parse_dep_lines(body.clone(), path, &label)?;
                parsed.deps = parsed_deps.lines;
                parsed.dep_pins = parsed_deps.pins;
            } else if key == "dep_options" {
                let container = name.trim_start_matches('[').trim_end_matches(']');
                parsed.dep_options =
                    parse_dep_options_table(body.clone(), path, layer, "dep_options", container)?;
            } else if key == "component_options" {
                let container = name.trim_start_matches('[').trim_end_matches(']');
                parsed.component_options = parse_component_options_table(
                    body.clone(),
                    path,
                    layer,
                    "component_options",
                    container,
                )?;
            } else if key == "default_components" {
                parsed.default_components =
                    parse_default_components(body.clone(), path, "default_components")?;
            } else if key == "dep_features" {
                bail!(
                    "{} 的 {name} 的 [dep_features] 已被 [dep_options.<槽>.\"<包@线>\"] 取代",
                    path.display()
                );
            } else {
                // domain 段覆盖只开放 `<段>.default`。
                let section = body
                    .as_table()
                    .ok_or_else(|| anyhow!("{} 的 {name} 的 [{key}] 必须是表", path.display()))?;
                let mut default = None;
                for (sub, value) in section {
                    if sub != "default" {
                        bail!(
                            "{} 的 {name} 的 [{key}] 只支持 default；未知键 {sub}",
                            path.display()
                        );
                    }
                    default = Some(value.clone());
                }
                let default = default.ok_or_else(|| {
                    anyhow!("{} 的 {name} 的 [{key}] 缺少 default", path.display())
                })?;
                validate_domain_default(&default, path, &name, key)?;
                parsed
                    .domain
                    .insert(key.clone(), toml::Value::Table(section.clone()));
            }
        }
        out.push(parsed);
    }
    out.sort_by(|a, b| a.expr.cmp(&b.expr));
    Ok(out)
}

/// target 里的 `<段>.default`：非空字符串或非空字符串数组。
fn validate_domain_default(
    value: &toml::Value,
    path: &Path,
    table: &str,
    section: &str,
) -> Result<()> {
    match value {
        toml::Value::String(text) if !text.is_empty() => Ok(()),
        toml::Value::Array(items) => {
            let mut seen: BTreeSet<&str> = BTreeSet::new();
            for item in items {
                let Some(text) = item.as_str() else {
                    bail!(
                        "{} 的 {table} 的 [{section}].default 必须是非空字符串数组",
                        path.display()
                    );
                };
                if text.is_empty() {
                    bail!(
                        "{} 的 {table} 的 [{section}].default 里有空名字",
                        path.display()
                    );
                }
                if !seen.insert(text) {
                    bail!(
                        "{} 的 {table} 的 [{section}].default 重复: {text}",
                        path.display()
                    );
                }
            }
            Ok(())
        }
        _ => bail!(
            "{} 的 {table} 的 [{section}].default 必须是非空字符串或非空字符串数组",
            path.display()
        ),
    }
}

// ---------------------------------------------------------------------------
// 合并
// ---------------------------------------------------------------------------

/// 一个层内所有命中平台表合并后的覆盖值；同层冲突在这里报错。
#[derive(Debug, Default)]
struct TargetValues {
    deps: BTreeMap<String, String>,
    dep_pins: BTreeMap<String, String>,
    dep_options: Vec<ScopedDepBlock>,
    component_options: Vec<ScopedComponentBlock>,
    default_components: BTreeSet<String>,
    domain: BTreeMap<String, toml::Value>,
}

/// 合并同一层内命中的平台表：标量冲突报错，集合与列表按表顺序叠加。
///
/// 基础值与平台值之间是「平台值覆盖基础值」，不报冲突；冲突只发生在
/// 同一层的多个命中平台表之间，跨层永不冲突。
fn merge_targets(
    targets: &[TargetTable],
    ctx: &PlatformContext,
    _layer: BundleLayer,
    file: &Path,
) -> Result<TargetValues> {
    let mut out = TargetValues::default();
    let mut seen_deps: BTreeMap<String, (String, Option<String>, String)> = BTreeMap::new();
    let mut seen_modes: BTreeMap<ComponentOptionKey, (String, String)> = BTreeMap::new();
    let mut seen_variants: BTreeMap<DepOptionKey, (String, String)> = BTreeMap::new();
    let mut seen_domain: BTreeMap<String, (toml::Value, String)> = BTreeMap::new();

    for table in targets {
        if !ctx.matches(&table.platform, &table.decl)? {
            continue;
        }
        let expr = table.expr.as_str();

        for (slot, line) in &table.deps {
            let pin = table.dep_pins.get(slot).cloned();
            if let Some((prev_line, prev_pin, prev_expr)) = seen_deps.get(slot)
                && (prev_line != line || prev_pin != &pin)
            {
                if prev_line != line {
                    bail!(conflict(
                        file,
                        &format!("deps.{slot}"),
                        prev_line,
                        prev_expr,
                        line,
                        expr
                    ));
                }
                let prev_pin = prev_pin.as_deref().unwrap_or("无 pin");
                let pin_text = pin.as_deref().unwrap_or("无 pin");
                bail!(conflict(
                    file,
                    &format!("deps.{slot}.pin"),
                    prev_pin,
                    prev_expr,
                    pin_text,
                    expr
                ));
            }
            seen_deps.insert(slot.clone(), (line.clone(), pin.clone(), expr.to_owned()));
            out.deps.insert(slot.clone(), line.clone());
            match pin {
                Some(pin) => {
                    out.dep_pins.insert(slot.clone(), pin);
                }
                None => {
                    out.dep_pins.remove(slot);
                }
            }
        }

        for block in &table.component_options {
            if let Some(mode) = &block.options.mode {
                if let Some((prev, prev_expr)) = seen_modes.get(&block.key)
                    && prev != mode
                {
                    bail!(conflict(
                        file,
                        &format!(
                            "component_options.{}.\"{}\".mode",
                            block.key.component, block.key.scope
                        ),
                        prev,
                        prev_expr,
                        mode,
                        expr
                    ));
                }
                seen_modes.insert(block.key.clone(), (mode.clone(), expr.to_owned()));
            }
            out.component_options.push(block.clone());
        }

        for block in &table.dep_options {
            if let Some(variant) = &block.options.variant {
                if let Some((prev, prev_expr)) = seen_variants.get(&block.key)
                    && prev != variant
                {
                    bail!(conflict(
                        file,
                        &format!(
                            "dep_options.{}.\"{}@{}\".variant",
                            block.key.slot, block.key.package, block.key.line
                        ),
                        prev,
                        prev_expr,
                        variant,
                        expr
                    ));
                }
                seen_variants.insert(block.key.clone(), (variant.clone(), expr.to_owned()));
            }
            out.dep_options.push(block.clone());
        }

        for name in &table.default_components {
            out.default_components.insert(name.clone());
        }

        for (section, body) in &table.domain {
            let Some(section_body) = body.as_table() else {
                continue;
            };
            for (key, value) in section_body {
                let field = format!("{section}.{key}");
                if let Some((prev, prev_expr)) = seen_domain.get(&field)
                    && prev != value
                {
                    bail!(conflict(file, &field, prev, prev_expr, value, expr));
                }
                seen_domain.insert(field, (value.clone(), expr.to_owned()));
                let slot = out
                    .domain
                    .entry(section.clone())
                    .or_insert_with(|| toml::Value::Table(toml::Table::new()));
                if let toml::Value::Table(table) = slot {
                    table.insert(key.clone(), value.clone());
                }
            }
        }
    }
    Ok(out)
}

fn conflict<A: std::fmt::Display, B: std::fmt::Display>(
    file: &Path,
    field: &str,
    a: A,
    a_expr: &str,
    b: B,
    b_expr: &str,
) -> String {
    format!(
        "{} 的多个 [target...] 冲突：{field} 同时给出 {a}（{a_expr}）和 {b}（{b_expr}）",
        file.display()
    )
}

/// 三层逐步合并出的中间结果。
#[derive(Debug, Default)]
struct Merged {
    product: String,
    component_lines: BTreeMap<String, String>,
    component_pins: BTreeMap<String, String>,
    features: Vec<String>,
    feature_source: BTreeMap<String, Sourced>,
    dep_lines: BTreeMap<String, String>,
    dep_pins: BTreeMap<String, String>,
    dep_line_source: BTreeMap<String, Sourced>,
    dep_sources: BTreeMap<String, String>,
    default_components: BTreeSet<String>,
    component_options: BTreeMap<ComponentOptionKey, ResolvedComponentOptions>,
    dep_options: BTreeMap<DepOptionKey, ResolvedDepOptions>,
    domain: BTreeMap<String, toml::Value>,
    linker: Option<String>,
    linker_fallback: Vec<String>,
    compiler: Option<String>,
    compiler_fallback: Vec<String>,
    build_environment_lto: bool,
    build_environment_lto_origin: Option<String>,
    product_lto: bool,
    product_lto_origin: Option<String>,
    sources: BTreeMap<String, Sourced>,
    build_environment_strip: StripConfig,
    product_strip: StripConfig,
}

impl Merged {
    fn set_dep(
        &mut self,
        slot: &str,
        line: &str,
        pin: Option<&str>,
        layer: BundleLayer,
        file: &Path,
    ) {
        self.dep_lines.insert(slot.to_owned(), line.to_owned());
        match pin {
            Some(pin) => {
                self.dep_pins.insert(slot.to_owned(), pin.to_owned());
            }
            None => {
                self.dep_pins.remove(slot);
            }
        }
        self.dep_line_source.insert(
            slot.to_owned(),
            Sourced {
                source: layer,
                source_file: file.to_path_buf(),
            },
        );
    }

    fn set_component(&mut self, name: &str, line: &str, pin: Option<&str>) {
        self.component_lines
            .insert(name.to_owned(), line.to_owned());
        match pin {
            Some(pin) => {
                self.component_pins.insert(name.to_owned(), pin.to_owned());
            }
            None => {
                self.component_pins.remove(name);
            }
        }
    }

    fn mark(&mut self, key: &str, layer: BundleLayer, file: &Path) {
        self.sources.insert(
            key.to_owned(),
            Sourced {
                source: layer,
                source_file: file.to_path_buf(),
            },
        );
    }

    fn apply_component_block(&mut self, block: &ScopedComponentBlock) {
        let entry = self.component_options.entry(block.key.clone()).or_default();
        apply_component_options(entry, &block.options, &block.origin);
    }

    fn apply_dep_block(&mut self, block: &ScopedDepBlock) {
        let entry = self.dep_options.entry(block.key.clone()).or_default();
        apply_dep_options(entry, &block.options, &block.origin);
    }

    fn apply_default_names(
        &mut self,
        names: impl IntoIterator<Item = String>,
        layer: BundleLayer,
        file: &Path,
    ) {
        for name in names {
            self.default_components.insert(name.clone());
            self.mark(&format!("default_components.{name}"), layer, file);
        }
    }

    /// 合并顺序第 1、2 步：全局基础配置 + 全局命中的平台覆盖。
    fn apply_global(&mut self, layer: &GlobalBundle, ctx: &PlatformContext) -> Result<()> {
        let file = &layer.source_file;
        let platform_strip = match &layer.build_environment_strip {
            Some(decl) => apply_strip_declaration(&StripConfig::default(), decl),
            None => StripConfig::default(),
        };
        self.build_environment_strip = platform_strip.clone();
        self.product_strip = platform_strip;
        if let Some(linker) = &layer.linker {
            self.linker = Some(linker.clone());
            self.mark("toolchain.linker", BundleLayer::Global, file);
        }
        if !layer.linker_fallback.is_empty() {
            self.linker_fallback = layer.linker_fallback.clone();
            self.mark("toolchain.linker_fallback", BundleLayer::Global, file);
        }
        if let Some(compiler) = &layer.compiler {
            self.compiler = Some(compiler.clone());
            self.mark("toolchain.compiler", BundleLayer::Global, file);
        }
        if !layer.compiler_fallback.is_empty() {
            self.compiler_fallback = layer.compiler_fallback.clone();
            self.mark("toolchain.compiler_fallback", BundleLayer::Global, file);
        }
        if let Some(enabled) = layer.lto {
            self.build_environment_lto = enabled;
            self.build_environment_lto_origin = Some("platform_bundle".to_owned());
            self.mark("toolchain.lto.enabled", BundleLayer::Global, file);
        }
        for (slot, line) in &layer.deps {
            self.set_dep(
                slot,
                line,
                layer.dep_pins.get(slot).map(String::as_str),
                BundleLayer::Global,
                file,
            );
        }
        for (slot, source) in &layer.dep_sources {
            self.dep_sources.insert(slot.clone(), source.clone());
        }
        for block in &layer.dep_options {
            self.apply_dep_block(block);
        }

        let values = merge_targets(&layer.target, ctx, BundleLayer::Global, file)?;
        for (slot, line) in &values.deps {
            self.set_dep(
                slot,
                line,
                values.dep_pins.get(slot).map(String::as_str),
                BundleLayer::Global,
                file,
            );
        }
        for block in &values.dep_options {
            self.apply_dep_block(block);
        }
        Ok(())
    }

    /// 合并顺序第 3~6 步中的某一层：先基础值，再本层命中的平台覆盖。
    fn apply_layer(
        &mut self,
        layer: &ProductBundle,
        ctx: &PlatformContext,
        which: BundleLayer,
    ) -> Result<()> {
        let file = &layer.source_file;
        if let Some(decl) = &layer.product_build_strip {
            self.product_strip = apply_strip_declaration(&self.product_strip, decl);
        }
        if let Some(enabled) = layer.product_build_lto {
            self.product_lto = enabled;
            self.product_lto_origin = Some("product_bundle".to_owned());
            self.mark("product_build.lto.enabled", which, file);
        }
        self.product = layer.product.clone();

        for (name, line) in &layer.component_lines {
            self.set_component(
                name,
                line,
                layer.component_pins.get(name).map(String::as_str),
            );
        }
        for feature in &layer.features {
            if !self.features.iter().any(|other| other == feature) {
                self.features.push(feature.clone());
            }
            self.feature_source.insert(
                feature.clone(),
                Sourced {
                    source: which,
                    source_file: file.clone(),
                },
            );
        }
        for (slot, line) in &layer.deps {
            self.set_dep(
                slot,
                line,
                layer.dep_pins.get(slot).map(String::as_str),
                which,
                file,
            );
        }
        for (slot, source) in &layer.dep_sources {
            self.dep_sources.insert(slot.clone(), source.clone());
        }
        for block in &layer.component_options {
            self.apply_component_block(block);
        }
        for block in &layer.dep_options {
            self.apply_dep_block(block);
        }
        self.apply_default_names(layer.default_components.iter().cloned(), which, file);
        for section in layer.domain.keys() {
            self.mark(&format!("domain.{section}"), which, file);
        }
        for (section, body) in &layer.domain {
            merge_domain(&mut self.domain, section, body);
        }

        let values = merge_targets(&layer.target, ctx, which, file)?;
        for (slot, line) in &values.deps {
            self.set_dep(
                slot,
                line,
                values.dep_pins.get(slot).map(String::as_str),
                which,
                file,
            );
        }
        for block in &values.component_options {
            self.apply_component_block(block);
        }
        for block in &values.dep_options {
            self.apply_dep_block(block);
        }
        self.apply_default_names(values.default_components, which, file);
        for (section, body) in &values.domain {
            self.mark(&format!("domain.{section}"), which, file);
            merge_domain(&mut self.domain, section, body);
        }
        Ok(())
    }

    /// 三层合并完成。
    fn finish(self) -> Result<EffectiveBundle> {
        Ok(Bundle {
            product: self.product,
            component_lines: self.component_lines,
            component_pins: self.component_pins,
            features: self.features,
            feature_source: self.feature_source,
            dep_lines: self.dep_lines,
            dep_pins: self.dep_pins,
            dep_line_source: self.dep_line_source,
            dep_sources: self.dep_sources,
            default_components: self.default_components,
            component_options: self.component_options,
            dep_options: self.dep_options,
            domain: self.domain,
            linker: self.linker,
            linker_fallback: self.linker_fallback,
            compiler: self.compiler,
            compiler_fallback: self.compiler_fallback,
            sources: self.sources,
            build_environment_lto: self.build_environment_lto,
            build_environment_lto_origin: self.build_environment_lto_origin,
            product_lto: self.product_lto,
            product_lto_origin: self.product_lto_origin,
            build_environment_strip: self.build_environment_strip,
            product_strip: self.product_strip,
        })
    }
}

fn merge_domain(into: &mut BTreeMap<String, toml::Value>, section: &str, body: &toml::Value) {
    let Some(new) = body.as_table() else {
        return;
    };
    let slot = into
        .entry(section.to_owned())
        .or_insert_with(|| toml::Value::Table(toml::Table::new()));
    if let toml::Value::Table(table) = slot {
        for (key, value) in new {
            table.insert(key.clone(), value.clone());
        }
    }
}

// ---------------------------------------------------------------------------
// key 合法性（需要全仓 RecipeMeta）
// ---------------------------------------------------------------------------

/// 声明了来源能力的消费边（`need(...)`）；bundled / system 的槽可以没有 dep recipe。
fn declared_source_slot(metas: &[RecipeMeta], name: &str) -> bool {
    metas
        .iter()
        .any(|meta| meta.need_sources.contains_key(name))
}

fn is_dep_package(metas: &[RecipeMeta], name: &str) -> bool {
    metas
        .iter()
        .any(|meta| meta.kind == Kind::Dep && meta.name == name)
}

fn validate_dep_option_block(block: &ScopedDepBlock, metas: &[RecipeMeta]) -> Result<()> {
    let key = &block.key;
    let origin = block.origin.label();
    if !crate::bind::slot_exists(metas, &key.slot) {
        bail!("{origin} 的依赖槽 {} 不存在", key.slot);
    }
    if key.package == key.slot {
        if !is_dep_package(metas, &key.package) {
            let hints: Vec<&str> = metas
                .iter()
                .filter(|meta| meta.kind == Kind::Dep)
                .filter(|meta| {
                    meta.provides
                        .values()
                        .any(|slots| slots.contains_key(&key.slot))
                })
                .map(|meta| meta.name.as_str())
                .collect();
            if !hints.is_empty() {
                bail!(
                    "{origin} 的槽 {} 没有同名依赖包；请写成 包@线（可用提供者：{}）",
                    key.slot,
                    hints.join(", ")
                );
            }
            bail!("{origin} 的依赖包 {} 不存在", key.package);
        }
        return Ok(());
    }
    let Some(meta) = metas
        .iter()
        .find(|meta| meta.kind == Kind::Dep && meta.name == key.package)
    else {
        bail!("{origin} 的 Provider 包 {} 不存在", key.package);
    };
    let provides = meta
        .provides
        .get(&key.line)
        .and_then(|slots| slots.get(&key.slot))
        .is_some();
    if !provides {
        bail!(
            "{origin} 的 Provider {}@{} 没有声明提供槽 {}",
            key.package,
            key.line,
            key.slot
        );
    }
    Ok(())
}

fn validate_component_option_block(
    block: &ScopedComponentBlock,
    _metas: &[RecipeMeta],
) -> Result<()> {
    let origin = block.origin.label();
    if block.key.component.trim().is_empty() {
        bail!("{origin} 缺少组件名");
    }
    if block.key.scope.trim().is_empty() {
        bail!("{origin} 缺少作用域");
    }
    Ok(())
}

/// 全局层：`[deps]` / `[dep_options]` 的 key 必须在全仓 Recipe 元数据里存在。
fn validate_global_keys(global: &GlobalBundle, metas: &[RecipeMeta]) -> Result<()> {
    let file = &global.source_file;
    for key in global.deps.keys() {
        if !crate::bind::slot_exists(metas, key) {
            bail!("{} 的 [deps] 里 {key} 不是依赖槽", file.display());
        }
    }
    for key in global.dep_sources.keys() {
        if !crate::bind::slot_exists(metas, key) && !declared_source_slot(metas, key) {
            bail!(
                "{} 的 [dep_sources] 里 {key} 没有 dep recipe，也没有消费边声明来源",
                file.display()
            );
        }
    }
    for block in &global.dep_options {
        validate_dep_option_block(block, metas)?;
    }
    for table in &global.target {
        for key in table.deps.keys() {
            if !crate::bind::slot_exists(metas, key) {
                bail!(
                    "{} {} 的 [deps] 里 {key} 不是依赖槽",
                    file.display(),
                    table.table
                );
            }
        }
        for block in &table.dep_options {
            validate_dep_option_block(block, metas)?;
        }
    }
    Ok(())
}

/// 产品 / 系列层：校验对象、依赖槽和作用域键。
/// `[deps]` 的槽校验沿用 `bind::resolve` 的现有报错。
fn validate_declared_keys(layer: &ProductBundle, metas: &[RecipeMeta]) -> Result<()> {
    let file = &layer.source_file;
    for slot in layer.deps.keys() {
        if !crate::bind::slot_exists(metas, slot) {
            bail!("{} 的 [deps] 里 {slot} 不是依赖槽", file.display());
        }
    }
    for table in &layer.target {
        for slot in table.deps.keys() {
            if !crate::bind::slot_exists(metas, slot) {
                bail!(
                    "{} 的 {} 的 [deps] 里 {slot} 不是依赖槽",
                    file.display(),
                    table.table
                );
            }
        }
    }
    for key in layer.dep_sources.keys() {
        if !crate::bind::slot_exists(metas, key) && !declared_source_slot(metas, key) {
            bail!(
                "{} 的 [dep_sources] 里 {key} 没有 dep recipe，也没有消费边声明来源",
                file.display()
            );
        }
    }
    for block in &layer.component_options {
        validate_component_option_block(block, metas)?;
    }
    for block in &layer.dep_options {
        validate_dep_option_block(block, metas)?;
    }
    for table in &layer.target {
        for block in &table.component_options {
            validate_component_option_block(block, metas)?;
        }
        for block in &table.dep_options {
            validate_dep_option_block(block, metas)?;
        }
    }
    Ok(())
}

/// 校验 bundled 组件作用域等于当前产品系列，且 bundled 组件不能写默认版本线。
fn validate_bundled_scopes(
    layer: &ProductBundle,
    metas: &[RecipeMeta],
    packages: &crate::package::PackageIndex,
    product: &str,
    series: &str,
    package_name: &str,
) -> Result<()> {
    let mut bundled: BTreeSet<String> = metas
        .iter()
        .find(|meta| {
            meta.kind == Kind::Product
                && meta.name == product
                && meta.series.as_deref() == Some(series)
                && meta.package_id == package_name
        })
        .map(|meta| meta.bundled.iter().cloned().collect())
        .unwrap_or_default();
    if let Some(package) = packages.product_by_id(package_name) {
        bundled.extend(package.components.keys().cloned());
    }
    if let Some(meta) = metas.iter().find(|meta| {
        meta.kind == Kind::Product
            && meta.name == product
            && meta.series.as_deref() == Some(series)
            && meta.package_id == package_name
    }) {
        bundled.extend(meta.bundled.iter().cloned());
    }
    for name in layer.component_lines.keys() {
        if bundled.contains(name) {
            bail!(
                "{}: [components] 里的 {name} 是 bundled 组件，没有独立版本线",
                layer.source_file.display()
            );
        }
    }
    let mut default_names: BTreeSet<String> = layer.default_components.clone();
    for table in &layer.target {
        default_names.extend(table.default_components.iter().cloned());
    }
    for name in &default_names {
        let is_bundled = bundled.contains(name);
        if is_bundled {
            let has_recipe = packages
                .product_by_id(package_name)
                .and_then(|package| package.components.get(name))
                .is_some_and(|component| component.recipe.is_some());
            if !has_recipe {
                bail!(
                    "{}: [default_components] 里的 {name} 没有 component recipe",
                    layer.source_file.display()
                );
            }
            continue;
        }
        if !external_component_supports_series(metas, product, series, name) {
            bail!(
                "{}: [default_components] 里的 {name} 不是该产品在系列 {series} 的 bundled 或受支持的外部组件",
                layer.source_file.display()
            );
        }
    }
    let mut blocks: Vec<&ScopedComponentBlock> = layer.component_options.iter().collect();
    for table in &layer.target {
        blocks.extend(table.component_options.iter());
    }
    for block in blocks {
        if bundled.contains(&block.key.component) {
            if block.key.scope != series {
                bail!(
                    "{}: bundled 组件 {} 的作用域必须是当前产品系列 {series}，实际为 {}",
                    block.origin.label(),
                    block.key.component,
                    block.key.scope
                );
            }
            continue;
        }
        if external_component_supports_series(metas, product, series, &block.key.component) {
            continue;
        }
        bail!(
            "{} 的组件 {} 不存在（不是该产品在系列 {series} 的 bundled 或受支持的外部组件）",
            block.origin.label(),
            block.key.component
        );
    }
    Ok(())
}

// ---------------------------------------------------------------------------
// 离选校验：遍历所有 Bundle 的 Options 块，不依赖当前 Plan 闭包
// ---------------------------------------------------------------------------

fn validate_dep_options_block_full(
    block: &ScopedDepBlock,
    package_root: &Path,
    packages: &crate::package::PackageIndex,
    catalog: &Catalog,
    declarations: &crate::recipe::DeclarationCache,
    metas: &[RecipeMeta],
    ctx: &PlatformContext,
) -> Result<()> {
    validate_dep_option_block(block, metas)?;
    let origin = block.origin.label();
    let key = &block.key;
    let Some(package) = packages
        .packages
        .iter()
        .find(|package| package.kind == Kind::Dep && package.name == key.package)
    else {
        bail!("{origin} 的依赖包 {} 不存在", key.package);
    };
    let available_lines: Vec<String> = catalog
        .lines(&package.catalog)
        .or_else(|| catalog.lines(&package.name))
        .map(|lines| lines.keys().cloned().collect())
        .unwrap_or_default();
    let Some(artifact) = catalog
        .get(&package.catalog, &key.line)
        .or_else(|| catalog.get(&package.name, &key.line))
        .cloned()
    else {
        let available = if available_lines.is_empty() {
            "无".to_owned()
        } else {
            available_lines.join(", ")
        };
        bail!(
            "{origin} 的依赖包 {} 没有版本线 {}（可用：{available}）",
            key.package,
            key.line
        );
    };
    let slot_line = if package.name == key.slot {
        key.line.clone()
    } else {
        package
            .provides
            .get(&key.line)
            .and_then(|slots| slots.get(&key.slot))
            .and_then(|lines| lines.first())
            .cloned()
            .unwrap_or_else(|| key.line.clone())
    };
    let target = crate::recipe::load_package_dep_target(
        package_root,
        packages,
        catalog,
        declarations,
        package,
        &key.slot,
        &key.line,
        &slot_line,
        &artifact,
        metas,
        ctx,
    )?;
    let check_feature = |name: &str, origin: &str| -> Result<()> {
        if target.features.contains_key(name) {
            return Ok(());
        }
        let available: Vec<&str> = target.features.keys().map(String::as_str).collect();
        let hint = if available.is_empty() {
            "无".to_owned()
        } else {
            available.join(", ")
        };
        bail!(
            "{origin} 里 dep:{}（{}@{}）没有 feature {name}（可用：{hint}）",
            key.slot,
            key.package,
            key.line
        );
    };
    if let Some(expr) = &block.options.features {
        for name in expr.on.iter().chain(expr.off.iter()) {
            check_feature(name, &origin)?;
        }
    }
    if let Some(variant) = &block.options.variant {
        let declared = crate::variant::declared(&target);
        if declared.is_empty() {
            bail!(
                "{origin} 指定了 dep:{} variant={variant}，但 {}@{} 不区分变体",
                key.slot,
                key.package,
                key.line
            );
        }
        let Some(wanted) = crate::variant::Variant::parse(variant) else {
            bail!("{origin} 的 variant={variant} 不合法");
        };
        if !declared.contains(&wanted) {
            let available: Vec<&str> = declared.iter().map(|v| v.as_str()).collect();
            bail!(
                "{origin} 指定了 dep:{} variant={variant}，但 {}@{} 只声明 {}",
                key.slot,
                key.package,
                key.line,
                available.join(" / ")
            );
        }
    }
    Ok(())
}

fn load_dep_slot_targets(
    package_root: &Path,
    packages: &crate::package::PackageIndex,
    catalog: &Catalog,
    declarations: &crate::recipe::DeclarationCache,
    metas: &[RecipeMeta],
    slot: &str,
    ctx: &PlatformContext,
) -> Result<Vec<crate::recipe::Target>> {
    let mut out = Vec::new();
    for package in packages.packages.iter().filter(|package| {
        package.kind == Kind::Dep
            && (package.name == slot
                || package
                    .provides
                    .values()
                    .any(|slots| slots.contains_key(slot)))
    }) {
        let lines = catalog
            .lines(&package.catalog)
            .or_else(|| catalog.lines(&package.name));
        let Some((line, _)) = lines.and_then(|lines| lines.iter().next()) else {
            continue;
        };
        let Some(artifact) = catalog
            .get(&package.catalog, line)
            .or_else(|| catalog.get(&package.name, line))
            .cloned()
        else {
            continue;
        };
        let slot_line = if package.name == slot {
            line.clone()
        } else {
            package
                .provides
                .get(line)
                .and_then(|slots| slots.get(slot))
                .and_then(|lines| lines.first())
                .cloned()
                .unwrap_or_else(|| line.clone())
        };
        let target = crate::recipe::load_package_dep_target(
            package_root,
            packages,
            catalog,
            declarations,
            package,
            slot,
            line,
            &slot_line,
            &artifact,
            metas,
            ctx,
        )?;
        out.push(target);
    }
    Ok(out)
}

#[allow(clippy::too_many_arguments)]
fn validate_component_options_block_full(
    block: &ScopedComponentBlock,
    package_root: &Path,
    packages: &crate::package::PackageIndex,
    catalog: &Catalog,
    declarations: &crate::recipe::DeclarationCache,
    metas: &[RecipeMeta],
    package_id: &str,
    product: &str,
    series: &str,
    product_version: &str,
    product_target: &crate::recipe::Target,
    ctx: &PlatformContext,
) -> Result<()> {
    validate_component_option_block(block, metas)?;
    let origin = block.origin.label();
    let name = &block.key.component;
    let bundled = product_target.bundled.iter().any(|item| item == name);
    let target = if bundled {
        if block.key.scope != series {
            bail!(
                "{origin}: bundled 组件 {name} 的作用域必须是当前产品系列 {series}，实际为 {}",
                block.key.scope
            );
        }
        crate::recipe::load_package_component_target(
            package_root,
            packages,
            catalog,
            declarations,
            product_target,
            package_id,
            product,
            series,
            product_version,
            name,
            &crate::bind::Bindings::default(),
            metas,
            ctx,
        )?
        .ok_or_else(|| anyhow!("{origin} 的组件 {name} 没有 component recipe"))?
    } else {
        let Some(meta) = external_component_meta(metas, product, series, name) else {
            bail!("{origin} 的组件 {name} 不是该产品在系列 {series} 的 bundled 或受支持的外部组件");
        };
        let package = packages
            .packages
            .iter()
            .find(|package| {
                package.kind == Kind::Component
                    && package.product.as_deref() == Some(product)
                    && package.name == *name
            })
            .ok_or_else(|| anyhow!("{origin} 的组件 {name} 不在 Package Index 中"))?;
        let lines = catalog
            .lines(&package.catalog)
            .or_else(|| catalog.lines(&package.name));
        let line_ok = lines.is_some_and(|lines| lines.contains_key(&block.key.scope));
        if !line_ok {
            let available: Vec<String> = lines
                .map(|lines| lines.keys().cloned().collect())
                .unwrap_or_default();
            bail!(
                "{origin} 的组件 {name} 没有版本线 {}（可用：{}）",
                block.key.scope,
                if available.is_empty() {
                    "无".to_owned()
                } else {
                    available.join(", ")
                }
            );
        }
        if !package.compat.is_empty() && !meta.lines.contains_key(&block.key.scope) {
            let available: Vec<&str> = meta.lines.keys().map(String::as_str).collect();
            bail!(
                "{origin} 的组件 {name} 版本线 {} 不支持产品系列 {series}（可用：{}）",
                block.key.scope,
                available.join(", ")
            );
        }
        crate::recipe::load_package_component_target_for_remove(
            package_root,
            packages,
            catalog,
            declarations,
            product_target,
            package_id,
            product,
            series,
            product_version,
            name,
            &block.key.scope,
            "",
            metas,
            ctx,
        )?
        .ok_or_else(|| anyhow!("{origin} 的组件 {name} 没有 component recipe"))?
    };
    if let Some(mode) = &block.options.mode
        && !target.modes.iter().any(|item| item == mode)
    {
        let available: Vec<&str> = target.modes.iter().map(String::as_str).collect();
        let hint = if available.is_empty() {
            "无".to_owned()
        } else {
            available.join(", ")
        };
        bail!("{origin} 里 component:{name} 不支持 mode={mode}（支持：{hint}）");
    }
    if let Some(expr) = &block.options.features {
        for feature in expr.on.iter().chain(expr.off.iter()) {
            if target.features.contains_key(feature) {
                continue;
            }
            let available: Vec<&str> = target.features.keys().map(String::as_str).collect();
            let hint = if available.is_empty() {
                "无".to_owned()
            } else {
                available.join(", ")
            };
            bail!("{origin} 里 component:{name} 没有 feature {feature}（可用：{hint}）");
        }
    }
    if let Some(deps) = &block.options.deps {
        for (slot, features) in deps {
            if !component_meta(metas, name)
                .is_some_and(|meta| meta.dep_configure.iter().any(|item| item == slot))
                && !target.dep_configure.contains_key(slot)
            {
                let available: Vec<&str> =
                    target.dep_configure.keys().map(String::as_str).collect();
                let hint = if available.is_empty() {
                    "无".to_owned()
                } else {
                    available.join(", ")
                };
                bail!("{origin} 里 component:{name} 没有依赖集成 dep:{slot}（可写：{hint}）");
            }
            if !crate::bind::slot_exists(metas, slot) {
                bail!("{origin} 的 deps.{slot} 不是依赖槽");
            }
            let slot_targets = load_dep_slot_targets(
                package_root,
                packages,
                catalog,
                declarations,
                metas,
                slot,
                ctx,
            )?;
            if slot_targets.is_empty() {
                bail!("{origin} 的 deps.{slot} 没有可加载的依赖 recipe");
            }
            for feature in features {
                if slot_targets
                    .iter()
                    .any(|target| target.features.contains_key(feature))
                {
                    continue;
                }
                let mut available: BTreeSet<&str> = BTreeSet::new();
                for target in &slot_targets {
                    available.extend(target.features.keys().map(String::as_str));
                }
                let hint = if available.is_empty() {
                    "无".to_owned()
                } else {
                    available.into_iter().collect::<Vec<_>>().join(", ")
                };
                bail!(
                    "{origin} 的 deps.{slot} 转发的 feature {feature} 在目标依赖中不存在（可用：{hint}）"
                );
            }
        }
    }
    if let Some(component_deps) = &block.options.component_deps {
        for (target_name, features) in component_deps {
            if !target.component_configure.contains_key(target_name) {
                let available: Vec<&str> = target
                    .component_configure
                    .keys()
                    .map(String::as_str)
                    .collect();
                let hint = if available.is_empty() {
                    "无".to_owned()
                } else {
                    available.join(", ")
                };
                bail!(
                    "{origin} 里 component:{name} 没有组件依赖集成 component:{target_name}（可写：{hint}）"
                );
            }
            let targets = load_component_validation_targets(
                package_root,
                packages,
                catalog,
                declarations,
                product_target,
                package_id,
                product,
                series,
                product_version,
                target_name,
                metas,
                ctx,
            )?;
            if targets.is_empty() {
                bail!(
                    "{origin} 的 component_deps.{target_name} 不是该产品在系列 {series} 的 bundled 或受支持的外部组件"
                );
            }
            for feature in features {
                if targets
                    .iter()
                    .any(|target| target.features.contains_key(feature))
                {
                    continue;
                }
                let mut available: BTreeSet<&str> = BTreeSet::new();
                for target in &targets {
                    available.extend(target.features.keys().map(String::as_str));
                }
                let hint = if available.is_empty() {
                    "无".to_owned()
                } else {
                    available.into_iter().collect::<Vec<_>>().join(", ")
                };
                bail!(
                    "{origin} 的 component_deps.{target_name} 转发的 feature {feature} 在目标组件中不存在（可用：{hint}）"
                );
            }
        }
    }
    Ok(())
}

/// 离选校验用的组件目标：按 compat 加载当前系列可用的内置或外部组件。
#[allow(clippy::too_many_arguments)]
fn load_component_validation_targets(
    package_root: &Path,
    packages: &crate::package::PackageIndex,
    catalog: &Catalog,
    declarations: &crate::recipe::DeclarationCache,
    product_target: &crate::recipe::Target,
    package_id: &str,
    product: &str,
    series: &str,
    product_version: &str,
    component_name: &str,
    metas: &[RecipeMeta],
    ctx: &PlatformContext,
) -> Result<Vec<crate::recipe::Target>> {
    let bundled = product_target
        .bundled
        .iter()
        .any(|item| item == component_name);
    if bundled {
        let target = crate::recipe::load_package_component_target_for_remove(
            package_root,
            packages,
            catalog,
            declarations,
            product_target,
            package_id,
            product,
            series,
            product_version,
            component_name,
            "",
            "",
            metas,
            ctx,
        )?;
        return Ok(target.into_iter().collect());
    }
    let Some(meta) = external_component_meta(metas, product, series, component_name) else {
        return Ok(Vec::new());
    };
    let mut lines: Vec<String> = meta
        .lines
        .iter()
        .filter(|(_, line)| line.product.iter().any(|item| item == series))
        .map(|(line, _)| line.clone())
        .collect();
    if lines.is_empty() {
        lines = meta.lines.keys().cloned().collect();
    }
    let mut out = Vec::new();
    for line in lines {
        let Some(target) = crate::recipe::load_package_component_target_for_remove(
            package_root,
            packages,
            catalog,
            declarations,
            product_target,
            package_id,
            product,
            series,
            product_version,
            component_name,
            &line,
            "",
            metas,
            ctx,
        )?
        else {
            continue;
        };
        out.push(target);
    }
    Ok(out)
}

/// 离选校验：遍历当前平台与全部 Product Bundle 中所有声明的 Options 块，
/// 包括未选中的组件线、未选中的 Provider 线、以及 `[target...]` 未命中的块。
#[allow(clippy::too_many_arguments)]
pub fn validate_all_bundle_options(
    resources_root: &Path,
    selected_platform: &PlatformBundleEntry,
    packages: &crate::package::PackageIndex,
    declarations: &crate::recipe::DeclarationCache,
    metas: &[RecipeMeta],
    catalog: &Catalog,
    ctx: &PlatformContext,
) -> Result<()> {
    let package_root = resources_root.join("packages");
    let platform_index = PlatformBundleIndex::load(resources_root)?;
    for platform_bundle in &platform_index.entries {
        let path = &platform_bundle.source_file;
        let mut raw = read_toml_table(path)?;
        let header = platform_header(&raw, path)?;
        if header.name != platform_bundle.name || header.default != platform_bundle.default {
            bail!(
                "{}: Platform Bundle Header 与索引条目不一致",
                path.display()
            );
        }
        raw.remove("name");
        raw.remove("default");
        let global =
            parse_layer(path, raw, BundleLayer::Global, ctx, None, None)?.into_global(path);
        validate_global_keys(&global, metas)?;
        let mut blocks = global.dep_options.clone();
        for table in &global.target {
            blocks.extend(table.dep_options.iter().cloned());
        }
        for block in &blocks {
            validate_dep_options_block_full(
                block,
                &package_root,
                packages,
                catalog,
                declarations,
                metas,
                ctx,
            )?;
        }
    }

    let product_index = ProductBundleIndex::load(resources_root, packages)?;
    for entry in &product_index.entries {
        let layers =
            BundleLayers::load_package_selected(entry, selected_platform, packages, metas, ctx)?;
        let product_package = packages
            .product_named_series(&entry.package_name, &entry.series)
            .ok_or_else(|| {
                anyhow!(
                    "Product Bundle package_name={:?} series={} 找不到 Product Package",
                    entry.package_name,
                    entry.series
                )
            })?;
        let product_meta = metas
            .iter()
            .find(|meta| {
                meta.kind == Kind::Product
                    && meta.name == entry.product
                    && meta.series.as_deref() == Some(entry.series.as_str())
                    && meta.package_id == product_package.id
            })
            .ok_or_else(|| {
                anyhow!(
                    "没有找到产品 {}@{} 的 recipe 元数据",
                    entry.product,
                    entry.series
                )
            })?;
        let product_version = catalog
            .get(&entry.product, &entry.series)
            .map(|artifact| artifact.version.clone())
            .unwrap_or_else(|| {
                if product_meta.version.is_empty() {
                    entry.series.clone()
                } else {
                    product_meta.version.clone()
                }
            });
        let (product_target, _) = crate::recipe::load_package_product_target(
            &package_root,
            packages,
            catalog,
            declarations,
            &product_package.id,
            &entry.product,
            &entry.series,
            &product_version,
            metas,
            ctx,
        )?;
        let layer = &layers.series;
        for feature in &layer.features {
            if !product_meta.features.contains_key(feature) {
                let available: Vec<&str> =
                    product_meta.features.keys().map(String::as_str).collect();
                let hint = if available.is_empty() {
                    "无".to_owned()
                } else {
                    available.join(", ")
                };
                bail!(
                    "{}: [product].features 里 {feature} 不是产品 {} 的 feature（可用：{hint}）",
                    layer.source_file.display(),
                    entry.product
                );
            }
        }
        let mut domain_sections: BTreeSet<String> = layer.domain.keys().cloned().collect();
        for table in &layer.target {
            domain_sections.extend(table.domain.keys().cloned());
        }
        for section in domain_sections {
            if !product_meta
                .domain_sections
                .iter()
                .any(|item| item == &section)
            {
                bail!(
                    "{} 的 [{section}] 不是产品 {} 声明的 domain 段",
                    layer.source_file.display(),
                    entry.product
                );
            }
        }
        let mut default_names: BTreeSet<String> = layer.default_components.clone();
        for table in &layer.target {
            default_names.extend(table.default_components.iter().cloned());
        }
        for name in &default_names {
            let is_bundled = product_target.bundled.iter().any(|item| item == name);
            if is_bundled {
                let has_recipe = packages
                    .product_by_id(&product_package.id)
                    .and_then(|package| package.components.get(name))
                    .is_some_and(|component| component.recipe.is_some());
                if !has_recipe {
                    bail!(
                        "{} 的 [default_components] 里 {name} 没有 component recipe",
                        layer.source_file.display()
                    );
                }
                continue;
            }
            if !external_component_supports_series(metas, &entry.product, &entry.series, name) {
                bail!(
                    "{} 的 [default_components] 里 {name} 不是该产品在系列 {} 的 bundled 组件或受支持的外部组件",
                    layer.source_file.display(),
                    entry.series
                );
            }
        }
        let mut component_blocks = layer.component_options.clone();
        let mut dep_blocks = layer.dep_options.clone();
        for table in &layer.target {
            component_blocks.extend(table.component_options.iter().cloned());
            dep_blocks.extend(table.dep_options.iter().cloned());
        }
        for block in &component_blocks {
            validate_component_options_block_full(
                block,
                &package_root,
                packages,
                catalog,
                declarations,
                metas,
                &product_package.id,
                &entry.product,
                &entry.series,
                &product_version,
                &product_target,
                ctx,
            )?;
        }
        for block in &dep_blocks {
            validate_dep_options_block_full(
                block,
                &package_root,
                packages,
                catalog,
                declarations,
                metas,
                ctx,
            )?;
        }
    }
    Ok(())
}

// ---------------------------------------------------------------------------
// 产品默认 Bundle 的跨系列校验
// ---------------------------------------------------------------------------

/// 产品默认 Bundle 存在时，对该产品全部已发现系列做只读的有效配置校验。
///
/// 系列只从 `RecipeMeta` 发现（`recipe::all_product_series`），不扫 Bundle 目录；
/// 每个系列都按同一份 `PlatformContext` 合并 Global + Product + Series。
/// 文件不存在按空产品层处理并直接返回，跳过这层 pass。
#[cfg(test)]
pub fn validate_product_defaults(
    root: &Path,
    product: &str,
    metas: &[RecipeMeta],
    catalog: &Catalog,
    ctx: &PlatformContext,
) -> Result<()> {
    let product_path = root.join("bundles").join(product).join("defaults.toml");
    let Some(raw) = read_optional(&product_path)? else {
        return Ok(());
    };
    let product_layer = parse_layer(
        &product_path,
        raw,
        BundleLayer::Product,
        ctx,
        Some(product),
        None,
    )?
    .into_product(&product_path);
    validate_declared_keys(&product_layer, metas)?;

    let global = load_global(root, ctx)?;
    validate_global_keys(&global, metas)?;

    for series in crate::recipe::all_product_series(metas, product)? {
        let series_layer = load_series_layer(root, product, &series, ctx)?;
        validate_declared_keys(&series_layer, metas)?;

        let layers = BundleLayers {
            global: global.clone(),
            product: Some(product_layer.clone()),
            series: series_layer,
            product_package_id: None,
        };
        let bundle = layers.effective(ctx)?;
        check_series_defaults(&bundle, product, &series, metas, catalog, ctx, None)?;
    }
    Ok(())
}

/// 新 Repository 布局下，对该产品全部带 default Tag 的 Bundle 分别校验。
///
/// 没有 default Bundle 的系列跳过；实际选中非 default Bundle 时由
/// [`validate_bundle_entry`] 做等价校验。
#[allow(clippy::too_many_arguments)]
pub fn validate_package_defaults(
    resources_root: &Path,
    product: &str,
    index: &ProductBundleIndex,
    platform_bundle: &PlatformBundleEntry,
    packages: &crate::package::PackageIndex,
    declarations: &crate::recipe::DeclarationCache,
    metas: &[RecipeMeta],
    catalog: &Catalog,
    ctx: &PlatformContext,
) -> Result<()> {
    for entry in index.filter(product, None) {
        if entry.tag != "default" {
            continue;
        }
        validate_bundle_entry(
            resources_root,
            entry,
            platform_bundle,
            packages,
            declarations,
            metas,
            catalog,
            ctx,
        )?;
    }
    Ok(())
}

/// 对一个被选中的 Product Bundle 条目执行与默认系列校验等价的完整校验。
#[allow(clippy::too_many_arguments)]
pub fn validate_bundle_entry(
    resources_root: &Path,
    entry: &ProductBundleEntry,
    platform_bundle: &PlatformBundleEntry,
    packages: &crate::package::PackageIndex,
    declarations: &crate::recipe::DeclarationCache,
    metas: &[RecipeMeta],
    catalog: &Catalog,
    ctx: &PlatformContext,
) -> Result<()> {
    let layers = BundleLayers::load_package_selected(entry, platform_bundle, packages, metas, ctx)?;
    let bundle = layers.effective(ctx)?;
    bundle.check_product(&entry.product)?;
    let product_package_id = layers.product_package_id.as_deref().ok_or_else(|| {
        anyhow!(
            "{}@{} 的 Product Bundle 没有关联 Product Package",
            entry.target_name,
            entry.series
        )
    })?;
    check_series_defaults(
        &bundle,
        &entry.product,
        &entry.series,
        metas,
        catalog,
        ctx,
        Some(PackageCheck {
            resources_root,
            packages,
            declarations,
            product_package_id,
        }),
    )
}

struct PackageCheck<'a> {
    resources_root: &'a Path,
    packages: &'a crate::package::PackageIndex,
    declarations: &'a crate::recipe::DeclarationCache,
    product_package_id: &'a str,
}

/// 对一个系列的最终有效配置做只读校验。
#[allow(clippy::too_many_arguments)]
fn check_series_defaults(
    bundle: &Bundle,
    product: &str,
    series: &str,
    metas: &[RecipeMeta],
    catalog: &Catalog,
    ctx: &PlatformContext,
    package: Option<PackageCheck<'_>>,
) -> Result<()> {
    bundle.check_product(product)?;

    let product_meta = metas
        .iter()
        .find(|meta| {
            meta.kind == Kind::Product
                && meta.name == product
                && meta.series.as_deref() == Some(series)
                && package
                    .as_ref()
                    .is_none_or(|pkg| meta.package_id == pkg.product_package_id)
        })
        .ok_or_else(|| anyhow!("没有找到产品 {product}@{series} 的 recipe 元数据"))?;

    // 1. 默认组件必须是该系列的 bundled 组件，或支持该系列的外部组件；
    //    两种都必须有 component recipe。
    let default_names: Vec<String> = bundle.default_components.iter().cloned().collect();
    for name in &default_names {
        let is_bundled = product_meta.bundled.iter().any(|item| item == name);
        if is_bundled {
            let has_recipe = match &package {
                Some(pkg) => pkg
                    .packages
                    .product_by_id(pkg.product_package_id)
                    .and_then(|package| package.components.get(name))
                    .is_some_and(|entry| entry.recipe.is_some()),
                None => metas
                    .iter()
                    .any(|meta| meta.kind == Kind::Component && &meta.name == name),
            };
            if !has_recipe {
                bail!(
                    "bundle {product}/{series}.toml 的 default_components 里 {name} 没有 component recipe"
                );
            }
            continue;
        }
        if !external_component_supports_series(metas, product, series, name) {
            bail!(
                "bundle {product}/{series}.toml 的 default_components 里 {name} \
                 不是该产品在系列 {series} 的 bundled 组件或受支持的外部组件"
            );
        }
    }

    // 2. 产品 Feature 必须在产品 recipe 的 features 声明里。
    for feature in &bundle.features {
        if !product_meta.features.contains_key(feature) {
            bail!(
                "{} 的 features 里 {feature} 不是产品 {product} 的 feature",
                origin(&bundle.feature_source, feature)
            );
        }
    }

    // 3. domain 段必须是产品声明的段。
    for section in bundle.domain.keys() {
        if !product_meta
            .domain_sections
            .iter()
            .any(|item| item == section)
        {
            bail!(
                "{} 的 [{section}] 不是产品 {product} 声明的 domain 段",
                origin(&bundle.sources, &format!("domain.{section}"))
            );
        }
    }

    // 4. Options 块里的 feature / 依赖集成在旧路径按 RecipeMeta 做静态校验；
    //    Package 路径由加载后的 Registry 在组件默认配置解析时校验。
    if package.is_none() {
        for (key, options) in &bundle.component_options {
            let label = format!("[component_options.{}.\"{}\"]", key.component, key.scope);
            let meta = component_meta(metas, &key.component)
                .ok_or_else(|| anyhow!("{label} 里 {} 没有 component recipe", key.component))?;
            for (feature, origin) in &options.declared_features {
                if !meta.features.contains_key(feature) {
                    bail!(
                        "{} 的 {} 没有 feature {feature}",
                        origin.label(),
                        key.component
                    );
                }
            }
            for (dep, (_, origin)) in &options.deps {
                if !meta.dep_configure.iter().any(|item| item == dep) {
                    bail!(
                        "{} 的 {} 没有依赖集成 dep:{dep}",
                        origin.label(),
                        key.component
                    );
                }
            }
        }
        for (key, options) in &bundle.dep_options {
            let label = format!(
                "[dep_options.{}.\"{}@{}\"]",
                key.slot, key.package, key.line
            );
            let meta = metas
                .iter()
                .find(|meta| meta.kind == Kind::Dep && meta.name == key.package)
                .ok_or_else(|| anyhow!("{label} 里 {} 没有 dep recipe", key.package))?;
            for (feature, origin) in &options.declared_features {
                if !meta.features.contains_key(feature) {
                    bail!(
                        "{} 的 dep:{} 没有 feature {feature}",
                        origin.label(),
                        key.package
                    );
                }
            }
        }
    }

    // 6. 版本线、依赖槽和兼容约束：按默认组件跑一遍真实绑定。
    //    来源在选线之前解析，非 managed 的槽不参与约束和默认线。
    let mut sources: BTreeMap<String, DepSource> = BTreeMap::new();
    for (slot, value) in &bundle.dep_sources {
        if let Some(source) = DepSource::parse(value) {
            sources.insert(slot.clone(), source);
        }
    }
    if let Some(pkg) = package {
        let package_root = pkg.resources_root.join("packages");
        let product_version = catalog
            .get(product, series)
            .map(|artifact| artifact.version.clone())
            .unwrap_or_else(|| {
                if product_meta.version.is_empty() {
                    series.to_owned()
                } else {
                    product_meta.version.clone()
                }
            });
        let (product_target, _) = crate::recipe::load_package_product_target(
            &package_root,
            pkg.packages,
            catalog,
            pkg.declarations,
            pkg.product_package_id,
            product,
            series,
            &product_version,
            metas,
            ctx,
        )?;
        let definition = product_target
            .definition
            .as_ref()
            .ok_or_else(|| anyhow!("产品 {product}@{series} 缺少 BuildDefinition"))?;
        let mut edges: BTreeMap<String, Vec<crate::dep_source::NeedEdge>> = BTreeMap::new();
        for need in &definition.needs {
            let edge = crate::dep_source::need_edge(&product_target.id(), "base", need)?;
            edges.entry(edge.slot.clone()).or_default().push(edge);
        }
        // Package 产品的基础 needs 可能为空，默认内置组件的 needs 也要进入
        // 这次默认方案校验的活跃槽集合，否则像 PHP openssl 这类内置组件
        // 的依赖线约束没有候选绑定可检查。
        for name in &default_names {
            if let Some(component) = crate::recipe::load_package_component_target(
                &package_root,
                pkg.packages,
                catalog,
                pkg.declarations,
                &product_target,
                pkg.product_package_id,
                product,
                series,
                &product_version,
                name,
                &crate::bind::Bindings::default(),
                metas,
                ctx,
            )? {
                let Some(component_def) = &component.definition else {
                    continue;
                };
                for need in &component_def.needs {
                    let edge = crate::dep_source::need_edge(&component.id(), "base", need)?;
                    edges.entry(edge.slot.clone()).or_default().push(edge);
                }
                continue;
            }
            // 外部默认组件的版本线来自 bundle 顶层；这里按 LineMeta 声明的依赖槽
            // 补充 managed 边，让默认方案的依赖线校验覆盖它。
            let Some(meta) = external_component_meta(metas, product, series, name) else {
                continue;
            };
            let Some(line) = bundle.component_lines.get(name) else {
                continue;
            };
            let Some(line_meta) = meta.lines.get(line) else {
                continue;
            };
            for slot in line_meta.deps.keys() {
                edges
                    .entry(slot.clone())
                    .or_default()
                    .push(crate::dep_source::NeedEdge {
                        consumer: format!("component:{name}"),
                        slot: slot.clone(),
                        owner: "base".to_owned(),
                        sources: BTreeSet::from([DepSource::Managed]),
                    });
            }
        }
        for (slot, slot_edges) in &edges {
            let source = crate::dep_source::resolve_slot_source(
                slot,
                slot_edges,
                sources.get(slot).copied(),
            )?;
            sources.insert(slot.clone(), source);
        }
        let active_slots: BTreeSet<String> = edges
            .keys()
            .filter(|slot| {
                sources.get(*slot).copied().unwrap_or(DepSource::Managed) == DepSource::Managed
            })
            .cloned()
            .collect();
        let mut active_components: BTreeSet<String> = BTreeSet::new();
        for name in &default_names {
            if external_component_meta(metas, product, series, name).is_some() {
                active_components.insert(name.clone());
            }
        }
        crate::bind::resolve_scoped_for_package(
            catalog,
            bundle,
            metas,
            product,
            series,
            &default_names,
            &EffectivePins::default(),
            ctx,
            &sources,
            &active_components,
            &active_slots,
            pkg.product_package_id,
        )
        .map_err(|err| anyhow!("{err}\n  依赖默认线来源：{}", line_origins(bundle)))?;
    } else {
        crate::dep_source::infer_product_sources(metas, product, series, &mut sources)?;
        crate::bind::resolve(
            catalog,
            bundle,
            metas,
            product,
            series,
            &default_names,
            &EffectivePins::default(),
            ctx,
            &sources,
        )
        .map_err(|err| anyhow!("{err}\n  依赖默认线来源：{}", line_origins(bundle)))?;
    }

    Ok(())
}

fn component_meta<'a>(metas: &'a [RecipeMeta], name: &str) -> Option<&'a RecipeMeta> {
    metas
        .iter()
        .find(|meta| meta.kind == Kind::Component && meta.name == name)
}

fn external_component_meta<'a>(
    metas: &'a [RecipeMeta],
    product: &str,
    series: &str,
    name: &str,
) -> Option<&'a RecipeMeta> {
    metas.iter().find(|meta| {
        meta.kind == Kind::Component
            && meta.name == name
            && meta.product.as_deref() == Some(product)
            && !meta.builtin
            && (meta.lines.is_empty()
                || meta
                    .lines
                    .values()
                    .any(|line| line.product.iter().any(|item| item == series)))
    })
}

fn external_component_supports_series(
    metas: &[RecipeMeta],
    product: &str,
    series: &str,
    name: &str,
) -> bool {
    external_component_meta(metas, product, series, name).is_some()
}

fn origin(map: &BTreeMap<String, Sourced>, key: &str) -> String {
    match map.get(key) {
        Some(source) => format!(
            "{}（{}）",
            source.source_file.display(),
            layer_label(source.source)
        ),
        None => key.to_owned(),
    }
}

fn line_origins(bundle: &Bundle) -> String {
    bundle
        .dep_line_source
        .iter()
        .map(|(slot, source)| format!("{slot}={}", layer_label(source.source)))
        .collect::<Vec<_>>()
        .join("、")
}

fn layer_label(layer: BundleLayer) -> &'static str {
    match layer {
        BundleLayer::Global => "全局 Bundle",
        BundleLayer::Product => "产品默认 Bundle",
        BundleLayer::Series => "产品系列 Bundle",
    }
}

/// 校验当前最终绑定真正命中的 dep_options 块里声明的 feature 名。
///
/// 正向 feature 的条件可用性由 `plan::eval_dep_features` 按来源策略处理；
/// 这里补上被上层 `-feature` 抵消的声明名，确保未知名字始终报错。
pub fn validate_active_dep_options(
    bundle: &Bundle,
    bindings: &crate::bind::Bindings,
    reg: &Registry,
) -> Result<()> {
    for (key, options) in &bundle.dep_options {
        if options.declared_features.is_empty() && options.variant.is_none() {
            continue;
        }
        let Some(bound) = bindings.lines.get(&key.slot) else {
            continue;
        };
        if bound.package != key.package || bound.line != key.line {
            continue;
        }
        if reg.dep_source(&key.slot) != DepSource::Managed {
            continue;
        }
        let Some(target) = reg.get(&format!("dep:{}", key.slot)) else {
            continue;
        };
        if let Some((variant, origin)) = &options.variant {
            let declared = crate::variant::declared(target);
            let Some(wanted) = crate::variant::Variant::parse(variant) else {
                bail!("{} 的 variant={variant} 不合法", origin.label());
            };
            if declared.is_empty() {
                bail!(
                    "{} 指定了 dep:{}（{}@{}）variant={variant}，但该依赖不区分变体",
                    origin.label(),
                    key.slot,
                    key.package,
                    key.line
                );
            }
            if !declared.contains(&wanted) {
                let available: Vec<&str> = declared.iter().map(|v| v.as_str()).collect();
                bail!(
                    "{} 指定了 dep:{}（{}@{}）variant={variant}，但只声明 {}",
                    origin.label(),
                    key.slot,
                    key.package,
                    key.line,
                    available.join(" / ")
                );
            }
        }
        for (feature, origin) in &options.declared_features {
            if target.features.contains_key(feature) {
                continue;
            }
            let available: Vec<&str> = target.features.keys().map(String::as_str).collect();
            let hint = if available.is_empty() {
                "无".to_owned()
            } else {
                available.join(", ")
            };
            bail!(
                "{} 里 dep:{}（{}@{}）没有 feature {feature}（可用：{hint}）",
                origin.label(),
                key.slot,
                key.package,
                key.line
            );
        }
    }
    Ok(())
}

// ---------------------------------------------------------------------------
// component_options -> Selection 默认值
// ---------------------------------------------------------------------------

/// 当前组件 Options 的作用域：外部组件用版本线，bundled 组件用产品系列。
pub fn component_scope(component: &crate::recipe::Target, series: &str) -> String {
    if component.source == "bundled" {
        series.to_owned()
    } else {
        component.line.clone()
    }
}

/// 把匹配当前组件选择作用域的 `[component_options]` 转成 Selection 默认值。
///
/// 只给当前方案里的组件构建 spec：未选中组件不要求依赖已经绑定。
/// 当前产品 / 依赖线不满足的 feature 只提示并丢弃；写错依赖或 feature 名直接报错。
pub fn component_defaults(
    reg: &Registry,
    bundle: &Bundle,
    series: &str,
    selected: &[String],
) -> Result<Selection> {
    let mut sel = Selection::default();
    for name in selected {
        let component = reg.component(name)?;
        let scope = component_scope(component, series);
        let key = ComponentOptionKey {
            component: name.clone(),
            scope,
        };
        let Some(options) = bundle.component_options.get(&key) else {
            continue;
        };
        let spec = build_spec(reg, component, bundle, options, series)?;
        sel.per_component.insert(name.clone(), spec);
    }
    Ok(sel)
}

fn build_spec(
    reg: &Registry,
    component: &crate::recipe::Target,
    bundle: &Bundle,
    options: &ResolvedComponentOptions,
    series: &str,
) -> Result<ComponentSpec> {
    let name = &component.name;
    let mut spec = ComponentSpec::default();

    if let Some((mode, origin)) = &options.mode {
        if !component.modes.iter().any(|m| m == mode) {
            bail!(
                "{} 里 component:{name} 不支持 mode={mode}（支持：{}）",
                origin.label(),
                component.modes.join(",")
            );
        }
        reg.product_mode(component, mode)?;
        spec.mode = Some(mode.clone());
    }

    for (f, origin) in &options.declared_features {
        if !component.features.contains_key(f) {
            let available: Vec<&str> = component.features.keys().map(String::as_str).collect();
            let hint = if available.is_empty() {
                "无".to_owned()
            } else {
                available.join(", ")
            };
            bail!(
                "{} 里 component:{name} 没有 feature {f}（可用：{hint}）",
                origin.label()
            );
        }
    }
    let mut features = BTreeSet::new();
    for (f, origin) in &options.features {
        match crate::recipe::feature_available(reg, component, f)? {
            crate::recipe::FeatureAvailability::Available => {}
            crate::recipe::FeatureAvailability::Unavailable { reason } => {
                eprintln!("注意: {} 丢弃 {reason}", origin.label());
                continue;
            }
        }
        features.insert(f.clone());
    }
    spec.features = Some(features);

    for (dep, (feats, origin)) in &options.deps {
        if !component.dep_configure.contains_key(dep) {
            let available: Vec<&str> = component.dep_configure.keys().map(String::as_str).collect();
            let hint = if available.is_empty() {
                "无".to_owned()
            } else {
                available.join(", ")
            };
            bail!(
                "{} 里 component:{name} 没有依赖集成 dep:{dep}（可写：{hint}）",
                origin.label()
            );
        }
        let target =
            reg.get(&format!("dep:{dep}"))
                .ok_or_else(|| match reg.dep_line_hint(dep) {
                    Some(hint) => {
                        anyhow!("component:{name} 的 dep:{dep} 没有绑定版本线；{hint}")
                    }
                    None => anyhow!("component:{name} 的 dep:{dep} 指向不存在的依赖"),
                })?;
        let mut available = Vec::new();
        for f in feats {
            if !target.features.contains_key(f) {
                let hint: Vec<&str> = target.features.keys().map(String::as_str).collect();
                let hint = if hint.is_empty() {
                    "无".to_owned()
                } else {
                    hint.join(", ")
                };
                bail!(
                    "{} 里 dep:{dep}（{}@{}）没有 feature {f}（可用：{hint}）",
                    origin.label(),
                    target.package,
                    target.line
                );
            }
            match crate::recipe::feature_available(reg, target, f)? {
                crate::recipe::FeatureAvailability::Available => {}
                crate::recipe::FeatureAvailability::Unavailable { reason } => {
                    eprintln!("注意: {} 丢弃 {reason}", origin.label());
                    continue;
                }
            }
            available.push(f.clone());
        }
        if !available.is_empty() {
            spec.deps.insert(dep.clone(), available);
        }
    }

    for (target_name, (feats, origin)) in &options.component_deps {
        if !component.component_configure.contains_key(target_name) {
            let available: Vec<&str> = component
                .component_configure
                .keys()
                .map(String::as_str)
                .collect();
            let hint = if available.is_empty() {
                "无".to_owned()
            } else {
                available.join(", ")
            };
            bail!(
                "{} 里 component:{name} 没有组件依赖集成 component:{target_name}（可写：{hint}）",
                origin.label()
            );
        }
        let target = reg.component(target_name).map_err(|_| {
            anyhow!(
                "{} 里 component:{name} 的 component:{target_name} 指向不存在的组件",
                origin.label()
            )
        })?;
        let mut available = Vec::new();
        for f in feats {
            if !target.features.contains_key(f) {
                let hint: Vec<&str> = target.features.keys().map(String::as_str).collect();
                let hint = if hint.is_empty() {
                    "无".to_owned()
                } else {
                    hint.join(", ")
                };
                bail!(
                    "{} 里 component:{target_name} 没有 feature {f}（可用：{hint}）",
                    origin.label()
                );
            }
            match crate::recipe::feature_available(reg, target, f)? {
                crate::recipe::FeatureAvailability::Available => {}
                crate::recipe::FeatureAvailability::Unavailable { reason } => {
                    eprintln!("注意: {} 丢弃 {reason}", origin.label());
                    continue;
                }
            }
            available.push(f.clone());
        }
        spec.component_deps.insert(target_name.clone(), available);
    }
    let _ = (bundle, series);
    Ok(spec)
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::path::PathBuf;

    fn dir() -> PathBuf {
        PathBuf::from(env!("CARGO_MANIFEST_DIR")).join("recipes")
    }

    fn repo_root() -> PathBuf {
        PathBuf::from(env!("CARGO_MANIFEST_DIR"))
    }

    fn ctx() -> PlatformContext {
        PlatformContext::current().unwrap()
    }

    fn package_parts() -> (
        crate::package::Resources,
        crate::package::PackageIndex,
        Catalog,
        Vec<RecipeMeta>,
    ) {
        let resources = crate::package::Resources::discover(&repo_root()).unwrap();
        let (packages, sources) = resources.load().unwrap();
        let catalog = sources.to_catalog();
        let ctx = PlatformContext::default();
        let metas = crate::recipe::load_package_metas(
            &resources.packages_root,
            &packages,
            &catalog,
            &crate::recipe::DeclarationCache::default(),
            &ctx,
        )
        .unwrap();
        (resources, packages, catalog, metas)
    }

    fn catalog() -> Catalog {
        package_parts().2
    }

    fn metas() -> Vec<RecipeMeta> {
        package_parts().3
    }

    fn load_package_bundle(product: &str, series: &str) -> Bundle {
        let (resources, packages, _, metas) = package_parts();
        let ctx = PlatformContext::default();
        let index = ProductBundleIndex::load(&resources.root, &packages).unwrap();
        let entry = index.resolve(product, series).unwrap();
        BundleLayers::load_package(&resources.root, entry, &packages, &metas, &ctx)
            .unwrap()
            .effective(&ctx)
            .unwrap()
    }

    fn load_text(name: &str, body: &str) -> Result<Bundle> {
        let path = temp_path(name);
        std::fs::write(&path, body).unwrap();
        let result = Bundle::load(&path);
        let _ = std::fs::remove_file(&path);
        result
    }

    fn load_err(name: &str, body: &str) -> String {
        load_text(name, body).unwrap_err().to_string()
    }

    fn temp_path(name: &str) -> PathBuf {
        std::env::temp_dir().join(format!("phprt-bundle-{name}-{}", std::process::id()))
    }

    #[test]
    fn lua_nginx_module_matches_its_lua_resty_core_pin() {
        // resty.core 用相等判断校验 ngx_lua 版本（不是 >=）：lua-resty-core
        // 0.1.32 只接受 lua-nginx-module 0.10.29。两条线必须一起升；
        // `catalog update` 只加一边时这里会失败，提醒先确认新的 resty.core
        // 接受哪个 ngx_lua 版本，再同时改 catalog 和 recipe 的 LINES。
        let catalog = catalog();
        assert_eq!(
            catalog.get("lua-resty-core", "0.1").unwrap().version,
            "0.1.32"
        );
        assert_eq!(
            catalog
                .get("nginx-lua-nginx-module", "0.10")
                .unwrap()
                .version,
            "0.10.29"
        );
    }

    fn header(product: &str, series: &str) -> String {
        format!(
            "[product]\nproduct = \"{product}\"\nseries = \"{series}\"\npackage_name = \"{product}\"\ntag = \"default\"\n"
        )
    }

    #[test]
    fn strip_policy_merges_platform_default_and_product_override() {
        let root = std::env::temp_dir().join(format!("phprt-bundle-strip-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&root);
        std::fs::create_dir_all(root.join("bundles/php")).unwrap();
        std::fs::write(
            root.join("bundles/defaults.toml"),
            r#"
[build_environment.strip]
enabled = true

[build_environment.strip.gnu]
executable_args = "--strip-debug"
shared_library_args = "--strip-unneeded"
static_library_args = "--strip-debug"
"#,
        )
        .unwrap();
        std::fs::write(
            root.join("bundles/php/8.5.toml"),
            format!(
                "{}[product_build.strip]\nenabled = false\n\n[product_build.strip.gnu]\nexecutable_args = \"--strip-debug\"\n",
                header("php", "8.5")
            ),
        )
        .unwrap();
        let ctx = ctx();
        let metas = metas();
        let layers = BundleLayers::load(&root, "php", "8.5", &metas, &ctx).unwrap();
        let bundle = layers.effective(&ctx).unwrap();
        assert!(bundle.build_environment_strip.enabled);
        assert_eq!(
            bundle.build_environment_strip.gnu.executable_args,
            "--strip-debug"
        );
        assert_eq!(
            bundle.build_environment_strip.gnu.shared_library_args,
            "--strip-unneeded"
        );
        assert!(!bundle.product_strip.enabled);
        assert_eq!(bundle.product_strip.gnu.executable_args, "--strip-debug");
        assert_eq!(
            bundle.product_strip.gnu.shared_library_args,
            "--strip-unneeded"
        );

        // Product 不声明时使用 Platform 完整默认值。
        std::fs::write(root.join("bundles/php/8.5.toml"), header("php", "8.5")).unwrap();
        let layers = BundleLayers::load(&root, "php", "8.5", &metas, &ctx).unwrap();
        let bundle = layers.effective(&ctx).unwrap();
        assert_eq!(bundle.product_strip, bundle.build_environment_strip);
        let _ = std::fs::remove_dir_all(&root);
    }

    #[test]
    fn strip_policy_rejects_invalid_fields_and_args() {
        for (name, extra, needle) in [
            (
                "bad-tool",
                "[product_build.strip.gnu]\nllvm = \"x\"\n",
                "未知字段 llvm",
            ),
            (
                "bad-arg",
                "[product_build.strip]\n[product_build.strip.gnu]\nexecutable_args = \"--nope\"\n",
                "不支持的 GNU strip 选项",
            ),
            (
                "empty-arg",
                "[product_build.strip.gnu]\nexecutable_args = \"  \"\n",
                "不能为空",
            ),
            (
                "wrong-layer",
                "[build_environment.strip]\nenabled = true\n",
                "只写在 Platform Bundle",
            ),
            (
                "bad-enabled",
                "[product_build.strip]\nenabled = \"yes\"\n",
                "必须是布尔值",
            ),
            ("empty-strip", "[product_build.strip]\n", "不能为空"),
            ("empty-gnu", "[product_build.strip.gnu]\n", "不能为空"),
        ] {
            let body = format!("{}\n{extra}", header("php", "8.5"));
            let err = load_err(name, &body);
            assert!(err.contains(needle), "{name}: {err}");
        }

        let path = temp_path("bad-global-strip");
        std::fs::write(&path, "[build_environment.strip.llvm]\nenabled = true\n").unwrap();
        let err = parse_layer(
            &path,
            read_required(&path).unwrap(),
            BundleLayer::Global,
            &ctx(),
            None,
            None,
        )
        .unwrap_err()
        .to_string();
        assert!(err.contains("未知字段 enabled"), "{err}");
        let _ = std::fs::remove_file(&path);
    }

    #[test]
    fn default_components_and_component_options_are_scoped() {
        let bundle = load_package_bundle("php", "8.5");
        assert!(bundle.default_components.contains("openssl"));
        assert!(bundle.default_components.contains("curl"));
        assert!(!bundle.default_components.contains("gd"));
        assert_eq!(bundle.component_lines["swoole"], "6.2");
        assert_eq!(bundle.dep_lines["openssl"], "3.5");
        assert!(!bundle.component_lines.contains_key("openssl"));

        let openssl = bundle
            .component_options_for("openssl", "8.5")
            .expect("openssl 默认配置");
        assert!(openssl.features.contains_key("argon2"));

        let gd = bundle
            .component_options_for("gd", "8.5")
            .expect("gd 默认配置");
        assert_eq!(
            gd.features.keys().cloned().collect::<Vec<_>>(),
            vec!["freetype", "jpeg", "webp"]
        );
        assert_eq!(
            bundle.dep_line_origin("openssl").unwrap().source,
            BundleLayer::Series
        );
        // Platform Bundle 的 dep_options 合并进有效配置。
        assert!(
            bundle
                .dep_options
                .keys()
                .any(|key| key.slot == "libzip" && key.line == "1.12")
        );
    }

    #[test]
    fn sapi_default_is_read() {
        let bundle = load_package_bundle("php", "8.5");
        assert_eq!(
            bundle.domain.get("sapi"),
            Some(&toml::Value::Table(toml::Table::from_iter([(
                "default".to_owned(),
                toml::Value::Array(vec![toml::Value::String("cli".to_owned())])
            )])))
        );
    }

    #[test]
    fn php_variant_sapi_entry_override_is_read() {
        let (resources, packages, _, metas) = package_parts();
        let ctx = PlatformContext::default();
        let index = ProductBundleIndex::load(&resources.root, &packages).unwrap();
        let entry = index.resolve("php-zts-embed", "8.6").unwrap();
        let bundle = BundleLayers::load_package(&resources.root, entry, &packages, &metas, &ctx)
            .unwrap()
            .effective(&ctx)
            .unwrap();
        let sapi = bundle.domain.get("sapi").unwrap().as_table().unwrap();
        assert_eq!(
            sapi.get("entry").and_then(toml::Value::as_str),
            Some("myphp-zts-{series}")
        );
        let default = load_package_bundle("php", "8.6");
        let sapi = default.domain.get("sapi").unwrap().as_table().unwrap();
        assert!(!sapi.contains_key("entry"));
    }

    #[test]
    fn features_are_names_without_duplicates() {
        let ok = format!("{}features = [\"xcrypt\"]\n", header("nginx", "1.29"));
        assert_eq!(
            load_text("features", &ok).unwrap().features,
            vec!["xcrypt".to_owned()]
        );
        let dup = format!(
            "{}features = [\"xcrypt\", \"xcrypt\"]\n",
            header("nginx", "1.29")
        );
        assert!(load_err("features-dup", &dup).contains("重复"));
        let empty = format!("{}features = [\"\"]\n", header("nginx", "1.29"));
        assert!(load_err("features-empty", &empty).contains("空名字"));
        let bad = format!("{}features = \"xcrypt\"\n", header("nginx", "1.29"));
        assert!(load_err("features-type", &bad).contains("必须是数组"));
    }

    #[test]
    fn dep_options_are_parsed_and_validated() {
        let body = format!(
            "{}\n[deps]\nlibxcrypt = \"4.5\"\n[dep_options.libxcrypt.\"4.5\"]\nvariant = \"static\"\nfeatures = [\"x\"]\n",
            header("nginx", "1.29")
        );
        let bundle = load_text("dep-options", &body).unwrap();
        let key = crate::options::DepOptionKey {
            slot: "libxcrypt".into(),
            package: "libxcrypt".into(),
            line: "4.5".into(),
        };
        let options = &bundle.dep_options[&key];
        assert_eq!(options.variant.as_ref().unwrap().0, "static");
        assert!(options.features.contains_key("x"));

        for (name, body, needle) in [
            (
                "dep-variants-bad",
                format!(
                    "{}\n[dep_options.libxcrypt.\"4.5\"]\nvariant = \"dynamic\"\n",
                    header("nginx", "1.29")
                ),
                "只能是 shared / static",
            ),
            (
                "dep-variants-type",
                format!(
                    "{}\n[dep_options.libxcrypt.\"4.5\"]\nvariant = 1\n",
                    header("nginx", "1.29")
                ),
                "必须是字符串",
            ),
            (
                "dep-scope-bad",
                format!(
                    "{}\n[dep_options.libxcrypt.\"@4.5\"]\nvariant = \"static\"\n",
                    header("nginx", "1.29")
                ),
                "作用域",
            ),
        ] {
            let err = load_err(name, &body);
            assert!(err.contains(needle), "{name}: {err}");
        }
    }

    #[test]
    fn old_dsl_is_rejected_with_migration_hints() {
        for (name, extra, needle) in [
            (
                "old-dep-features",
                "[dep_features]\nlibcurl = [\"ssl\"]\n",
                "dep_options",
            ),
            (
                "old-dep-variants",
                "[dep_variants]\nlibxcrypt = \"static\"\n",
                "dep_options",
            ),
            (
                "old-component-presets",
                "[component_presets]\ngd = { features = [\"jpeg\"] }\n",
                "component_options",
            ),
            (
                "old-default-inline",
                "[default_components]\nffi = { mode = \"shared\" }\n",
                "component_options",
            ),
        ] {
            let body = format!("{}\n{extra}", header("php", "8.5"));
            let err = load_err(name, &body);
            assert!(err.contains(needle), "{name}: {err}");
        }
        let top_components = format!("swoole = \"6.3\"\n{}", header("php", "8.5"));
        let err = load_err("old-top-component", &top_components);
        assert!(err.contains("[components]"), "{err}");
        let top_features = "product = \"php\"\nseries = \"8.5\"\npackage_name = \"php\"\ntag = \"default\"\nfeatures = [\"x\"]\n";
        let err = load_err("old-top-header", top_features);
        assert!(err.contains("[product]"), "{err}");
    }

    #[test]
    fn component_options_parse_fields_and_reject_bad_values() {
        let body = format!(
            "{}\n[components]\nswoole = \"6.3\"\n[component_options.swoole.\"6.3\"]\nmode = \"shared\"\nfeatures = [\"cares\", \"-pgsql\"]\ndeps = {{ liburing = [\"a\", \"b\"] }}\ncomponent_deps = {{ gd = [] }}\n",
            header("php", "8.6")
        );
        let bundle = load_text("component-options", &body).unwrap();
        let key = crate::options::ComponentOptionKey {
            component: "swoole".into(),
            scope: "6.3".into(),
        };
        let options = &bundle.component_options[&key];
        assert_eq!(options.mode.as_ref().unwrap().0, "shared");
        assert!(options.features.contains_key("cares"));
        assert!(!options.features.contains_key("pgsql"));
        assert_eq!(
            options.deps["liburing"].0,
            vec!["a".to_owned(), "b".to_owned()]
        );
        assert!(options.component_deps["gd"].0.is_empty());

        for (extra, needle) in [
            ("bogus = 1", "未知字段 bogus"),
            ("features = [\"a\", \"-a\"]", "不能同时开关"),
            ("features = [\"...\", \"a\"]", "不再用 ..."),
            ("features = []", "清空写 [\"-*\"]"),
            ("deps = { liburing = [\"...\"] }", "只接受 feature 名"),
            ("component_deps = { gd = [\"...\"] }", "只接受 feature 名"),
            ("mode = \"\"", "不能为空"),
        ] {
            let body = format!(
                "{}\n[component_options.gd.\"8.6\"]\n{extra}\n",
                header("php", "8.6")
            );
            let err = load_err("component-options-bad", &body);
            assert!(err.contains(needle), "{extra}: {err}");
        }
    }

    #[test]
    fn old_targets_section_names_the_new_one() {
        let body = format!("{}[targets]\ndefault = [\"cli\"]\n", header("php", "8.5"));
        let err = load_err("targets", &body);
        assert!(err.contains("[sapi]"), "{err}");
    }

    #[test]
    fn domain_sections_are_kept_as_tables() {
        let body = format!(
            "{}[sapi]\ndefault = [\"cli\"]\n[thread_safety]\ndefault = \"nts\"\n",
            header("php", "8.5")
        );
        let bundle = load_text("domain", &body).unwrap();
        assert!(bundle.domain.contains_key("sapi"));
        assert!(bundle.domain.contains_key("thread_safety"));
    }

    #[test]
    fn line_values_must_be_strings() {
        let body = format!("{}[components]\nopenssl = 1\n", header("php", "8.5"));
        let err = load_err("line", &body);
        assert!(err.contains("必须是版本线字符串"), "{err}");
    }

    #[test]
    fn deps_values_must_be_lines() {
        let body = format!(
            "{}[deps]\nopenssl = {{ line = \"3.5\" }}\n",
            header("php", "8.5")
        );
        let err = load_err("deps", &body);
        assert!(err.contains("[deps]"), "{err}");
    }

    #[test]
    fn bundle_pin_is_parsed_for_deps_and_components() {
        let body = format!(
            "{}[components]\nswoole = {{ version = \"6.2\", pin = \"6.2.5\" }}\n\n[deps.luajit]\nversion = \"2.1\"\npin = \"2.1-20261107\"\n",
            header("php", "8.5")
        );
        let bundle = load_text("pin-ok", &body).unwrap();
        assert_eq!(bundle.component_lines["swoole"], "6.2");
        assert_eq!(bundle.component_pins["swoole"], "6.2.5");
        assert_eq!(bundle.dep_lines["luajit"], "2.1");
        assert_eq!(bundle.dep_pins["luajit"], "2.1-20261107");
        assert!(!bundle.component_pins.contains_key("openssl"));
    }

    #[test]
    fn bundle_pin_rejects_bad_tables() {
        for (name, body, expected) in [
            (
                "pin-type",
                format!(
                    "{}[deps]\nluajit = {{ version = \"2.1\", pin = 1 }}\n",
                    header("php", "8.5")
                ),
                "pin 必须是版本字符串",
            ),
            (
                "pin-no-version",
                format!(
                    "{}[deps]\nluajit = {{ pin = \"2.1-20261107\" }}\n",
                    header("php", "8.5")
                ),
                "缺少 version",
            ),
            (
                "pin-empty",
                format!(
                    "{}[deps]\nluajit = {{ version = \"2.1\", pin = \"\" }}\n",
                    header("php", "8.5")
                ),
                "pin 不能为空",
            ),
            (
                "pin-unknown",
                format!(
                    "{}[deps]\nluajit = {{ version = \"2.1\", line = \"x\" }}\n",
                    header("php", "8.5")
                ),
                "只支持 version、pin",
            ),
            (
                "component-pin-unknown",
                format!(
                    "{}[components]\nswoole = {{ version = \"6.2\", pin = \"6.2.5\", extra = 1 }}\n",
                    header("php", "8.5")
                ),
                "只支持 version、pin",
            ),
        ] {
            let err = load_err(name, &body);
            assert!(err.contains(expected), "{name}: {err}");
        }
    }

    #[test]
    fn bundle_pin_follows_layer_priority() {
        let root =
            std::env::temp_dir().join(format!("phprt-bundle-pin-layers-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&root);
        std::fs::create_dir_all(root.join("bundles/php")).unwrap();
        std::fs::write(
            root.join("bundles/defaults.toml"),
            "[deps.luajit]\nversion = \"2.1\"\npin = \"2.1-20261101\"\n",
        )
        .unwrap();
        std::fs::write(
            root.join("bundles/php/8.5.toml"),
            format!(
                "{}[deps.luajit]\nversion = \"2.1\"\npin = \"2.1-20261107\"\n",
                header("php", "8.5")
            ),
        )
        .unwrap();
        let ctx = ctx();
        let metas = metas();
        let layers = BundleLayers::load(&root, "php", "8.5", &metas, &ctx).unwrap();
        let bundle = layers.effective(&ctx).unwrap();
        assert_eq!(bundle.dep_pins["luajit"], "2.1-20261107");

        std::fs::write(
            root.join("bundles/php/8.5.toml"),
            format!("{}[deps]\nluajit = \"2.1\"\n", header("php", "8.5")),
        )
        .unwrap();
        let layers = BundleLayers::load(&root, "php", "8.5", &metas, &ctx).unwrap();
        let bundle = layers.effective(&ctx).unwrap();
        assert_eq!(bundle.dep_lines["luajit"], "2.1");
        assert!(!bundle.dep_pins.contains_key("luajit"));
        let _ = std::fs::remove_dir_all(&root);
    }

    #[test]
    fn default_components_must_be_the_last_table() {
        let body = format!(
            "{}[default_components]\ncurl = {{}}\n\n[sapi]\ndefault = [\"cli\"]\n",
            header("nginx", "1.29")
        );
        let err = load_err("default-last", &body);
        assert!(err.contains("[default_components]"), "{err}");
        assert!(err.contains("最后一个表"), "{err}");
    }

    #[test]
    fn unknown_default_component_field_is_an_error() {
        let body = format!(
            "{}[default_components]\ncurl = {{ dep = {{ libcurl = [\"ssl\"] }} }}\n",
            header("php", "8.5")
        );
        let err = load_err("unknown", &body);
        assert!(err.contains("[default_components]"), "{err}");
        assert!(err.contains("component_options"), "{err}");
    }

    #[test]
    fn target_table_is_parsed_and_stays_out_of_domain() {
        let body = format!(
            "{}[sapi]\ndefault = [\"cli\"]\n[target.'cfg(target_os = \"linux\")'.deps]\nopenssl = \"3.5\"\n[target.\"x86_64-unknown-linux-gnu\".default_components]\ngd = {{}}\n[target.\"x86_64-unknown-linux-gnu\".component_options.gd.\"8.5\"]\nmode = \"shared\"\n",
            header("php", "8.5")
        );
        let bundle = load_text("target-ok", &body).unwrap();
        assert!(!bundle.domain.contains_key("target"));
        assert!(bundle.domain.contains_key("sapi"));
        assert_eq!(bundle.dep_lines["openssl"], "3.5");
        assert_eq!(
            bundle.dep_line_origin("openssl").unwrap().source,
            BundleLayer::Series
        );
        if cfg!(target_arch = "x86_64") && cfg!(target_os = "linux") {
            assert!(bundle.default_components.contains("gd"));
            let key = crate::options::ComponentOptionKey {
                component: "gd".into(),
                scope: "8.5".into(),
            };
            assert_eq!(
                bundle.component_options[&key].mode.as_ref().unwrap().0,
                "shared"
            );
        }
    }

    #[test]
    fn target_table_of_another_platform_still_validates() {
        let header = header("php", "8.5");
        for (name, extra, needle) in [
            (
                "target-unknown-field",
                "[target.'cfg(target_os = \"macos\")'.bogus]\nx = 1\n",
                "未知字段 bogus",
            ),
            (
                "target-bad-syntax",
                "[target.'cfg(target_os = \"linux\"'.deps]\nopenssl = \"3.5\"\n",
                "平台表达式不合法",
            ),
            (
                "target-section-key",
                "[target.'cfg(target_os = \"linux\")'.sapi]\nlist = [\"cli\"]\n",
                "只支持 default",
            ),
            (
                "target-unknown-section",
                "[target.'cfg(target_os = \"linux\")'.modules]\ndefault = [\"http_ssl\"]\n",
                "未知字段 modules",
            ),
        ] {
            let body = format!("{header}\n{extra}");
            let err = load_err(name, &body);
            assert!(err.contains(needle), "{name}: {err}");
        }
        let body =
            format!("{header}\n[target.'cfg(target_env = \"gnu\")'.deps]\nopenssl = \"3.5\"\n");
        let err = load_err("target-bad-cfg", &body);
        assert!(err.contains("未知 cfg key `target_env`"), "{err}");
        assert!(
            err.contains("[target.'cfg(target_env = \"gnu\")']"),
            "{err}"
        );
    }

    #[test]
    fn global_bundle_rejects_product_fields() {
        let path = temp_path("global-product");
        let ctx = ctx();
        for body in [
            "product = \"php\"\n",
            "swoole = \"6.2\"\n",
            "[default_components]\ngd = {}\n",
        ] {
            std::fs::write(&path, body).unwrap();
            let err = parse_layer(
                &path,
                read_required(&path).unwrap(),
                BundleLayer::Global,
                &ctx,
                None,
                None,
            )
            .unwrap_err()
            .to_string();
            assert!(err.contains("不是全局 Bundle 允许的字段"), "{err}");
        }
        let _ = std::fs::remove_file(&path);
    }

    #[test]
    fn global_target_only_allows_deps_and_dep_options() {
        let path = temp_path("global-target");
        std::fs::write(
            &path,
            r#"
[deps]
openssl = "3.5"
[dep_options.zlib."1.3"]
features = ["x"]
[target.'cfg(target_os = "linux")'.deps]
zlib = "1.3"
"#,
        )
        .unwrap();
        let ctx = ctx();
        let raw = read_required(&path).unwrap();
        let parsed = parse_layer(&path, raw, BundleLayer::Global, &ctx, None, None).unwrap();
        let _ = std::fs::remove_file(&path);
        assert_eq!(parsed.deps["openssl"], "3.5");
        assert_eq!(parsed.target.len(), 1);
        assert_eq!(parsed.dep_options.len(), 1);

        let path = temp_path("global-target-component");
        std::fs::write(
            &path,
            r#"
[target.'cfg(target_os = "linux")'.default_components]
gd = {}
"#,
        )
        .unwrap();
        let err = parse_layer(
            &path,
            read_required(&path).unwrap(),
            BundleLayer::Global,
            &ctx,
            None,
            None,
        )
        .unwrap_err()
        .to_string();
        let _ = std::fs::remove_file(&path);
        assert!(err.contains("未知字段 default_components"), "{err}");
    }

    #[test]
    fn missing_product_is_reported() {
        let err = load_err("no-product", "features = []\n");
        assert!(err.contains("[product]"), "{err}");
    }

    #[test]
    fn product_layer_must_match_its_directory() {
        let path = temp_path("product-mismatch");
        std::fs::write(&path, header("nginx", "8.5")).unwrap();
        let ctx = ctx();
        let err = parse_layer(
            &path,
            read_required(&path).unwrap(),
            BundleLayer::Product,
            &ctx,
            Some("php"),
            None,
        )
        .unwrap_err()
        .to_string();
        let _ = std::fs::remove_file(&path);
        assert!(err.contains("与目录 php 不一致"), "{err}");
    }

    #[test]
    fn layers_merge_in_fixed_priority_order() {
        let root = std::env::temp_dir().join(format!("phprt-bundle-layers-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&root);
        std::fs::create_dir_all(root.join("bundles/php")).unwrap();
        std::fs::write(
            root.join("bundles/defaults.toml"),
            "[deps]\nopenssl = \"3.0\"\nzlib = \"1.3\"\n",
        )
        .unwrap();
        std::fs::write(
            root.join("bundles/php/defaults.toml"),
            format!("{}[deps]\nopenssl = \"3.5\"\n", header("php", "8.5")),
        )
        .unwrap();
        std::fs::write(
            root.join("bundles/php/8.5.toml"),
            format!("{}[deps]\nopenssl = \"4.0\"\n", header("php", "8.5")),
        )
        .unwrap();

        let ctx = ctx();
        let metas = metas();
        let layers = BundleLayers::load(&root, "php", "8.5", &metas, &ctx).unwrap();
        let bundle = layers.effective(&ctx).unwrap();
        assert_eq!(bundle.product, "php");
        assert_eq!(bundle.dep_lines["openssl"], "4.0");
        assert_eq!(
            bundle.dep_line_origin("openssl").unwrap().source,
            BundleLayer::Series
        );
        assert_eq!(bundle.dep_lines["zlib"], "1.3");
        assert_eq!(
            bundle.dep_line_origin("zlib").unwrap().source,
            BundleLayer::Global
        );
        let err = BundleLayers::load(&root, "php", "9.9", &metas, &ctx)
            .unwrap_err()
            .to_string();
        assert!(err.contains("读不到"), "{err}");
        let _ = std::fs::remove_dir_all(&root);
    }

    #[test]
    fn product_defaults_missing_is_an_empty_layer() {
        let root =
            std::env::temp_dir().join(format!("phprt-bundle-noproduct-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&root);
        std::fs::create_dir_all(root.join("bundles/php")).unwrap();
        std::fs::write(
            root.join("bundles/php/8.5.toml"),
            format!("{}[deps]\nopenssl = \"3.5\"\n", header("php", "8.5")),
        )
        .unwrap();
        let ctx = ctx();
        let metas = metas();
        let layers = BundleLayers::load(&root, "php", "8.5", &metas, &ctx).unwrap();
        assert!(layers.product.is_none());
        let bundle = layers.effective(&ctx).unwrap();
        assert_eq!(bundle.dep_lines["openssl"], "3.5");
        validate_product_defaults(&root, "php", &metas, &catalog(), &ctx).unwrap();
        let _ = std::fs::remove_dir_all(&root);
    }

    #[test]
    fn target_conflicts_inside_one_layer_are_reported() {
        let body = format!(
            "{}\n[target.'cfg(target_os = \"linux\")'.deps]\nopenssl = \"3.5\"\n[target.'cfg(unix)'.deps]\nopenssl = \"4.0\"\n",
            header("php", "8.5")
        );
        let err = load_err("target-conflict", &body);
        assert!(err.contains("多个 [target...] 冲突"), "{err}");
        assert!(err.contains("deps.openssl"), "{err}");
        assert!(err.contains("3.5"), "{err}");
        assert!(err.contains("4.0"), "{err}");
    }

    #[test]
    fn target_lists_and_scalars_conflict_only_within_a_layer() {
        let body = format!(
            "{}\n[target.'cfg(target_os = \"linux\")'.sapi]\ndefault = [\"cli\"]\n[target.'cfg(unix)'.sapi]\ndefault = [\"fpm\"]\n",
            header("php", "8.5")
        );
        let err = load_err("target-domain-conflict", &body);
        assert!(err.contains("sapi.default"), "{err}");

        let body = format!(
            "{}\n[target.'cfg(target_os = \"linux\")'.dep_options.libxcrypt.\"4.5\"]\nvariant = \"shared\"\n[target.'cfg(unix)'.dep_options.libxcrypt.\"4.5\"]\nvariant = \"static\"\n",
            header("nginx", "1.29")
        );
        let err = load_err("target-variant-conflict", &body);
        assert!(err.contains("variant"), "{err}");
        assert!(err.contains("shared"), "{err}");
        assert!(err.contains("static"), "{err}");
    }

    #[test]
    fn cross_layer_target_tables_override_without_conflict() {
        let root = std::env::temp_dir().join(format!("phprt-bundle-cross-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&root);
        std::fs::create_dir_all(root.join("bundles/php")).unwrap();
        std::fs::write(
            root.join("bundles/defaults.toml"),
            "[target.'cfg(target_os = \"linux\")'.deps]\nopenssl = \"3.0\"\n",
        )
        .unwrap();
        std::fs::write(
            root.join("bundles/php/8.5.toml"),
            format!(
                "{}\n[target.'cfg(target_os = \"linux\")'.deps]\nopenssl = \"4.0\"\n",
                header("php", "8.5")
            ),
        )
        .unwrap();
        let ctx = ctx();
        let metas = metas();
        let bundle = BundleLayers::load(&root, "php", "8.5", &metas, &ctx)
            .unwrap()
            .effective(&ctx)
            .unwrap();
        assert_eq!(bundle.dep_lines["openssl"], "4.0");
        let _ = std::fs::remove_dir_all(&root);
    }

    #[test]
    fn cross_layer_component_and_dep_options_merge() {
        let root =
            std::env::temp_dir().join(format!("phprt-bundle-options-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&root);
        std::fs::create_dir_all(root.join("bundles/php")).unwrap();
        std::fs::write(
            root.join("bundles/php/defaults.toml"),
            format!(
                "{}[component_options.gd.\"8.5\"]\nfeatures = [\"jpeg\"]\nmode = \"shared\"\ndeps = {{ libzip = [\"encryption\"], zlib = [\"a\"] }}\n[dep_options.zlib.\"1.3\"]\nfeatures = [\"ssl\", \"zlib\"]\nvariant = \"shared\"\n",
                header("php", "8.5")
            ),
        )
        .unwrap();
        std::fs::write(
            root.join("bundles/php/8.5.toml"),
            format!(
                "{}[component_options.gd.\"8.5\"]\nfeatures = [\"webp\", \"-jpeg\"]\nmode = \"static\"\ndeps = {{ libzip = [\"x\"], zlib = [] }}\n[dep_options.zlib.\"1.3\"]\nfeatures = [\"nghttp2\"]\nvariant = \"static\"\n",
                header("php", "8.5")
            ),
        )
        .unwrap();
        let ctx = ctx();
        let metas = metas();
        let bundle = BundleLayers::load(&root, "php", "8.5", &metas, &ctx)
            .unwrap()
            .effective(&ctx)
            .unwrap();
        let gd = bundle.component_options_for("gd", "8.5").unwrap();
        assert_eq!(gd.mode.as_ref().unwrap().0, "static");
        assert_eq!(
            gd.features.keys().cloned().collect::<Vec<_>>(),
            vec!["webp"]
        );
        assert_eq!(gd.deps["libzip"].0, vec!["x".to_owned()]);
        assert!(!gd.deps.contains_key("zlib"));
        let dep_key = crate::options::DepOptionKey {
            slot: "zlib".into(),
            package: "zlib".into(),
            line: "1.3".into(),
        };
        let options = &bundle.dep_options[&dep_key];
        assert_eq!(options.variant.as_ref().unwrap().0, "static");
        assert_eq!(
            options.features.keys().cloned().collect::<Vec<_>>(),
            vec!["nghttp2", "ssl", "zlib"]
        );
    }

    #[test]
    fn all_product_series_comes_from_recipe_meta() {
        let metas = metas();
        let php = crate::recipe::all_product_series(&metas, "php").unwrap();
        assert!(php.contains(&"8.5".to_owned()), "{php:?}");
        let mut sorted = php.clone();
        sorted.sort();
        assert_eq!(php, sorted, "结果按 series 排序");
        assert!(!php.iter().any(|s| s == "9.9"));
        let err = crate::recipe::all_product_series(&metas, "nope")
            .unwrap_err()
            .to_string();
        assert!(err.contains("没有找到产品 nope 的 recipe"), "{err}");
    }

    #[test]
    fn global_toolchain_linker_and_fallback_are_parsed() {
        let path = dir().join("bundles/defaults.toml");
        let ctx = ctx();

        let raw: toml::Table = toml::from_str(
            "[toolchain]\nlinker = \"mold\"\nlinker_fallback = [\"bfd\", \"system\"]\n",
        )
        .unwrap();
        let layer = parse_layer(&path, raw, BundleLayer::Global, &ctx, None, None).unwrap();
        let global = layer.into_global(&path);
        assert_eq!(global.linker.as_deref(), Some("mold"));
        assert_eq!(global.linker_fallback, ["bfd", "system"]);

        let raw: toml::Table = toml::from_str("[toolchain]\nlinker = \"system\"\n").unwrap();
        let layer = parse_layer(&path, raw, BundleLayer::Global, &ctx, None, None).unwrap();
        let global = layer.into_global(&path);
        assert_eq!(global.linker.as_deref(), Some("system"));
        assert!(global.linker_fallback.is_empty());
    }

    #[test]
    fn global_toolchain_rejects_bad_values() {
        let path = dir().join("bundles/defaults.toml");
        let ctx = ctx();
        let err = |body: &str| {
            let raw: toml::Table = toml::from_str(body).unwrap();
            parse_layer(&path, raw, BundleLayer::Global, &ctx, None, None)
                .unwrap_err()
                .to_string()
        };
        assert!(err("[toolchain]\nlinker = \"\"\n").contains("不能为空"));
        assert!(
            err("[toolchain]\nlinker_fallback = [\"bfd\"]\n").contains("没有 toolchain.linker")
        );
        assert!(
            err("[toolchain]\nlinker = \"system\"\nlinker_fallback = [\"bfd\"]\n")
                .contains("不允许")
        );
        assert!(
            err("[toolchain]\nlinker = \"mold\"\nlinker_fallback = [\"mold\"]\n")
                .contains("重复了首选")
        );
        assert!(
            err("[toolchain]\nlinker = \"mold\"\nlinker_fallback = [\"bfd\", \"bfd\"]\n")
                .contains("重复指定")
        );
        assert!(
            err("[toolchain]\nlinker = \"mold\"\nlinker_fallback = [\"system\", \"bfd\"]\n")
                .contains("最后一项")
        );

        let body = format!("{}[toolchain]\nlinker = \"mold\"\n", header("php", "8.5"));
        let raw: toml::Table = toml::from_str(&body).unwrap();
        let err = parse_layer(
            &path,
            raw,
            BundleLayer::Series,
            &ctx,
            Some("php"),
            Some("8.5"),
        )
        .unwrap_err()
        .to_string();
        assert!(err.contains("[toolchain]"), "{err}");
    }

    #[test]
    fn toolchain_merges_into_effective_bundle() {
        let root = std::env::temp_dir().join(format!("phprt-bundle-linker-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&root);
        std::fs::create_dir_all(root.join("bundles/php")).unwrap();
        std::fs::write(
            root.join("bundles/defaults.toml"),
            "[toolchain]\nlinker = \"mold\"\nlinker_fallback = [\"bfd\"]\n",
        )
        .unwrap();
        std::fs::write(root.join("bundles/php/8.5.toml"), header("php", "8.5")).unwrap();
        let ctx = ctx();
        let bundle = BundleLayers::load(&root, "php", "8.5", &[], &ctx)
            .unwrap()
            .effective(&ctx)
            .unwrap();
        assert_eq!(bundle.linker.as_deref(), Some("mold"));
        assert_eq!(bundle.linker_fallback, ["bfd"]);
        assert!(bundle.sources.contains_key("toolchain.linker"));
        assert!(bundle.sources.contains_key("toolchain.linker_fallback"));
        let _ = std::fs::remove_dir_all(&root);
    }

    fn index_fixture(name: &str) -> PathBuf {
        let root = std::env::temp_dir().join(format!("phprt-index-{name}-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&root);
        std::fs::create_dir_all(root.join("packages/product/php-8.5")).unwrap();
        std::fs::write(
            root.join("packages/product/php-8.5/package.toml"),
            r#"schema = 1
kind = "product"
name = "php"
series = "8.5"
version = "8.5.0"
recipe = "php.star"
"#,
        )
        .unwrap();
        std::fs::write(root.join("packages/product/php-8.5/php.star"), "").unwrap();
        std::fs::create_dir_all(root.join("bundles/product/php")).unwrap();
        std::fs::write(
            root.join("bundles/product/php/php@8.5.toml"),
            header("php", "8.5"),
        )
        .unwrap();
        root
    }

    fn index_of(root: &Path) -> Result<ProductBundleIndex> {
        let resources = crate::package::Resources::discover(root)?;
        let (packages, _) = resources.load()?;
        ProductBundleIndex::load(&resources.root, &packages)
    }

    #[test]
    fn product_bundle_index_collects_all_tags_and_resolves() {
        let (resources, packages, _, _) = package_parts();
        let index = ProductBundleIndex::load(&resources.root, &packages).unwrap();
        let php86 = index.filter("php", Some("8.6"));
        assert_eq!(php86.len(), 3);
        let tags: BTreeSet<&str> = php86.iter().map(|entry| entry.tag.as_str()).collect();
        assert_eq!(tags, BTreeSet::from(["default", "full-ext", "zts-embed"]));
        assert!(php86.iter().all(|entry| entry.package_name == "php"));
        let target = index.resolve("php-zts-embed", "8.6").unwrap();
        assert_eq!(target.tag, "zts-embed");
        assert_eq!(target.target_name, generate_target("php", "zts-embed"));
        assert_eq!(generate_target("php", "default"), "php");
        assert_eq!(generate_target("demo", "minimal"), "demo-minimal");
        assert_eq!(
            index.entries_by_target("php").len(),
            index
                .filter("php", None)
                .iter()
                .filter(|entry| entry.tag == "default")
                .count()
        );
        assert!(index.resolve("php-zts-embed", "8.5").is_err());
        assert!(index.resolve("php-8.6", "8.6").is_err());

        let root = index_fixture("happy");
        let index = index_of(&root).unwrap();
        assert_eq!(index.entries.len(), 1);
        assert_eq!(index.entries[0].target_name, "php");
        let _ = std::fs::remove_dir_all(&root);
    }

    #[test]
    fn product_bundle_header_rejects_legacy_fields_and_bad_identifiers() {
        let root = index_fixture("header");
        let bundle = root.join("bundles/product/php/php@8.5.toml");
        for (body, needle) in [
            (
                "[product]\nproduct = \"php\"\nseries = \"8.5\"\npackage_name = \"php\"\ntag = \"default\"\ndefault = true\n",
                "旧字段 default",
            ),
            (
                "product = \"php\"\nseries = \"8.5\"\npackage_name = \"php\"\ntag = \"default\"\n",
                "[product]",
            ),
            (
                "[product]\nproduct = \"php\"\nseries = \"8.5\"\npackage_name = \"php\"\ntag = \"default\"\nextra = 1\n",
                "未知字段 extra",
            ),
            (
                "[product]\nproduct = \"php\"\nseries = \"8.5\"\npackage_name = \"php\"\n",
                "缺少 tag",
            ),
            (
                "[product]\nproduct = \"php\"\nseries = \"8.5\"\npackage_name = \"php\"\ntag = \"Bad\"\n",
                "tag",
            ),
            (
                "[product]\nproduct = \"php\"\nseries = \"8.5\"\npackage_name = \"php\"\ntag = \"a--b\"\n",
                "tag",
            ),
            (
                "[product]\nproduct = \"php/bad\"\nseries = \"8.5\"\npackage_name = \"php\"\ntag = \"default\"\n",
                "product",
            ),
        ] {
            std::fs::write(&bundle, body).unwrap();
            let err = index_of(&root).unwrap_err().to_string();
            assert!(err.contains(needle), "{needle}: {err}");
        }
        // 固定 Header 之外的内容键不影响索引。
        std::fs::write(
            &bundle,
            "[product]\nproduct = \"php\"\nseries = \"8.5\"\npackage_name = \"php\"\ntag = \"default\"\nfeatures = [\"x\"]\n[deps]\nzlib = \"1.3\"\n",
        )
        .unwrap();
        assert_eq!(index_of(&root).unwrap().entries.len(), 1);
        let _ = std::fs::remove_dir_all(&root);
    }

    #[test]
    fn product_bundle_index_rejects_directory_package_and_uniqueness_errors() {
        let root = index_fixture("errors");
        let bundle = root.join("bundles/product/php/php@8.5.toml");

        // 目录和 product 不一致。
        std::fs::create_dir_all(root.join("bundles/product/other")).unwrap();
        std::fs::rename(&bundle, root.join("bundles/product/other/php@8.5.toml")).unwrap();
        let err = index_of(&root).unwrap_err().to_string();
        assert!(err.contains("所在目录"), "{err}");
        std::fs::rename(root.join("bundles/product/other/php@8.5.toml"), &bundle).unwrap();

        // Package 不存在 / 类型错误 / 名称或系列不匹配。
        for (package, needle) in [
            ("missing", "找不到匹配的 product package"),
            ("libdemo", "必须是 product"),
            ("other", "不一致"),
        ] {
            if package == "libdemo" {
                std::fs::create_dir_all(root.join("packages/dep/libdemo")).unwrap();
                std::fs::write(
                    root.join("packages/dep/libdemo/package.toml"),
                    "schema = 1\nkind = \"dep\"\nname = \"libdemo\"\nrecipe = \"libdemo.star\"\n",
                )
                .unwrap();
                std::fs::write(root.join("packages/dep/libdemo/libdemo.star"), "").unwrap();
            } else if package == "other" {
                std::fs::create_dir_all(root.join("packages/product/other")).unwrap();
                std::fs::write(
                    root.join("packages/product/other/package.toml"),
                    "schema = 1\nkind = \"product\"\nname = \"other\"\nseries = \"8.5\"\nversion = \"8.5.0\"\nrecipe = \"other.star\"\n",
                )
                .unwrap();
                std::fs::write(root.join("packages/product/other/other.star"), "").unwrap();
            }
            std::fs::write(
                &bundle,
                format!("[product]\nproduct = \"php\"\nseries = \"8.5\"\npackage_name = \"{package}\"\ntag = \"default\"\n"),
            )
            .unwrap();
            let err = index_of(&root).unwrap_err().to_string();
            assert!(err.contains(needle), "{needle}: {err}");
        }
        std::fs::write(&bundle, header("php", "8.5")).unwrap();

        // tag 重复。
        std::fs::write(
            root.join("bundles/product/php/duplicate.toml"),
            header("php", "8.5"),
        )
        .unwrap();
        let err = index_of(&root).unwrap_err().to_string();
        assert!(err.contains("重复"), "{err}");
        std::fs::remove_file(root.join("bundles/product/php/duplicate.toml")).unwrap();

        // 不同逻辑产品生成同一个安装目标。
        std::fs::create_dir_all(root.join("packages/product/demo-minimal")).unwrap();
        std::fs::write(
            root.join("packages/product/demo-minimal/package.toml"),
            "schema = 1\nkind = \"product\"\nname = \"demo-minimal\"\nseries = \"8.5\"\nversion = \"8.5.0\"\nrecipe = \"demo.star\"\n",
        )
        .unwrap();
        std::fs::write(root.join("packages/product/demo-minimal/demo.star"), "").unwrap();
        std::fs::create_dir_all(root.join("bundles/product/demo-minimal")).unwrap();
        std::fs::write(
            root.join("bundles/product/demo-minimal/demo-minimal@8.5.toml"),
            "[product]\nproduct = \"demo-minimal\"\nseries = \"8.5\"\npackage_name = \"demo-minimal\"\ntag = \"default\"\n",
        )
        .unwrap();
        std::fs::create_dir_all(root.join("packages/product/demo")).unwrap();
        std::fs::write(
            root.join("packages/product/demo/package.toml"),
            "schema = 1\nkind = \"product\"\nname = \"demo\"\nseries = \"8.5\"\nversion = \"8.5.0\"\nrecipe = \"demo.star\"\n",
        )
        .unwrap();
        std::fs::write(root.join("packages/product/demo/demo.star"), "").unwrap();
        std::fs::create_dir_all(root.join("bundles/product/demo")).unwrap();
        std::fs::write(
            root.join("bundles/product/demo/demo-minimal@8.5.toml"),
            "[product]\nproduct = \"demo\"\nseries = \"8.5\"\npackage_name = \"demo\"\ntag = \"minimal\"\n",
        )
        .unwrap();
        let err = index_of(&root).unwrap_err().to_string();
        assert!(err.contains("冲突"), "{err}");
        let _ = std::fs::remove_dir_all(&root);
    }
}
