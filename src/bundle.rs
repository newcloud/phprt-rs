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
use serde::Deserialize;

use crate::bind::{BundleLayer, DepFeatureDefault, FeatureSet};
use crate::catalog::Catalog;
use crate::lock::EffectivePins;
use crate::platform::{PlatformContext, PlatformDecl, Scope};
use crate::recipe::{ComponentSpec, DepSource, Kind, RecipeMeta, Registry, Selection};

/// 三层合并后的有效 Bundle；Resolver 和后续流程只读这一份。
///
/// `dep_features` 保留三个独立命名空间：全局按具体包名，产品 / 系列按依赖槽，
/// key 语义不同的表不能合成一个 map。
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
    /// 依赖槽 -> 默认变体（shared / static）。
    pub dep_variants: BTreeMap<String, String>,
    pub component_presets: BTreeMap<String, ComponentDefault>,
    pub default_components: BTreeMap<String, ComponentDefault>,
    /// `domain` 段名 -> 段默认值，原样保存（如 `[sapi] default`、`[thread_safety] default`）。
    /// 段里怎么写由产品模块解释，通用层只按段名校验。
    pub domain: BTreeMap<String, toml::Value>,
    /// 全局层默认 Feature：具体包名 -> Feature 集合。
    pub global_dep_features: BTreeMap<String, FeatureSet>,
    /// 全局层的 Linker 偏好；None 表示不表达偏好，按 `system` 处理。
    pub linker: Option<String>,
    /// 全局层的 Linker 回退链；第一项是第一备选。
    pub linker_fallback: Vec<String>,
    /// 产品默认层 Feature：依赖槽 -> Feature 集合。
    pub product_dep_features: BTreeMap<String, FeatureSet>,
    /// 系列层 Feature：依赖槽 -> Feature 集合。
    pub series_dep_features: BTreeMap<String, FeatureSet>,
    /// 其余默认值的来源：`component_presets.<名>` / `default_components.<名>` / `domain.<段>`。
    pub sources: BTreeMap<String, Sourced>,
}

/// 合并后一项默认值的来源层和声明文件。
#[derive(Debug, Clone)]
pub struct Sourced {
    pub source: BundleLayer,
    pub source_file: PathBuf,
}

pub type EffectiveBundle = Bundle;

/// 一个组件的默认配置：挂载方式可选，feature 和依赖功能都是集合。
#[derive(Debug, Clone, Default, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct ComponentDefault {
    /// 只用于 `[default_components]`：引用 `component_presets.<名字>`。
    #[serde(default, rename = "ref")]
    pub reference: String,
    /// 省略时按 source 推导。
    #[serde(default)]
    pub mode: Option<String>,
    /// 组件自己的 feature，如 `["argon2"]`。
    #[serde(default)]
    pub features: Vec<String>,
    /// 依赖名 -> 转给它的 feature，如 `{ libcurl = ["ssl"] }`。
    #[serde(default)]
    pub deps: BTreeMap<String, Vec<String>>,
}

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
    /// 具体包名（`Kind::Dep` recipe 名）-> 默认 Feature 列表。
    pub dep_features: BTreeMap<String, Vec<String>>,
    /// Linker 偏好；只在全局层允许。
    pub linker: Option<String>,
    /// Linker 回退链；只在全局层允许。
    pub linker_fallback: Vec<String>,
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
    /// 依赖槽 -> 默认变体（shared / static）。
    pub dep_variants: BTreeMap<String, String>,
    /// 依赖槽 -> 默认 Feature 列表。
    pub dep_features: BTreeMap<String, Vec<String>>,
    pub component_presets: BTreeMap<String, ComponentDefault>,
    pub default_components: BTreeMap<String, ComponentDefault>,
    pub domain: BTreeMap<String, toml::Value>,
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
    pub dep_features: BTreeMap<String, Vec<String>>,
    pub default_components: BTreeMap<String, ComponentDefault>,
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
            let package = match packages
                .packages
                .iter()
                .find(|package| package.id == header.package_name)
            {
                Some(package) if package.kind == Kind::Product => package,
                Some(package) => bail!(
                    "{}: Product Bundle 的 package_name={:?} 类型是 {}，必须是 product",
                    path.display(),
                    header.package_name,
                    package.kind.as_str()
                ),
                None => bail!(
                    "{}: Product Bundle 的 package_name={:?} 在 Package Index 中找不到匹配的 product package",
                    path.display(),
                    header.package_name
                ),
            };
            if package.name != header.product {
                bail!(
                    "{}: Product Bundle 的 product={} 与 package {:?} 的 name={} 不一致",
                    path.display(),
                    header.product,
                    header.package_name,
                    package.name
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
    /// 精确引用的 Product Package ID，如 `php-8.6`。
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
            let package = packages.product_by_id(&entry.package_name)?;
            let in_catalog = [package.name.as_str(), package.catalog.as_str()]
                .into_iter()
                .any(|section| {
                    catalog
                        .artifact_for(section, &entry.series, requested_version)
                        .is_some()
                });
            let in_recipe = metas.iter().any(|meta| {
                meta.kind == Kind::Product
                    && meta.name == package.name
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
    /// 新布局选中的 Product Bundle 关联的 Product Package id；旧布局为空。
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
                layer.validate_refs()?;
                validate_declared_keys(&layer, metas)?;
                Some(layer)
            }
            None => None,
        };

        let series_layer = load_series_layer(root, product, series, ctx)?;
        series_layer.validate_refs()?;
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
    /// 的 `package_name` 必须引用 Package Index 中匹配的 Product Package `id`。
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
        let global = parse_layer(path, raw, BundleLayer::Global, ctx, None)?.into_global(path);
        validate_global_keys(&global, metas)?;

        let path = &entry.source_file;
        let mut raw = read_toml_table(path)?;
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
            .product_by_id(&entry.package_name)
            .ok_or_else(|| {
                anyhow!(
                    "{}: Product Bundle 的 package_name={:?} 在 Package Index 中找不到匹配的 product package",
                    path.display(),
                    entry.package_name
                )
            })?;
        for key in ["series", "package_name", "tag"] {
            raw.remove(key);
        }
        let series_layer = parse_layer(path, raw, BundleLayer::Series, ctx, Some(&entry.product))?
            .into_product(path);
        series_layer.validate_refs()?;
        validate_declared_keys(&series_layer, metas)?;

        Ok(Self {
            global,
            product: None,
            series: series_layer,
            product_package_id: Some(package.id.clone()),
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
        let series = parse_layer(path, raw, BundleLayer::Series, &ctx, None)?.into_product(path);
        series.validate_refs()?;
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

    /// `[default_components]` 解析 ref 后实际使用的 feature。
    pub fn default_features(&self, name: &str) -> Option<&[String]> {
        let def = self.default_components.get(name)?;
        if def.reference.is_empty() {
            Some(&def.features)
        } else {
            let preset_name = preset_name(&def.reference).ok()?;
            self.component_presets
                .get(preset_name)
                .map(|preset| preset.features.as_slice())
        }
    }

    /// `[component_presets]` 里的 feature；不解析 ref。
    pub fn preset_features(&self, name: &str) -> Option<&[String]> {
        self.component_presets
            .get(name)
            .map(|preset| preset.features.as_slice())
    }

    /// 某个依赖默认线的来源；错误信息用它指出版本线来自哪一层。
    #[cfg(test)]
    pub fn dep_line_origin(&self, slot: &str) -> Option<&Sourced> {
        self.dep_line_source.get(slot)
    }

    /// Bundle 为这个名字声明的固定补丁版本；只有当前选中的线等于声明的
    /// `version` 约束时才生效。CLI / --lock 的显式补丁优先级更高，由调用方决定。
    pub fn pinned_version(&self, name: &str, line: &str) -> Option<&str> {
        if let Some(pin) = self.component_pins.get(name)
            && self
                .component_lines
                .get(name)
                .is_some_and(|declared| declared == line)
        {
            return Some(pin);
        }
        if let Some(pin) = self.dep_pins.get(name)
            && let Some(declared) = self.dep_lines.get(name)
            && crate::bind::parse_slot_value(declared).is_ok_and(|choice| choice.line == line)
        {
            return Some(pin);
        }
        None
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
    Ok(parse_layer(&path, raw, BundleLayer::Global, ctx, None)?.into_global(&path))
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
    let layer =
        parse_layer(&path, raw, BundleLayer::Product, ctx, Some(product))?.into_product(&path);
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
    Ok(parse_layer(&path, raw, BundleLayer::Series, ctx, Some(product))?.into_product(&path))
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

fn read_toml_table(path: &Path) -> Result<toml::Table> {
    let text = fs::read_to_string(path).with_context(|| format!("读不到 {}", path.display()))?;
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

fn product_bundle_header(table: &toml::Table, path: &Path) -> Result<ProductBundleHeader> {
    for forbidden in ["name", "default", "package"] {
        if table.contains_key(forbidden) {
            bail!(
                "{}: Product Bundle 不能声明旧字段 {forbidden}（固定 Header 为 product / series / package_name / tag）",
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
    Ok(ProductBundleHeader {
        product,
        series,
        package_name,
        tag,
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
    dep_variants: BTreeMap<String, String>,
    dep_features: BTreeMap<String, Vec<String>>,
    linker: Option<String>,
    linker_fallback: Vec<String>,
    component_presets: BTreeMap<String, ComponentDefault>,
    default_components: BTreeMap<String, ComponentDefault>,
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
            dep_features: self.dep_features,
            linker: self.linker,
            linker_fallback: self.linker_fallback,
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
            dep_variants: self.dep_variants,
            dep_features: self.dep_features,
            component_presets: self.component_presets,
            default_components: self.default_components,
            domain: self.domain,
            target: self.target,
        }
    }
}

/// 解析一个 Bundle 文件；每一层有独立的顶层字段白名单，
/// 全局层的 `product`、组件线、产品 Feature、预设、默认组件和 domain 都在这里被拒绝。
fn parse_layer(
    path: &Path,
    raw: toml::Table,
    layer: BundleLayer,
    ctx: &PlatformContext,
    expected_product: Option<&str>,
) -> Result<ParsedLayer> {
    let mut out = ParsedLayer::default();

    // product 先取：target 表的 domain 段白名单按产品静态声明。
    let declared = if layer == BundleLayer::Global {
        None
    } else {
        match raw.get("product") {
            Some(toml::Value::String(text)) => {
                if let Some(expected) = expected_product
                    && text != expected
                {
                    bail!(
                        "{} 的 product={text} 与目录 {expected} 不一致",
                        path.display()
                    );
                }
                Some(text.clone())
            }
            Some(_) => bail!("{} 的 product 必须是字符串", path.display()),
            None => bail!("{} 缺少 product", path.display()),
        }
    };

    for (key, value) in raw {
        if layer == BundleLayer::Global {
            if key == "deps" {
                let parsed = parse_dep_lines(value, path, "[deps]")?;
                out.deps = parsed.lines;
                out.dep_pins = parsed.pins;
            } else if key == "dep_sources" {
                out.dep_sources = parse_dep_sources(value, path)?;
            } else if key == "dep_features" {
                out.dep_features = parse_dep_features(value, path, "[dep_features]")?;
            } else if key == "toolchain" {
                let (linker, fallback) = parse_toolchain(value, path)?;
                out.linker = linker;
                out.linker_fallback = fallback;
            } else if key == "target" {
                out.target = parse_target(value, path, ctx, layer, None)?;
            } else {
                bail!(
                    "{} 的 {key} 不是全局 Bundle 允许的字段（允许：[toolchain]、[deps]、[dep_sources]、[dep_features]、[target...]）",
                    path.display()
                );
            }
            continue;
        }

        if key == "product" {
            continue; // 已在预扫描里校验
        }
        if key == "toolchain" {
            bail!(
                "{} 的 [toolchain] 只写在 Platform Bundle bundles/platform/*.toml，\
                 不放在产品 / 系列层",
                path.display()
            );
        }
        if key == "features" {
            out.features = parse_features(value, path)?;
        } else if key == "deps" {
            let parsed = parse_dep_lines(value, path, "[deps]")?;
            out.deps = parsed.lines;
            out.dep_pins = parsed.pins;
        } else if key == "dep_sources" {
            out.dep_sources = parse_dep_sources(value, path)?;
        } else if key == "dep_variants" {
            out.dep_variants = parse_dep_variants(value, path)?;
        } else if key == "dep_features" {
            out.dep_features = parse_dep_features(value, path, "[dep_features]")?;
        } else if key == "component_presets" {
            out.component_presets = value
                .try_into()
                .with_context(|| format!("{} 的 [component_presets] 不合法", path.display()))?;
        } else if key == "default_components" {
            out.default_components = value
                .try_into()
                .with_context(|| format!("{} 的 [default_components] 不合法", path.display()))?;
        } else if key == "targets" {
            bail!(
                "{} 的 [targets] 已改名为 [sapi]：产品段名就是命令行参数名",
                path.display()
            );
        } else if key == "target" {
            out.target = parse_target(value, path, ctx, layer, declared.as_deref())?;
        } else {
            // 未知表是产品 domain 段；`target` 的独立分支在它之前。
            // `{ version = "...", pin = "..." }` 是组件版本线声明，和 domain 表区分开。
            match value {
                toml::Value::String(text) => {
                    out.component_lines.insert(key, text);
                }
                toml::Value::Table(table)
                    if table.contains_key("version") || table.contains_key("pin") =>
                {
                    let decl =
                        parse_line_decl(toml::Value::Table(table), path, &format!("组件 {key}"))?;
                    out.component_lines.insert(key.clone(), decl.line);
                    if let Some(pin) = decl.pin {
                        out.component_pins.insert(key, pin);
                    }
                }
                toml::Value::Table(_) => {
                    out.domain.insert(key, value);
                }
                _ => bail!(
                    "{} 的 {key} 必须是版本线字符串或表：组件默认线写顶层，依赖库默认线写在 [deps]，\
                     组件预设写在 [component_presets]，默认组件写在 [default_components]，\
                     产品段默认值写成 [段名]",
                    path.display()
                ),
            }
        }
    }

    out.product = declared;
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

/// `[dep_variants]`：依赖槽 -> shared / static。
fn parse_dep_variants(value: toml::Value, path: &Path) -> Result<BTreeMap<String, String>> {
    let table = value
        .as_table()
        .ok_or_else(|| anyhow!("{} 的 [dep_variants] 必须是表", path.display()))?;
    let mut out = BTreeMap::new();
    for (slot, value) in table {
        if slot.is_empty() {
            bail!("{} 的 [dep_variants] 里有空名字", path.display());
        }
        let variant = value.as_str().ok_or_else(|| {
            anyhow!(
                "{} 的 [dep_variants] 里 {slot} 必须是字符串",
                path.display()
            )
        })?;
        if !matches!(variant, "shared" | "static") {
            bail!(
                "{} 的 [dep_variants] 里 {slot}={variant} 不合法，只能是 shared / static",
                path.display()
            );
        }
        out.insert(slot.clone(), variant.to_owned());
    }
    Ok(out)
}

/// 全局层的 `[toolchain]`：Linker 偏好和有序回退。
fn parse_toolchain(value: toml::Value, path: &Path) -> Result<(Option<String>, Vec<String>)> {
    let table = value
        .as_table()
        .ok_or_else(|| anyhow!("{} 的 [toolchain] 必须是表", path.display()))?;
    let mut linker: Option<String> = None;
    let mut fallback: Vec<String> = Vec::new();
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
            other => bail!(
                "{} 的 toolchain.{other} 不是允许的字段（允许：linker、linker_fallback）",
                path.display()
            ),
        }
    }

    if fallback.is_empty() {
        return Ok((linker, fallback));
    }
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
    Ok((linker, fallback))
}

fn parse_dep_features(
    value: toml::Value,
    path: &Path,
    label: &str,
) -> Result<BTreeMap<String, Vec<String>>> {
    let table = value
        .as_table()
        .ok_or_else(|| anyhow!("{} 的 {label} 必须是表", path.display()))?;
    let mut out: BTreeMap<String, Vec<String>> = BTreeMap::new();
    for (name, spec) in table {
        let list = spec
            .as_array()
            .ok_or_else(|| anyhow!("{} 的 {label}.{name} 必须是数组", path.display()))?;
        let mut features: Vec<String> = Vec::new();
        let mut seen: BTreeSet<String> = BTreeSet::new();
        for item in list {
            let feature = item
                .as_str()
                .ok_or_else(|| anyhow!("{} 的 {label}.{name} 里必须是字符串", path.display()))?;
            let (negative, feature) = match feature.strip_prefix('-') {
                Some(inner) => (true, inner),
                None => (false, feature),
            };
            if feature.is_empty() {
                bail!("{} 的 {label}.{name} 里有空名字", path.display());
            }
            if feature == "..." || feature == "[]" {
                bail!(
                    "{} 的 {label}.{name} 里不能写 {feature}；bundle 默认值只写具体名字",
                    path.display()
                );
            }
            if !seen.insert(feature.to_owned()) {
                bail!("{} 的 {label}.{name} 重复: {feature}", path.display());
            }
            features.push(if negative {
                format!("-{feature}")
            } else {
                feature.to_owned()
            });
        }
        out.insert(name.clone(), features);
    }
    Ok(out)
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

    let mut fields: Vec<String> = vec!["deps".to_owned(), "dep_features".to_owned()];
    if layer != BundleLayer::Global {
        fields.push("default_components".to_owned());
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
            dep_features: BTreeMap::new(),
            default_components: BTreeMap::new(),
            domain: BTreeMap::new(),
        };
        for (key, body) in body {
            if key == "deps" {
                let label = format!("{name} 的 [deps]");
                let parsed_deps = parse_dep_lines(body.clone(), path, &label)?;
                parsed.deps = parsed_deps.lines;
                parsed.dep_pins = parsed_deps.pins;
            } else if key == "dep_features" {
                let label = format!("{name} 的 [dep_features]");
                parsed.dep_features = parse_dep_features(body.clone(), path, &label)?;
            } else if key == "default_components" {
                parsed.default_components = body.clone().try_into().with_context(|| {
                    format!(
                        "{} 的 {name} 的 [default_components] 不合法",
                        path.display()
                    )
                })?;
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

impl ProductBundle {
    /// 单层的 ref 规则：preset 里禁止 ref，ref 必须写成 `component_presets.<同名组件>`，
    /// 且不能和 inline `features` / `deps` 同时写。preset 是否存在留到三层合并后校验。
    fn validate_refs(&self) -> Result<()> {
        let path = &self.source_file;
        for (name, def) in &self.component_presets {
            if name.is_empty() {
                bail!("{}: [component_presets] 里有空名字", path.display());
            }
            if !def.reference.is_empty() {
                bail!("{}: component_presets.{name} 不能写 ref", path.display());
            }
        }

        for (name, def) in &self.default_components {
            if def.reference.is_empty() {
                continue;
            }
            let preset_name = match preset_name(&def.reference) {
                Ok(name) => name,
                Err(err) => bail!(
                    "{}: default_components.{name} 的 ref 不合法：{err}",
                    path.display()
                ),
            };
            if preset_name != name {
                bail!(
                    "{}: default_components.{name} 的 ref 必须指向 component_presets.{name}",
                    path.display()
                );
            }
            if !def.features.is_empty() || !def.deps.is_empty() {
                bail!(
                    "{}: default_components.{name} 使用 ref 时不能再写 features/deps；\
                     需要不同配置时另建 preset",
                    path.display()
                );
            }
        }
        Ok(())
    }
}

fn preset_name(reference: &str) -> Result<&str> {
    let Some(name) = reference.strip_prefix("component_presets.") else {
        bail!("ref 必须是 \"component_presets.<名字>\"，例如 \"component_presets.gd\"");
    };
    if name.is_empty() || name.contains('.') {
        bail!("ref 必须是 \"component_presets.<名字>\"，例如 \"component_presets.gd\"");
    }
    Ok(name)
}

// ---------------------------------------------------------------------------
// 合并
// ---------------------------------------------------------------------------

/// 一个层内所有命中平台表合并后的覆盖值；同层冲突在这里报错。
#[derive(Debug, Default)]
struct TargetValues {
    deps: BTreeMap<String, String>,
    dep_pins: BTreeMap<String, String>,
    dep_features: BTreeMap<String, FeatureSet>,
    default_components: BTreeMap<String, ComponentDefault>,
    domain: BTreeMap<String, toml::Value>,
}

/// 合并同一层内命中的平台表：集合去重并集，标量 / 完整列表冲突报错。
///
/// 基础值与平台值之间是「平台值覆盖基础值」，不报冲突；冲突只发生在
/// 同一层的多个命中平台表之间，跨层永不冲突。
fn merge_targets(
    targets: &[TargetTable],
    ctx: &PlatformContext,
    layer: BundleLayer,
    file: &Path,
) -> Result<TargetValues> {
    let mut out = TargetValues::default();
    let mut seen_deps: BTreeMap<String, (String, Option<String>, String)> = BTreeMap::new();
    let mut seen_modes: BTreeMap<String, (String, String)> = BTreeMap::new();
    let mut seen_refs: BTreeMap<String, (String, String)> = BTreeMap::new();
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

        for (key, features) in &table.dep_features {
            let set = out.dep_features.entry(key.clone()).or_default();
            for raw in features {
                let (negative, feature) = match raw.strip_prefix('-') {
                    Some(name) => (true, name),
                    None => (false, raw.as_str()),
                };
                set.insert(
                    feature.to_owned(),
                    DepFeatureDefault {
                        feature: feature.to_owned(),
                        negative,
                        source: layer,
                        source_file: file.to_path_buf(),
                    },
                );
            }
        }

        for (name, def) in &table.default_components {
            let entry = out.default_components.entry(name.clone()).or_default();
            if !def.reference.is_empty() {
                if let Some((prev, prev_expr)) = seen_refs.get(name)
                    && prev != &def.reference
                {
                    bail!(conflict(
                        file,
                        &format!("default_components.{name}.ref"),
                        prev,
                        prev_expr,
                        &def.reference,
                        expr
                    ));
                }
                seen_refs.insert(name.clone(), (def.reference.clone(), expr.to_owned()));
                entry.reference = def.reference.clone();
            }
            if let Some(mode) = &def.mode {
                if let Some((prev, prev_expr)) = seen_modes.get(name)
                    && prev != mode
                {
                    bail!(conflict(
                        file,
                        &format!("default_components.{name}.mode"),
                        prev,
                        prev_expr,
                        mode,
                        expr
                    ));
                }
                seen_modes.insert(name.clone(), (mode.clone(), expr.to_owned()));
                entry.mode = Some(mode.clone());
            }
            push_all(&mut entry.features, &def.features);
            for (dep, list) in &def.deps {
                push_all(entry.deps.entry(dep.clone()).or_default(), list);
            }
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

fn push_all(into: &mut Vec<String>, from: &[String]) {
    for item in from {
        if !into.iter().any(|other| other == item) {
            into.push(item.clone());
        }
    }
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
    dep_variants: BTreeMap<String, String>,
    component_presets: BTreeMap<String, ComponentDefault>,
    default_components: BTreeMap<String, ComponentDefault>,
    domain: BTreeMap<String, toml::Value>,
    global_dep_features: BTreeMap<String, FeatureSet>,
    product_dep_features: BTreeMap<String, FeatureSet>,
    series_dep_features: BTreeMap<String, FeatureSet>,
    linker: Option<String>,
    linker_fallback: Vec<String>,
    sources: BTreeMap<String, Sourced>,
}

impl Merged {
    fn namespace_mut(&mut self, layer: BundleLayer) -> &mut BTreeMap<String, FeatureSet> {
        match layer {
            BundleLayer::Global => &mut self.global_dep_features,
            BundleLayer::Product => &mut self.product_dep_features,
            BundleLayer::Series => &mut self.series_dep_features,
        }
    }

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

    /// 合并顺序第 1、2 步：全局基础配置 + 全局命中的平台覆盖。
    fn apply_global(&mut self, layer: &GlobalBundle, ctx: &PlatformContext) -> Result<()> {
        let file = &layer.source_file;
        if let Some(linker) = &layer.linker {
            self.linker = Some(linker.clone());
            self.mark("toolchain.linker", BundleLayer::Global, file);
        }
        if !layer.linker_fallback.is_empty() {
            self.linker_fallback = layer.linker_fallback.clone();
            self.mark("toolchain.linker_fallback", BundleLayer::Global, file);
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
        add_features(
            self.namespace_mut(BundleLayer::Global),
            &layer.dep_features,
            BundleLayer::Global,
            file,
        );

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
        let namespace = self.namespace_mut(BundleLayer::Global);
        for (key, set) in &values.dep_features {
            merge_feature_set(namespace.entry(key.clone()).or_default(), set);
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
        for (slot, variant) in &layer.dep_variants {
            self.dep_variants.insert(slot.clone(), variant.clone());
            self.mark(&format!("dep_variants.{slot}"), which, file);
        }
        add_features(self.namespace_mut(which), &layer.dep_features, which, file);
        for (name, def) in &layer.component_presets {
            merge_preset(&mut self.component_presets, name, def);
            self.mark(&format!("component_presets.{name}"), which, file);
        }
        for (name, def) in &layer.default_components {
            self.merge_default(name, def, which, file)?;
        }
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
        let namespace = self.namespace_mut(which);
        for (key, set) in &values.dep_features {
            merge_feature_set(namespace.entry(key.clone()).or_default(), set);
        }
        for (name, def) in &values.default_components {
            self.merge_default(name, def, which, file)?;
        }
        for (section, body) in &values.domain {
            self.mark(&format!("domain.{section}"), which, file);
            merge_domain(&mut self.domain, section, body);
        }
        Ok(())
    }

    /// `default_components` 跨层合并：ref 只能同名同引用，mode 后层覆盖，
    /// inline `features` / `deps` 按集合合并。
    fn merge_default(
        &mut self,
        name: &str,
        def: &ComponentDefault,
        which: BundleLayer,
        file: &Path,
    ) -> Result<()> {
        {
            let entry = self.default_components.entry(name.to_owned()).or_default();
            if !def.reference.is_empty() {
                if !entry.reference.is_empty() && entry.reference != def.reference {
                    bail!(
                        "{}: default_components.{name} 的 ref 跨层不一致（{} 与 {}）",
                        file.display(),
                        entry.reference,
                        def.reference
                    );
                }
                entry.reference = def.reference.clone();
            }
            if let Some(mode) = &def.mode {
                entry.mode = Some(mode.clone());
            }
            push_all(&mut entry.features, &def.features);
            for (dep, list) in &def.deps {
                push_all(entry.deps.entry(dep.clone()).or_default(), list);
            }
        }
        self.mark(&format!("default_components.{name}"), which, file);
        Ok(())
    }

    /// 三层合并完成后的 ref 校验：最终必须指向最终有效配置里的同名 preset。
    fn finish(self) -> Result<EffectiveBundle> {
        for (name, def) in &self.default_components {
            if def.reference.is_empty() {
                continue;
            }
            let source = self
                .sources
                .get(&format!("default_components.{name}"))
                .map(|s| s.source_file.display().to_string())
                .unwrap_or_default();
            let preset_name = preset_name(&def.reference).map_err(|err| {
                anyhow!("{source}: default_components.{name} 的 ref 不合法：{err}")
            })?;
            if preset_name != name {
                bail!(
                    "{source}: default_components.{name} 的 ref 必须指向 component_presets.{name}"
                );
            }
            if !self.component_presets.contains_key(preset_name) {
                bail!(
                    "{source}: default_components.{name} 的 ref 指向不存在的 component_presets.{preset_name}"
                );
            }
            if !def.features.is_empty() || !def.deps.is_empty() {
                bail!(
                    "{source}: default_components.{name} 使用 ref 时不能再写 features/deps；\
                     需要不同配置时另建 preset"
                );
            }
        }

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
            dep_variants: self.dep_variants,
            component_presets: self.component_presets,
            default_components: self.default_components,
            domain: self.domain,
            global_dep_features: self.global_dep_features,
            product_dep_features: self.product_dep_features,
            series_dep_features: self.series_dep_features,
            linker: self.linker,
            linker_fallback: self.linker_fallback,
            sources: self.sources,
        })
    }
}

fn add_features(
    map: &mut BTreeMap<String, FeatureSet>,
    raw: &BTreeMap<String, Vec<String>>,
    layer: BundleLayer,
    file: &Path,
) {
    for (key, features) in raw {
        let set = map.entry(key.clone()).or_default();
        for raw in features {
            let (negative, feature) = match raw.strip_prefix('-') {
                Some(name) => (true, name),
                None => (false, raw.as_str()),
            };
            set.insert(
                feature.to_owned(),
                DepFeatureDefault {
                    feature: feature.to_owned(),
                    negative,
                    source: layer,
                    source_file: file.to_path_buf(),
                },
            );
        }
    }
}

fn merge_feature_set(into: &mut FeatureSet, from: &FeatureSet) {
    for (name, def) in from {
        into.insert(name.clone(), def.clone());
    }
}

fn merge_preset(into: &mut BTreeMap<String, ComponentDefault>, name: &str, def: &ComponentDefault) {
    let entry = into.entry(name.to_owned()).or_default();
    if let Some(mode) = &def.mode {
        entry.mode = Some(mode.clone());
    }
    if !def.reference.is_empty() {
        entry.reference = def.reference.clone();
    }
    push_all(&mut entry.features, &def.features);
    for (dep, list) in &def.deps {
        push_all(entry.deps.entry(dep.clone()).or_default(), list);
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

/// 全局层：`[deps]` / `[dep_features]` 的 key 必须在全仓 Recipe 元数据里存在。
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
    for key in global.dep_features.keys() {
        if !is_dep_package(metas, key) {
            bail!(
                "{} 的 [dep_features] 里 {key} 不是依赖 recipe 的包名",
                file.display()
            );
        }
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
        for key in table.dep_features.keys() {
            if !is_dep_package(metas, key) {
                bail!(
                    "{} {} 的 [dep_features] 里 {key} 不是依赖 recipe 的包名",
                    file.display(),
                    table.table
                );
            }
        }
    }
    Ok(())
}

/// 产品 / 系列层：`[dep_features]` 的 key 是依赖槽。
/// `[deps]` 的槽校验沿用 `bind::resolve` 的现有报错。
fn validate_declared_keys(layer: &ProductBundle, metas: &[RecipeMeta]) -> Result<()> {
    let file = &layer.source_file;
    for key in layer.dep_sources.keys() {
        if !crate::bind::slot_exists(metas, key) && !declared_source_slot(metas, key) {
            bail!(
                "{} 的 [dep_sources] 里 {key} 没有 dep recipe，也没有消费边声明来源",
                file.display()
            );
        }
    }
    for key in layer.dep_variants.keys() {
        if !crate::bind::slot_exists(metas, key) {
            bail!("{} 的 [dep_variants] 里 {key} 不是依赖槽", file.display());
        }
    }
    for key in layer.dep_features.keys() {
        if !crate::bind::slot_exists(metas, key) {
            bail!("{} 的 [dep_features] 里 {key} 不是依赖槽", file.display());
        }
    }
    for table in &layer.target {
        for key in table.dep_features.keys() {
            if !crate::bind::slot_exists(metas, key) {
                bail!(
                    "{} {} 的 [dep_features] 里 {key} 不是依赖槽",
                    file.display(),
                    table.table
                );
            }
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
    let product_layer = parse_layer(&product_path, raw, BundleLayer::Product, ctx, Some(product))?
        .into_product(&product_path);
    product_layer.validate_refs()?;
    validate_declared_keys(&product_layer, metas)?;

    let global = load_global(root, ctx)?;
    validate_global_keys(&global, metas)?;

    for series in crate::recipe::all_product_series(metas, product)? {
        let series_layer = load_series_layer(root, product, &series, ctx)?;
        series_layer.validate_refs()?;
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
    let default_names: Vec<String> = bundle.default_components.keys().cloned().collect();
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

    // 4. 组件预设：组件存在，Feature 和依赖集成都在组件声明里。
    //    新 Package 路径的组件声明在加载 Registry 时按 BuildDefinition 校验，
    //    这里不依赖旧的 RecipeMeta 声明索引。
    if package.is_none() {
        for (name, def) in &bundle.component_presets {
            let key = format!("component_presets.{name}");
            let source = origin(&bundle.sources, &key);
            let meta = component_meta(metas, name)
                .ok_or_else(|| anyhow!("{source} 里 {name} 没有 component recipe"))?;
            for feature in &def.features {
                if !meta.features.contains_key(feature) {
                    bail!("{source} 的 {name} 没有 feature {feature}");
                }
            }
            for dep in def.deps.keys() {
                if !meta.dep_configure.iter().any(|item| item == dep) {
                    bail!("{source} 的 {name} 没有依赖集成 dep:{dep}");
                }
            }
        }

        // 5. 默认组件的 inline Feature / 依赖集成（走 ref 的已在预设里覆盖）。
        for (name, def) in &bundle.default_components {
            if !def.reference.is_empty() {
                continue;
            }
            let key = format!("default_components.{name}");
            let source = origin(&bundle.sources, &key);
            let meta = component_meta(metas, name)
                .ok_or_else(|| anyhow!("{source} 里 {name} 没有 component recipe"))?;
            for feature in &def.features {
                if !meta.features.contains_key(feature) {
                    bail!("{source} 的 {name} 没有 feature {feature}");
                }
            }
            for dep in def.deps.keys() {
                if !meta.dep_configure.iter().any(|item| item == dep) {
                    bail!("{source} 的 {name} 没有依赖集成 dep:{dep}");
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
        let mut active: BTreeSet<String> = edges
            .keys()
            .filter(|slot| {
                sources.get(*slot).copied().unwrap_or(DepSource::Managed) == DepSource::Managed
            })
            .cloned()
            .collect();
        for name in &default_names {
            if external_component_meta(metas, product, series, name).is_some() {
                active.insert(name.clone());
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
            &active,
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

// ---------------------------------------------------------------------------
// default_components / component_presets -> Selection
// ---------------------------------------------------------------------------

/// 把 bundle 的 `[default_components]` 转成与 `--component` 一致的 Selection。
///
/// 只给当前方案里的组件构建 spec：未选中的默认组件不要求依赖已经绑定。
/// 当前产品 / 依赖线不满足的 feature 只提示并丢弃；写错依赖或 feature 名直接报错。
pub fn selection(
    reg: &Registry,
    bundle: &Bundle,
    series: &str,
    selected: &[String],
) -> Result<Selection> {
    let mut sel = Selection::default();
    for name in bundle.default_components.keys() {
        // 名字本身必须存在；被 --disable-default-component 关掉的组件只是不构建 spec。
        reg.component(name)?;
        if !selected.iter().any(|item| item == name) {
            continue;
        }
        let def = bundle.resolve_default(name)?;
        let spec = build_spec(reg, name, &def, series, "[default_components]")?;
        sel.per_component.insert(name.clone(), spec);
    }
    Ok(sel)
}

/// 把 bundle 的 `[component_presets]` 转成与 `--component` 一致的 Selection。
///
/// 只提供预设，不会把组件加入默认方案；未选中组件的 preset 只保留声明，
/// 不要求它的依赖在本次求解里已经绑定。
pub fn presets(
    reg: &Registry,
    bundle: &Bundle,
    series: &str,
    selected: &[String],
) -> Result<Selection> {
    let mut sel = Selection::default();
    for (name, def) in &bundle.component_presets {
        if !selected.iter().any(|item| item == name) {
            continue;
        }
        reg.component(name)?;
        let spec = build_spec(reg, name, def, series, "[component_presets]")?;
        sel.per_component.insert(name.clone(), spec);
    }
    Ok(sel)
}

impl Bundle {
    fn resolve_default(&self, name: &str) -> Result<ComponentDefault> {
        let def = self
            .default_components
            .get(name)
            .ok_or_else(|| anyhow!("[default_components] 里没有 {name}"))?;
        if def.reference.is_empty() {
            return Ok(def.clone());
        }

        let preset_name = preset_name(&def.reference)?;
        let preset = self
            .component_presets
            .get(preset_name)
            .ok_or_else(|| anyhow!("default_components.{name} 的 ref 指向不存在的 preset"))?;
        let mut merged = preset.clone();
        if let Some(mode) = &def.mode {
            merged.mode = Some(mode.clone());
        }
        Ok(merged)
    }
}

fn build_spec(
    reg: &Registry,
    name: &str,
    def: &ComponentDefault,
    series: &str,
    table: &str,
) -> Result<ComponentSpec> {
    let component = reg.component(name)?;
    let mut spec = ComponentSpec::default();

    if let Some(mode) = &def.mode {
        if !component.modes.iter().any(|m| m == mode) {
            bail!(
                "bundle {series}.toml 的 {table} 里 component:{name} 不支持 mode={mode}\
                 （支持：{}）",
                component.modes.join(",")
            );
        }
        reg.product_mode(component, mode)?;
        spec.mode = Some(mode.clone());
    }

    let mut features = BTreeSet::new();
    for f in &def.features {
        if !component.features.contains_key(f) {
            bail!("bundle {series}.toml 的 {table} 里 component:{name} 没有 feature {f}");
        }
        match crate::recipe::feature_available(reg, component, f)? {
            crate::recipe::FeatureAvailability::Available => {}
            crate::recipe::FeatureAvailability::Unavailable { reason } => {
                eprintln!("注意: bundle {series}.toml 的 {table} 丢弃 {reason}");
                continue;
            }
        }
        features.insert(f.clone());
    }
    spec.features = Some(features);

    for (dep, feats) in &def.deps {
        if !component.dep_configure.contains_key(dep) {
            bail!("bundle {series}.toml 的 {table} 里 component:{name} 没有依赖集成 dep:{dep}");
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
                bail!("bundle {series}.toml 的 {table} 里 dep:{dep} 没有 feature {f}");
            }
            match crate::recipe::feature_available(reg, target, f)? {
                crate::recipe::FeatureAvailability::Available => {}
                crate::recipe::FeatureAvailability::Unavailable { reason } => {
                    eprintln!("注意: bundle {series}.toml 的 {table} 丢弃 {reason}");
                    continue;
                }
            }
            available.push(f.clone());
        }
        if !available.is_empty() {
            spec.deps.insert(dep.clone(), available);
        }
    }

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
            catalog.get("lua-nginx-module", "0.10").unwrap().version,
            "0.10.29"
        );
    }

    #[test]
    fn default_components_is_a_table_of_features_and_deps() {
        let bundle = load_package_bundle("php", "8.5");
        let openssl = &bundle.default_components["openssl"];
        assert_eq!(openssl.reference, "component_presets.openssl");
        assert!(openssl.features.is_empty());
        assert!(openssl.deps.is_empty());
        assert_eq!(openssl.mode, None);

        let curl = &bundle.default_components["curl"];
        assert!(curl.reference.is_empty());
        assert!(curl.features.is_empty());
        assert!(curl.deps.is_empty());
        assert_eq!(bundle.component_lines["swoole"], "6.2");
        assert_eq!(bundle.dep_lines["openssl"], "3.5");
        assert!(!bundle.component_lines.contains_key("openssl"));

        assert_eq!(
            bundle.component_presets["openssl"].features,
            vec!["argon2".to_owned()]
        );
        // curl 的默认 dep feature 在全局 defaults.toml 的 [dep_features]，不再有
        // component_presets.curl。
        assert!(!bundle.component_presets.contains_key("curl"));
        let gd = &bundle.component_presets["gd"];
        assert_eq!(
            gd.features,
            vec!["jpeg".to_owned(), "webp".to_owned(), "freetype".to_owned()]
        );
        assert!(gd.reference.is_empty());
        assert!(!bundle.default_components.contains_key("gd"));
        // 来源保留：每条依赖默认线都记下它来自哪一层。
        assert_eq!(
            bundle.dep_line_origin("openssl").unwrap().source,
            BundleLayer::Series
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
        assert_eq!(
            load_text("features", "product = \"nginx\"\nfeatures = [\"xcrypt\"]\n")
                .unwrap()
                .features,
            vec!["xcrypt".to_owned()]
        );
        assert!(
            load_err(
                "features-dup",
                "product = \"nginx\"\nfeatures = [\"xcrypt\", \"xcrypt\"]\n"
            )
            .contains("重复")
        );
        assert!(
            load_err("features-empty", "product = \"nginx\"\nfeatures = [\"\"]\n")
                .contains("空名字")
        );
        assert!(
            load_err(
                "features-type",
                "product = \"nginx\"\nfeatures = \"xcrypt\"\n"
            )
            .contains("必须是数组")
        );
    }

    #[test]
    fn dep_variants_are_parsed_and_validated() {
        let bundle = load_text(
            "dep-variants",
            "product = \"nginx\"\n[dep_variants]\nlibxcrypt = \"static\"\n",
        )
        .unwrap();
        assert_eq!(bundle.dep_variants["libxcrypt"], "static");

        let err = load_err(
            "dep-variants-bad",
            "product = \"nginx\"\n[dep_variants]\nlibxcrypt = \"dynamic\"\n",
        );
        assert!(err.contains("只能是 shared / static"), "{err}");

        let err = load_err(
            "dep-variants-type",
            "product = \"nginx\"\n[dep_variants]\nlibxcrypt = 1\n",
        );
        assert!(err.contains("必须是字符串"), "{err}");
    }

    #[test]
    fn global_bundle_rejects_dep_variants() {
        let ctx = PlatformContext::current().unwrap();
        let path = temp_path("global-dep-variants");
        fs::write(&path, "\n[dep_variants]\nlibxcrypt = \"static\"\n").unwrap();
        let raw = read_required(&path).unwrap();
        let err = parse_layer(&path, raw, BundleLayer::Global, &ctx, None)
            .unwrap_err()
            .to_string();
        let _ = fs::remove_file(&path);
        assert!(err.contains("dep_variants"), "{err}");
        assert!(err.contains("不是全局 Bundle 允许的字段"), "{err}");
    }

    #[test]
    fn old_targets_section_names_the_new_one() {
        let err = load_err(
            "targets",
            r#"
product = "php"
[targets]
default = ["cli"]
"#,
        );
        assert!(err.contains("[sapi]"), "{err}");
    }

    #[test]
    fn domain_sections_are_kept_as_tables() {
        let bundle = load_text(
            "domain",
            r#"
product = "php"
[sapi]
default = ["cli"]
[thread_safety]
default = "nts"
"#,
        )
        .unwrap();
        assert!(bundle.domain.contains_key("sapi"));
        assert!(bundle.domain.contains_key("thread_safety"));
    }

    #[test]
    fn ref_uses_preset_and_allows_mode_override() {
        let bundle = load_text(
            "ref",
            r#"
product = "php"
[component_presets]
gd = { features = ["jpeg"] }
[default_components]
gd = { ref = "component_presets.gd", mode = "shared" }
"#,
        )
        .unwrap();
        let default = bundle.resolve_default("gd").unwrap();
        assert_eq!(default.features, vec!["jpeg".to_owned()]);
        assert_eq!(default.mode.as_deref(), Some("shared"));
    }

    #[test]
    fn default_without_ref_ignores_same_named_preset() {
        let bundle = load_text(
            "local",
            r#"
product = "php"
[component_presets]
gd = { features = ["jpeg"] }
[default_components]
gd = { features = ["webp"] }
"#,
        )
        .unwrap();
        let default = bundle.resolve_default("gd").unwrap();
        assert_eq!(default.features, vec!["webp".to_owned()]);
    }

    #[test]
    fn ref_must_match_name_and_not_mix_local_features() {
        for (name, body, expected) in [
            (
                "mismatch",
                r#"product = "php"
[component_presets]
gd = { features = ["jpeg"] }
[default_components]
curl = { ref = "component_presets.gd" }
"#,
                "ref 必须指向 component_presets.curl",
            ),
            (
                "mixed",
                r#"product = "php"
[component_presets]
gd = { features = ["jpeg"] }
[default_components]
gd = { ref = "component_presets.gd", features = ["webp"] }
"#,
                "使用 ref 时不能再写 features/deps",
            ),
            (
                "missing",
                r#"product = "php"
[default_components]
gd = { ref = "component_presets.gd" }
"#,
                "指向不存在的 component_presets.gd",
            ),
            (
                "badpath",
                r#"product = "php"
[default_components]
gd = { ref = "gd" }
"#,
                "ref 必须是 \"component_presets.<名字>\"",
            ),
        ] {
            let err = load_err(name, body);
            assert!(err.contains(expected), "{name}: {err}");
        }
    }

    fn temp_path(name: &str) -> PathBuf {
        std::env::temp_dir().join(format!("phprt-bundle-{name}-{}", std::process::id()))
    }

    #[test]
    fn line_values_must_be_strings() {
        let err = load_err("line", "product = \"php\"\nopenssl = 1\n");
        assert!(err.contains("必须是版本线字符串"), "{err}");
    }

    #[test]
    fn deps_values_must_be_lines() {
        let err = load_err(
            "deps",
            "product = \"php\"\n[deps]\nopenssl = { line = \"3.5\" }\n",
        );
        assert!(err.contains("[deps]"), "{err}");
    }

    #[test]
    fn bundle_pin_is_parsed_for_deps_and_components() {
        let bundle = load_text(
            "pin-ok",
            r#"
product = "php"
swoole = { version = "6.2", pin = "6.2.5" }

[deps.luajit]
version = "2.1"
pin = "2.1-20261107"
"#,
        )
        .unwrap();
        assert_eq!(bundle.component_lines["swoole"], "6.2");
        assert_eq!(bundle.component_pins["swoole"], "6.2.5");
        assert_eq!(bundle.dep_lines["luajit"], "2.1");
        assert_eq!(bundle.dep_pins["luajit"], "2.1-20261107");
        // 没有 pin 的旧写法保持原样。
        assert!(!bundle.component_pins.contains_key("openssl"));
    }

    #[test]
    fn bundle_pin_rejects_bad_tables() {
        for (name, body, expected) in [
            (
                "pin-type",
                "product = \"php\"\n[deps]\nluajit = { version = \"2.1\", pin = 1 }\n",
                "pin 必须是版本字符串",
            ),
            (
                "pin-no-version",
                "product = \"php\"\n[deps]\nluajit = { pin = \"2.1-20261107\" }\n",
                "缺少 version",
            ),
            (
                "pin-empty",
                "product = \"php\"\n[deps]\nluajit = { version = \"2.1\", pin = \"\" }\n",
                "pin 不能为空",
            ),
            (
                "pin-unknown",
                "product = \"php\"\n[deps]\nluajit = { version = \"2.1\", line = \"x\" }\n",
                "只支持 version、pin",
            ),
            (
                "component-pin-unknown",
                "product = \"php\"\nswoole = { version = \"6.2\", pin = \"6.2.5\", extra = 1 }\n",
                "只支持 version、pin",
            ),
        ] {
            let err = load_err(name, body);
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
            "product = \"php\"\n[deps.luajit]\nversion = \"2.1\"\npin = \"2.1-20261107\"\n",
        )
        .unwrap();
        let ctx = ctx();
        let metas = metas();
        let layers = BundleLayers::load(&root, "php", "8.5", &metas, &ctx).unwrap();
        let bundle = layers.effective(&ctx).unwrap();
        assert_eq!(bundle.dep_pins["luajit"], "2.1-20261107");

        // 系列层重写同一依赖但没写 pin：旧层的 pin 必须被清掉，不能残留。
        std::fs::write(
            root.join("bundles/php/8.5.toml"),
            "product = \"php\"\n[deps]\nluajit = \"2.1\"\n",
        )
        .unwrap();
        let layers = BundleLayers::load(&root, "php", "8.5", &metas, &ctx).unwrap();
        let bundle = layers.effective(&ctx).unwrap();
        assert_eq!(bundle.dep_lines["luajit"], "2.1");
        assert!(!bundle.dep_pins.contains_key("luajit"));
        let _ = std::fs::remove_dir_all(&root);
    }

    #[test]
    fn unknown_default_component_field_is_an_error() {
        let err = load_err(
            "unknown",
            "product = \"php\"\n[default_components]\ncurl = { dep = { libcurl = [\"ssl\"] } }\n",
        );
        assert!(err.contains("[default_components]"), "{err}");
    }

    // --- 第 14.7 节：target 是保留字段，不进 domain ---

    #[test]
    fn target_table_is_parsed_and_stays_out_of_domain() {
        let bundle = load_text(
            "target-ok",
            r#"
product = "php"
[sapi]
default = ["cli"]
[target.'cfg(target_os = "linux")'.deps]
openssl = "3.5"
[target."x86_64-unknown-linux-gnu".default_components]
gd = { mode = "shared" }
"#,
        )
        .unwrap();
        assert!(
            !bundle.domain.contains_key("target"),
            "target 不能进 domain"
        );
        assert!(bundle.domain.contains_key("sapi"));
        assert_eq!(bundle.dep_lines["openssl"], "3.5");
        assert_eq!(
            bundle.dep_line_origin("openssl").unwrap().source,
            BundleLayer::Series
        );
        // 同一层内平台值覆盖基础值。
        assert_eq!(
            bundle.default_components["gd"].mode.as_deref(),
            Some("shared")
        );
    }

    #[test]
    fn target_table_of_another_platform_still_validates() {
        // 非当前平台的表不参与合并，但语法 / 字段 / cfg 白名单照样报错。
        let err = load_err(
            "target-unknown-field",
            r#"
product = "php"
[target.'cfg(target_os = "macos")'.bogus]
x = 1
"#,
        );
        assert!(err.contains("target"), "{err}");
        assert!(err.contains("未知字段 bogus"), "{err}");

        let err = load_err(
            "target-bad-cfg",
            r#"
product = "php"
[target.'cfg(target_env = "gnu")'.deps]
openssl = "3.5"
"#,
        );
        assert!(err.contains("未知 cfg key `target_env`"), "{err}");
        assert!(
            err.contains("[target.'cfg(target_env = \"gnu\")']"),
            "{err}"
        );

        let err = load_err(
            "target-bad-syntax",
            r#"
product = "php"
[target.'cfg(target_os = "linux"'.deps]
openssl = "3.5"
"#,
        );
        assert!(err.contains("平台表达式不合法"), "{err}");

        // domain 段覆盖只开放 `<段>.default`。
        let err = load_err(
            "target-section-key",
            r#"
product = "php"
[target.'cfg(target_os = "linux")'.sapi]
list = ["cli"]
"#,
        );
        assert!(err.contains("只支持 default"), "{err}");

        // 产品层不允许的 domain 段直接按未知字段报。
        let err = load_err(
            "target-unknown-section",
            r#"
product = "php"
[target.'cfg(target_os = "linux")'.modules]
default = ["http_ssl"]
"#,
        );
        assert!(err.contains("未知字段 modules"), "{err}");
    }

    #[test]
    fn global_bundle_rejects_product_fields() {
        let path = temp_path("global-product");
        std::fs::write(&path, "product = \"php\"\n").unwrap();
        let ctx = ctx();
        let err = parse_layer(
            &path,
            read_required(&path).unwrap(),
            BundleLayer::Global,
            &ctx,
            None,
        )
        .unwrap_err()
        .to_string();
        let _ = std::fs::remove_file(&path);
        assert!(err.contains("不是全局 Bundle 允许的字段"), "{err}");

        let path = temp_path("global-component-line");
        std::fs::write(&path, "swoole = \"6.2\"\n").unwrap();
        let err = parse_layer(
            &path,
            read_required(&path).unwrap(),
            BundleLayer::Global,
            &ctx,
            None,
        )
        .unwrap_err()
        .to_string();
        let _ = std::fs::remove_file(&path);
        assert!(err.contains("不是全局 Bundle 允许的字段"), "{err}");

        let path = temp_path("global-default-components");
        std::fs::write(&path, "[default_components]\ngd = {}\n").unwrap();
        let err = parse_layer(
            &path,
            read_required(&path).unwrap(),
            BundleLayer::Global,
            &ctx,
            None,
        )
        .unwrap_err()
        .to_string();
        let _ = std::fs::remove_file(&path);
        assert!(err.contains("不是全局 Bundle 允许的字段"), "{err}");
    }

    #[test]
    fn global_target_only_allows_deps_and_dep_features() {
        let path = temp_path("global-target");
        std::fs::write(
            &path,
            r#"
[deps]
openssl = "3.5"
[target.'cfg(target_os = "linux")'.deps]
zlib = "1.3"
"#,
        )
        .unwrap();
        let ctx = ctx();
        let raw = read_required(&path).unwrap();
        let parsed = parse_layer(&path, raw, BundleLayer::Global, &ctx, None).unwrap();
        let _ = std::fs::remove_file(&path);
        assert_eq!(parsed.deps["openssl"], "3.5");
        assert_eq!(parsed.target.len(), 1);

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
        )
        .unwrap_err()
        .to_string();
        let _ = std::fs::remove_file(&path);
        assert!(err.contains("未知字段 default_components"), "{err}");
    }

    #[test]
    fn missing_product_is_reported() {
        let err = load_err("no-product", "features = []\n");
        assert!(err.contains("缺少 product"), "{err}");
    }

    #[test]
    fn product_layer_must_match_its_directory() {
        let path = temp_path("product-mismatch");
        std::fs::write(&path, "product = \"nginx\"\n").unwrap();
        let ctx = ctx();
        let err = parse_layer(
            &path,
            read_required(&path).unwrap(),
            BundleLayer::Product,
            &ctx,
            Some("php"),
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
            "product = \"php\"\n[deps]\nopenssl = \"3.5\"\n",
        )
        .unwrap();
        std::fs::write(
            root.join("bundles/php/8.5.toml"),
            "product = \"php\"\n[deps]\nopenssl = \"4.0\"\n",
        )
        .unwrap();

        let ctx = ctx();
        let metas = metas();
        let layers = BundleLayers::load(&root, "php", "8.5", &metas, &ctx).unwrap();
        let bundle = layers.effective(&ctx).unwrap();
        // 合并结果必须保留 product，check_product 才能通过。
        assert_eq!(bundle.product, "php");
        // 系列 > 产品 > 全局。
        assert_eq!(bundle.dep_lines["openssl"], "4.0");
        assert_eq!(
            bundle.dep_line_origin("openssl").unwrap().source,
            BundleLayer::Series
        );
        // 全局独有、产品 / 系列没覆盖的槽保留。
        assert_eq!(bundle.dep_lines["zlib"], "1.3");
        assert_eq!(
            bundle.dep_line_origin("zlib").unwrap().source,
            BundleLayer::Global
        );

        // 系列缺文件必须报错，不能当成可选层。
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
            "product = \"php\"\n[deps]\nopenssl = \"3.5\"\n",
        )
        .unwrap();

        let ctx = ctx();
        let layers = BundleLayers::load(&root, "php", "8.5", &[], &ctx).unwrap();
        assert!(layers.product.is_none());
        let bundle = layers.effective(&ctx).unwrap();
        assert_eq!(bundle.dep_lines["openssl"], "3.5");

        // 产品默认文件缺失时跨系列 pass 直接跳过，不报错。
        validate_product_defaults(&root, "php", &[], &catalog(), &ctx).unwrap();

        let _ = std::fs::remove_dir_all(&root);
    }

    #[test]
    fn target_conflicts_inside_one_layer_are_reported() {
        let err = load_err(
            "target-conflict",
            r#"
product = "php"
[target.'cfg(target_os = "linux")'.deps]
openssl = "3.5"
[target.'cfg(unix)'.deps]
openssl = "4.0"
"#,
        );
        assert!(err.contains("多个 [target...] 冲突"), "{err}");
        assert!(err.contains("deps.openssl"), "{err}");
        assert!(err.contains("3.5"), "{err}");
        assert!(err.contains("4.0"), "{err}");
        assert!(err.contains("cfg(target_os"), "{err}");
        assert!(err.contains("cfg(unix)"), "{err}");
    }

    #[test]
    fn target_lists_and_scalars_conflict_only_within_a_layer() {
        let err = load_err(
            "target-domain-conflict",
            r#"
product = "php"
[target.'cfg(target_os = "linux")'.sapi]
default = ["cli"]
[target.'cfg(unix)'.sapi]
default = ["fpm"]
"#,
        );
        assert!(err.contains("sapi.default"), "{err}");

        let err = load_err(
            "target-mode-conflict",
            r#"
product = "php"
[component_presets]
gd = {}
[target.'cfg(target_os = "linux")'.default_components]
gd = { mode = "shared" }
[target.'cfg(unix)'.default_components]
gd = { mode = "static" }
"#,
        );
        assert!(err.contains("default_components.gd.mode"), "{err}");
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
            root.join("bundles/php/defaults.toml"),
            "product = \"php\"\n[target.'cfg(target_os = \"linux\")'.deps]\nopenssl = \"3.5\"\n",
        )
        .unwrap();
        std::fs::write(
            root.join("bundles/php/8.5.toml"),
            "product = \"php\"\n[target.'cfg(target_os = \"linux\")'.deps]\nopenssl = \"4.0\"\n",
        )
        .unwrap();

        let ctx = ctx();
        let metas = metas();
        let bundle = BundleLayers::load(&root, "php", "8.5", &metas, &ctx)
            .unwrap()
            .effective(&ctx)
            .unwrap();
        // 跨层不报冲突，严格按层级覆盖。
        assert_eq!(bundle.dep_lines["openssl"], "4.0");
        let _ = std::fs::remove_dir_all(&root);
    }

    #[test]
    fn product_layer_preset_is_visible_to_series_ref() {
        let root = std::env::temp_dir().join(format!("phprt-bundle-refs-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&root);
        std::fs::create_dir_all(root.join("bundles/php")).unwrap();
        std::fs::write(
            root.join("bundles/php/defaults.toml"),
            r#"product = "php"
[component_presets]
gd = { features = ["jpeg", "webp"] }
[default_components]
gd = { ref = "component_presets.gd", mode = "shared" }
"#,
        )
        .unwrap();
        std::fs::write(
            root.join("bundles/php/8.5.toml"),
            "product = \"php\"\n[default_components]\ngd = { mode = \"static\" }\n",
        )
        .unwrap();

        let ctx = ctx();
        let bundle = BundleLayers::load(&root, "php", "8.5", &[], &ctx)
            .unwrap()
            .effective(&ctx)
            .unwrap();
        // 系列覆盖 mode，继承产品层的 ref；preset 的 Feature 来自产品层。
        assert_eq!(
            bundle.default_components["gd"].reference,
            "component_presets.gd"
        );
        assert_eq!(
            bundle.default_components["gd"].mode.as_deref(),
            Some("static")
        );
        assert_eq!(
            bundle.component_presets["gd"].features,
            vec!["jpeg".to_owned(), "webp".to_owned()]
        );
        let _ = std::fs::remove_dir_all(&root);
    }

    #[test]
    fn cross_layer_ref_with_inline_features_is_an_error() {
        let root = std::env::temp_dir().join(format!("phprt-bundle-refmix-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&root);
        std::fs::create_dir_all(root.join("bundles/php")).unwrap();
        std::fs::write(
            root.join("bundles/php/defaults.toml"),
            r#"product = "php"
[component_presets]
gd = { features = ["jpeg"] }
[default_components]
gd = { ref = "component_presets.gd" }
"#,
        )
        .unwrap();
        std::fs::write(
            root.join("bundles/php/8.5.toml"),
            "product = \"php\"\n[default_components]\ngd = { features = [\"webp\"] }\n",
        )
        .unwrap();

        let ctx = ctx();
        let err = BundleLayers::load(&root, "php", "8.5", &[], &ctx)
            .unwrap()
            .effective(&ctx)
            .unwrap_err()
            .to_string();
        assert!(err.contains("使用 ref 时不能再写 features/deps"), "{err}");
        let _ = std::fs::remove_dir_all(&root);
    }

    #[test]
    fn all_product_series_comes_from_recipe_meta() {
        let metas = metas();
        let php = crate::recipe::all_product_series(&metas, "php").unwrap();
        assert!(php.contains(&"8.5".to_owned()), "{php:?}");
        let mut sorted = php.clone();
        sorted.sort();
        assert_eq!(php, sorted, "结果按 series 排序");
        // 不扫 Bundle 目录：目录里没有的系列不会凭空出现。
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
        let layer = parse_layer(&path, raw, BundleLayer::Global, &ctx, None).unwrap();
        let global = layer.into_global(&path);
        assert_eq!(global.linker.as_deref(), Some("mold"));
        assert_eq!(global.linker_fallback, ["bfd", "system"]);

        let raw: toml::Table = toml::from_str("[toolchain]\nlinker = \"system\"\n").unwrap();
        let layer = parse_layer(&path, raw, BundleLayer::Global, &ctx, None).unwrap();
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
            parse_layer(&path, raw, BundleLayer::Global, &ctx, None)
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

        // 产品层不允许：Linker 是构建环境属性，不是产品属性。
        let raw: toml::Table =
            toml::from_str("product = \"php\"\n[toolchain]\nlinker = \"mold\"\n").unwrap();
        let err = parse_layer(&path, raw, BundleLayer::Series, &ctx, Some("php"))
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
        std::fs::write(root.join("bundles/php/8.5.toml"), "product = \"php\"\n").unwrap();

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
id = "php-8.5"
series = ["8.5"]
version = "8.5.0"
recipe = "php.star"
"#,
        )
        .unwrap();
        std::fs::write(root.join("packages/product/php-8.5/php.star"), "").unwrap();
        std::fs::create_dir_all(root.join("bundles/product/php")).unwrap();
        std::fs::write(
            root.join("bundles/product/php/php@8.5.toml"),
            "product = \"php\"\nseries = \"8.5\"\npackage_name = \"php-8.5\"\ntag = \"default\"\n",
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
        assert!(php86.iter().all(|entry| entry.package_name == "php-8.6"));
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
                "product = \"php\"\nseries = \"8.5\"\npackage_name = \"php-8.5\"\ntag = \"default\"\ndefault = true\n",
                "旧字段 default",
            ),
            (
                "product = \"php\"\nseries = \"8.5\"\npackage_name = \"php-8.5\"\ntag = \"default\"\nname = \"x\"\n",
                "旧字段 name",
            ),
            (
                "product = \"php\"\nseries = \"8.5\"\npackage_name = \"php-8.5\"\ntag = \"default\"\npackage = \"php-8.5\"\n",
                "旧字段 package",
            ),
            (
                "product = \"php\"\nseries = \"8.5\"\npackage_name = \"php-8.5\"\n",
                "缺少 tag",
            ),
            (
                "product = \"php\"\nseries = \"8.5\"\npackage_name = \"php-8.5\"\ntag = \"Bad\"\n",
                "tag",
            ),
            (
                "product = \"php\"\nseries = \"8.5\"\npackage_name = \"php-8.5\"\ntag = \"a--b\"\n",
                "tag",
            ),
            (
                "product = \"php/bad\"\nseries = \"8.5\"\npackage_name = \"php-8.5\"\ntag = \"default\"\n",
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
            "product = \"php\"\nseries = \"8.5\"\npackage_name = \"php-8.5\"\ntag = \"default\"\nfeatures = [\"x\"]\n[deps]\nzlib = \"1.3\"\n",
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
                    "schema = 1\nkind = \"dep\"\nname = \"libdemo\"\nid = \"libdemo\"\nrecipe = \"libdemo.star\"\n",
                )
                .unwrap();
                std::fs::write(root.join("packages/dep/libdemo/libdemo.star"), "").unwrap();
            } else if package == "other" {
                std::fs::create_dir_all(root.join("packages/product/other")).unwrap();
                std::fs::write(
                    root.join("packages/product/other/package.toml"),
                    "schema = 1\nkind = \"product\"\nname = \"other\"\nid = \"other\"\nseries = [\"8.5\"]\nversion = \"8.5.0\"\nrecipe = \"other.star\"\n",
                )
                .unwrap();
                std::fs::write(root.join("packages/product/other/other.star"), "").unwrap();
            }
            std::fs::write(
                &bundle,
                format!("product = \"php\"\nseries = \"8.5\"\npackage_name = \"{package}\"\ntag = \"default\"\n"),
            )
            .unwrap();
            let err = index_of(&root).unwrap_err().to_string();
            assert!(err.contains(needle), "{needle}: {err}");
        }
        std::fs::write(
            &bundle,
            "product = \"php\"\nseries = \"8.5\"\npackage_name = \"php-8.5\"\ntag = \"default\"\n",
        )
        .unwrap();

        // tag 重复。
        std::fs::write(
            root.join("bundles/product/php/duplicate.toml"),
            "product = \"php\"\nseries = \"8.5\"\npackage_name = \"php-8.5\"\ntag = \"default\"\n",
        )
        .unwrap();
        let err = index_of(&root).unwrap_err().to_string();
        assert!(err.contains("重复"), "{err}");
        std::fs::remove_file(root.join("bundles/product/php/duplicate.toml")).unwrap();

        // 不同逻辑产品生成同一个安装目标。
        std::fs::create_dir_all(root.join("packages/product/demo-minimal")).unwrap();
        std::fs::write(
            root.join("packages/product/demo-minimal/package.toml"),
            "schema = 1\nkind = \"product\"\nname = \"demo-minimal\"\nid = \"demo-minimal\"\nseries = [\"8.5\"]\nversion = \"8.5.0\"\nrecipe = \"demo.star\"\n",
        )
        .unwrap();
        std::fs::write(root.join("packages/product/demo-minimal/demo.star"), "").unwrap();
        std::fs::create_dir_all(root.join("bundles/product/demo-minimal")).unwrap();
        std::fs::write(
            root.join("bundles/product/demo-minimal/demo-minimal@8.5.toml"),
            "product = \"demo-minimal\"\nseries = \"8.5\"\npackage_name = \"demo-minimal\"\ntag = \"default\"\n",
        )
        .unwrap();
        std::fs::create_dir_all(root.join("packages/product/demo")).unwrap();
        std::fs::write(
            root.join("packages/product/demo/package.toml"),
            "schema = 1\nkind = \"product\"\nname = \"demo\"\nid = \"demo\"\nseries = [\"8.5\"]\nversion = \"8.5.0\"\nrecipe = \"demo.star\"\n",
        )
        .unwrap();
        std::fs::write(root.join("packages/product/demo/demo.star"), "").unwrap();
        std::fs::create_dir_all(root.join("bundles/product/demo")).unwrap();
        std::fs::write(
            root.join("bundles/product/demo/demo-minimal@8.5.toml"),
            "product = \"demo\"\nseries = \"8.5\"\npackage_name = \"demo\"\ntag = \"minimal\"\n",
        )
        .unwrap();
        let err = index_of(&root).unwrap_err().to_string();
        assert!(err.contains("冲突"), "{err}");
        let _ = std::fs::remove_dir_all(&root);
    }
}
