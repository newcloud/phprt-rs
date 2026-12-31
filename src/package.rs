//! Package / Source 索引：扫描 `packages/` 下的 `package.toml` 和 `source.toml`。
//!
//! 这里只做扫描、严格校验和索引构建，Recipe 由声明阶段按入口路径求值。

use std::collections::{BTreeMap, BTreeSet};
use std::fs;
use std::path::{Component, Path, PathBuf};

use anyhow::{Context, Result, anyhow, bail};
use serde::Deserialize;

use crate::catalog::{Artifact, Catalog};
use crate::recipe::Kind;

/// Repository 中并列的 `packages/` 和 `bundles/`。
#[derive(Debug, Clone)]
pub struct Resources {
    pub root: PathBuf,
    pub packages_root: PathBuf,
}

impl Resources {
    /// 从资源根目录定位 `packages/` 与 `bundles/`。
    pub fn discover(root: &Path) -> Result<Self> {
        let packages_root = root.join("packages");
        if !packages_root.is_dir() {
            bail!("{} 里没有 packages/ 目录", root.display());
        }
        if collect_named_files(&packages_root, "package.toml")?.is_empty() {
            bail!("{} 里没有任何 package.toml", packages_root.display());
        }
        Ok(Self {
            root: root.to_path_buf(),
            packages_root,
        })
    }

    pub fn load(&self) -> Result<(PackageIndex, SourceIndex)> {
        let manifests = collect_named_files(&self.packages_root, "package.toml")?;
        let mut packages = Vec::new();
        let mut by_id = BTreeMap::new();
        for manifest in manifests {
            let package = parse_package(&manifest)?;
            if let Some(previous) = by_id.insert(package.id.clone(), packages.len()) {
                let other: &Package = &packages[previous];
                bail!(
                    "{}: Package id {:?} 重复（已由 {} 使用）",
                    manifest.display(),
                    package.id,
                    other.manifest.display()
                );
            }
            packages.push(package);
        }
        check_identities(&packages)?;
        let sources = SourceIndex::build(&packages)?;
        Ok((PackageIndex { packages, by_id }, sources))
    }
}

fn collect_named_files(dir: &Path, name: &str) -> Result<Vec<PathBuf>> {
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
            out.extend(collect_named_files(&path, name)?);
        } else if path.file_name().and_then(|part| part.to_str()) == Some(name) {
            out.push(path);
        }
    }
    Ok(out)
}

/// 一个 Package 的 `[components.<name>]` 登记。
#[derive(Debug, Clone, Default)]
pub struct ComponentEntry {
    /// 可选的独立 Component Recipe，已验证在 Package 内。
    pub recipe: Option<PathBuf>,
    /// 产品系列 -> 依赖槽 -> 允许版本线。
    #[allow(dead_code)]
    pub deps: BTreeMap<String, BTreeMap<String, Vec<String>>>,
}

/// 外部组件某条版本线的兼容矩阵。
#[derive(Debug, Clone, Default)]
pub struct Compat {
    pub series: Vec<String>,
    pub platform: Option<String>,
    pub deps: BTreeMap<String, Vec<String>>,
    /// 这条版本线使用的组件 Recipe；为空时回落到 Package 顶层 `recipe`。
    pub recipe: Option<PathBuf>,
}

/// 一个 Package 定义（来自 `package.toml`）。
#[derive(Debug, Clone)]
pub struct Package {
    pub kind: Kind,
    /// Package 自然名：Product 为定义名（同系列唯一），Component 为扩展名，
    /// Dep / Tool 为包名。
    pub name: String,
    /// 内部生成的作用域键；不在 `package.toml` 中手写。
    pub id: String,
    /// 逻辑产品 / 宿主产品：Product 可显式声明 `product`，默认等于 name；
    /// Component 为宿主产品。
    pub product: Option<String>,
    /// 源码段（catalog）身份：Product 默认逻辑产品名，Component 默认
    /// `{product}-{name}`，Dep / Tool 默认 name；显式 `catalog` 用于共享源码段。
    pub catalog: String,
    pub manifest: PathBuf,
    /// 顶层 `recipe` 指向的 Star 文件（已通过路径和存在性校验）；组件包可省略，
    /// 改由各 `[compat.<线>].recipe` 提供。
    pub recipe: Option<PathBuf>,
    /// 是否存在 `source.toml` 由文件存在性决定。
    pub source_file: Option<PathBuf>,
    /// 无源码 Product / Tool 的版本；有 `source.toml` 时版本只能来自那里。
    pub version: Option<String>,
    pub series: Vec<String>,
    pub components: BTreeMap<String, ComponentEntry>,
    pub provides: BTreeMap<String, BTreeMap<String, Vec<String>>>,
    pub compat: BTreeMap<String, Compat>,
    /// Dep 按版本线选 Recipe：`[recipes]` 表，版本线 -> Star 文件。
    pub line_recipes: BTreeMap<String, PathBuf>,
    /// Product 专属的最小依赖线约束表：系列 -> 依赖槽 -> 允许版本线。
    pub deps: BTreeMap<String, BTreeMap<String, Vec<String>>>,
}

impl Package {
    /// 顶层 Recipe 路径；组件包没有顶层 Recipe 时取第一条 compat 线的 Recipe。
    ///
    /// 非组件包和组件按版本线选 Recipe 的路径应使用 [`Self::recipe_for_line`]。
    pub fn recipe_path(&self) -> &std::path::Path {
        self.recipe
            .as_deref()
            .or_else(|| {
                self.compat
                    .values()
                    .find_map(|compat| compat.recipe.as_deref())
            })
            .or_else(|| self.line_recipes.values().next().map(PathBuf::as_path))
            .expect("package.toml 解析时已保证存在 recipe")
    }

    /// 某条版本线实际使用的 Recipe：组件 `[compat.<线>].recipe` / Dep `[recipes]`
    /// 逐线优先，否则顶层默认。
    pub fn recipe_for_line(&self, line: &str) -> Result<&std::path::Path> {
        if let Some(recipe) = self.line_recipes.get(line) {
            return Ok(recipe);
        }
        if let Some(recipe) = self
            .compat
            .get(line)
            .and_then(|compat| compat.recipe.as_deref())
        {
            return Ok(recipe);
        }
        if let Some(recipe) = self.recipe.as_deref() {
            return Ok(recipe);
        }
        bail!(
            "{}: compat.{line} 没有 recipe，顶层 recipe 也未提供",
            self.manifest.display()
        )
    }
}

#[derive(Debug, Clone)]
pub struct PackageIndex {
    pub packages: Vec<Package>,
    by_id: BTreeMap<String, usize>,
}

impl PackageIndex {
    pub fn product_by_id(&self, id: &str) -> Option<&Package> {
        self.by_id
            .get(id)
            .map(|index| &self.packages[*index])
            .filter(|package| package.kind == Kind::Product)
    }

    /// 按逻辑产品名和系列查找 Product Package；`(name, series)` 是自然唯一键。
    pub fn product_named_series(&self, name: &str, series: &str) -> Option<&Package> {
        self.packages.iter().find(|package| {
            package.kind == Kind::Product
                && package.name == name
                && package.series.iter().any(|item| item == series)
        })
    }

    #[allow(dead_code)]
    pub fn product(&self, name: &str) -> Option<&Package> {
        self.packages.iter().find(|package| {
            package.kind == Kind::Product && package.product.as_deref() == Some(name)
        })
    }

    #[allow(dead_code)]
    pub fn has_product(&self, name: &str) -> bool {
        self.product(name).is_some()
    }

    #[allow(dead_code)]
    pub fn product_series(&self, name: &str) -> Result<Vec<String>> {
        let mut out = BTreeSet::new();
        for package in self.packages.iter().filter(|package| {
            package.kind == Kind::Product && package.product.as_deref() == Some(name)
        }) {
            out.extend(package.series.iter().cloned());
        }
        if out.is_empty() {
            bail!("Package Index 里没有产品 {name}");
        }
        Ok(out.into_iter().collect())
    }

    /// 全部 source.toml：`(源码段名, 文件路径)`，按 Package 路径排序。
    pub fn source_files(&self) -> Vec<(String, PathBuf)> {
        let mut out: Vec<(String, PathBuf)> = self
            .packages
            .iter()
            .filter_map(|package| {
                package
                    .source_file
                    .as_ref()
                    .map(|path| (package.catalog.clone(), path.clone()))
            })
            .collect();
        out.sort();
        out.dedup();
        out
    }
}

/// 只扫描 Package 清单，列出全部 `source.toml`；不解析 source 内容。
///
/// `catalog update` 用它定位写回目标；即使某个 source.toml 缺 sha256 等字段，
/// 也能先启动 `--fill-sha256` 修复。
pub fn source_file_entries(packages_root: &Path) -> Result<Vec<(String, PathBuf)>> {
    let mut out = Vec::new();
    for manifest in collect_named_files(packages_root, "package.toml")? {
        let package = parse_package(&manifest)?;
        if let Some(path) = package.source_file {
            out.push((package.catalog, path));
        }
    }
    out.sort();
    out.dedup();
    Ok(out)
}

/// 写回后复检单个 `source.toml`：和加载时同一套解析与校验。
pub fn validate_source_file(path: &Path) -> Result<()> {
    parse_source(path).map(|_| ())
}

/// 所有 Source 文件的索引；key 是 Package 的 `catalog` 源码段名。
#[derive(Debug, Clone, Default)]
pub struct SourceIndex {
    pub sources: BTreeMap<String, Source>,
}

#[derive(Debug, Clone)]
pub struct Source {
    pub versions: BTreeMap<String, Vec<Artifact>>,
    /// 顶层 `[upstream]` 单规则；旧写法和合并兼容用。
    #[allow(dead_code)]
    pub upstream: Option<Upstream>,
    /// 每条版本线解析后的查询规则：线内 `upstream = "..."` 引用
    /// `[upstreams.<名字>]`，没写时继承顶层 `[upstream]`。
    #[allow(dead_code)]
    pub line_upstreams: BTreeMap<String, Upstream>,
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Upstream {
    pub url: String,
    pub link: String,
    pub version: Option<String>,
    pub join: Option<String>,
}

impl SourceIndex {
    fn build(packages: &[Package]) -> Result<Self> {
        let mut sources: BTreeMap<String, Source> = BTreeMap::new();
        let mut line_files: BTreeMap<(String, String), PathBuf> = BTreeMap::new();
        for package in packages {
            let Some(path) = &package.source_file else {
                validate_source_absence(package)?;
                continue;
            };
            if package.version.is_some() {
                bail!(
                    "{}: Package {:?} 同时声明了 version 和 source.toml；版本只能来自一处",
                    path.display(),
                    package.name
                );
            }
            let source = parse_source(path)?;
            validate_source_shape(package, &source, path)?;
            // 同一逻辑包名可以由多个 Product Package 定义负责不同版本线
            // （如 php-8.5 与 php-8.6），按“逻辑名 + 版本线”合并。
            for line in source.versions.keys() {
                if let Some(previous) =
                    line_files.insert((package.catalog.clone(), line.clone()), path.clone())
                {
                    bail!(
                        "{}: Package {:?} 的版本线 {line} 与 {} 重复；同一逻辑名同一条线只能由一个包提供",
                        path.display(),
                        package.catalog,
                        previous.display()
                    );
                }
            }
            match sources.entry(package.catalog.clone()) {
                std::collections::btree_map::Entry::Vacant(entry) => {
                    entry.insert(source);
                }
                std::collections::btree_map::Entry::Occupied(mut entry) => {
                    let existing = entry.get_mut();
                    existing.versions.extend(source.versions);
                    existing.line_upstreams.extend(source.line_upstreams);
                    // 多个 source.toml 的规则按各自拥有的版本线解析；顶层
                    // `[upstream]` 只保留一份给旧消费者看，不再要求跨文件一致。
                    if existing.upstream.is_none() {
                        existing.upstream = source.upstream;
                    }
                }
            }
        }
        for package in packages {
            if package.kind != Kind::Product || package.source_file.is_some() {
                continue;
            }
            let lines = sources
                .get(&package.catalog)
                .map(|source| &source.versions)
                .filter(|versions| !versions.is_empty());
            for series in &package.series {
                let shared = lines.is_some_and(|versions| versions.contains_key(series));
                if let Some(version) = &package.version {
                    if shared {
                        bail!(
                            "{}: product package {:?} 声明了 version={version}，但源码线 {series} 由其它 source.toml 提供；版本只能来自一处",
                            package.manifest.display(),
                            package.name
                        );
                    }
                } else if !shared {
                    bail!(
                        "{}: 无源码 product package {:?} 的系列 {series} 没有对应 source.toml 源码线，必须声明 version",
                        package.manifest.display(),
                        package.name
                    );
                }
            }
        }
        Ok(Self { sources })
    }

    pub fn to_catalog(&self) -> Catalog {
        Catalog {
            components: self
                .sources
                .iter()
                .map(|(name, source)| (name.clone(), source.versions.clone()))
                .collect(),
        }
    }
}

fn validate_source_absence(package: &Package) -> Result<()> {
    match package.kind {
        Kind::Component if !package.compat.is_empty() => bail!(
            "{}: component package {:?} 声明了 [compat]，必须有 source.toml",
            package.manifest.display(),
            package.name
        ),
        Kind::Dep if !package.provides.is_empty() => bail!(
            "{}: dep package {:?} 声明了 [provides]，必须有 source.toml",
            package.manifest.display(),
            package.name
        ),
        _ => Ok(()),
    }
}

fn validate_source_shape(package: &Package, source: &Source, path: &Path) -> Result<()> {
    let lines: BTreeSet<&String> = source.versions.keys().collect();
    match package.kind {
        Kind::Product => {
            let series: BTreeSet<&String> = package.series.iter().collect();
            if lines != series {
                bail!(
                    "{}: product {:?} 的 source.toml 版本线 {} 与 package.toml series {} 不一致",
                    path.display(),
                    package.name,
                    fmt_set(&lines),
                    fmt_set(&series)
                );
            }
        }
        Kind::Component => {
            let compat: BTreeSet<&String> = package.compat.keys().collect();
            if lines != compat {
                bail!(
                    "{}: component {:?} 的 source.toml 版本线 {} 与 package.toml [compat] {} 不一致",
                    path.display(),
                    package.name,
                    fmt_set(&lines),
                    fmt_set(&compat)
                );
            }
        }
        Kind::Dep => {
            for line in package.provides.keys() {
                if !source.versions.contains_key(line) {
                    bail!(
                        "{}: dep {:?} 的 [provides] 引用了 source.toml 里不存在的版本线 {line}",
                        path.display(),
                        package.name
                    );
                }
            }
        }
        Kind::Tool => {}
    }
    Ok(())
}

fn fmt_set<T: std::fmt::Display>(set: &BTreeSet<T>) -> String {
    let list: Vec<String> = set.iter().map(|item| item.to_string()).collect();
    format!("{{{}}}", list.join(", "))
}

fn check_identities(packages: &[Package]) -> Result<()> {
    let mut product_series: BTreeMap<(String, String), &Path> = BTreeMap::new();
    let mut component_ids: BTreeSet<(String, String)> = BTreeSet::new();
    let mut dep_names: BTreeSet<String> = BTreeSet::new();
    let mut tool_names: BTreeSet<String> = BTreeSet::new();
    for package in packages {
        match package.kind {
            Kind::Product => {
                for series in &package.series {
                    let key = (package.name.clone(), series.clone());
                    if let Some(previous) = product_series.insert(key, &package.manifest) {
                        bail!(
                            "{}: product {:?}@{series} 重复定义（已由 {} 声明）；同一名称与系列只能有一个 Product Package",
                            package.manifest.display(),
                            package.name,
                            previous.display()
                        );
                    }
                }
            }
            Kind::Component => {
                let product = package.product.clone().unwrap_or_default();
                if !component_ids.insert((product.clone(), package.name.clone())) {
                    bail!(
                        "{}: 外部组件 ({product}, {}) 重复定义；同一宿主产品下组件名必须唯一",
                        package.manifest.display(),
                        package.name
                    );
                }
                check_builtin_conflict(package, packages)?;
            }
            Kind::Dep => {
                if !dep_names.insert(package.name.clone()) {
                    bail!(
                        "{}: dep {:?} 重复定义；依赖包当前要求名称唯一",
                        package.manifest.display(),
                        package.name
                    );
                }
            }
            Kind::Tool => {
                if !tool_names.insert(package.name.clone()) {
                    bail!(
                        "{}: tool {:?} 重复定义；工具包当前要求名称唯一",
                        package.manifest.display(),
                        package.name
                    );
                }
            }
        }
    }
    Ok(())
}

/// 同一逻辑产品下，外部组件不能和某个产品包内置登记在同系列冲突（§9 的最小检查）。
fn check_builtin_conflict(component: &Package, packages: &[Package]) -> Result<()> {
    let Some(product_name) = &component.product else {
        return Ok(());
    };
    let series: BTreeSet<&String> = component
        .compat
        .values()
        .flat_map(|entry| entry.series.iter())
        .collect();
    for product in packages.iter().filter(|package| {
        package.kind == Kind::Product
            && package.product.as_deref() == Some(product_name.as_str())
            && package.components.contains_key(&component.name)
    }) {
        let product_series: BTreeSet<&String> = product.series.iter().collect();
        if series.iter().any(|line| product_series.contains(line)) {
            bail!(
                "{}: 逻辑组件 ({product_name}, {}) 同时由产品包 {} 内置登记和外部组件包提供，系列重叠于 {}",
                component.manifest.display(),
                component.name,
                product.manifest.display(),
                series
                    .intersection(&product_series)
                    .map(|s| s.as_str())
                    .collect::<Vec<_>>()
                    .join(", ")
            );
        }
    }
    Ok(())
}

// ---------------------------------------------------------------------------
// package.toml
// ---------------------------------------------------------------------------

const COMMON_KEYS: &[&str] = &["schema", "kind", "name", "catalog", "recipe"];

fn parse_package(path: &Path) -> Result<Package> {
    let text = fs::read_to_string(path).with_context(|| format!("读不到 {}", path.display()))?;
    let table: toml::Table =
        toml::from_str(&text).with_context(|| format!("{} 不是合法的 TOML", path.display()))?;
    let at = path.display();
    let schema = table
        .get("schema")
        .ok_or_else(|| anyhow!("{at}: 缺少必填字段 schema"))?
        .as_integer()
        .ok_or_else(|| anyhow!("{at}: schema 必须是整数"))?;
    if schema != 1 {
        bail!("{at}: schema={schema} 不受支持；当前只接受 1");
    }
    let kind_text = required_string(&table, "kind", path)?;
    let kind = match kind_text.as_str() {
        "product" => Kind::Product,
        "component" => Kind::Component,
        "dep" => Kind::Dep,
        "tool" => Kind::Tool,
        other => bail!("{at}: kind={other} 不合法，只能是 product / component / dep / tool"),
    };
    let name = required_string(&table, "name", path)?;
    if name.trim().is_empty() {
        bail!("{at}: name 不能为空");
    }
    let catalog = match table.get("catalog") {
        Some(value) => {
            let text = value
                .as_str()
                .ok_or_else(|| anyhow!("{at}: catalog 必须是字符串"))?;
            if text.trim().is_empty() {
                bail!("{at}: catalog 不能为空");
            }
            Some(text.to_owned())
        }
        None => None,
    };
    let root = path
        .parent()
        .ok_or_else(|| anyhow!("{at}: package.toml 没有父目录"))?
        .to_path_buf();
    let recipe = match table.get("recipe") {
        Some(_) => {
            let recipe_text = required_string(&table, "recipe", path)?;
            Some(resolve_package_file(&root, &recipe_text, "recipe", path)?)
        }
        None if kind == Kind::Component => None,
        None if kind == Kind::Dep && table.contains_key("recipes") => None,
        None => bail!("{at}: 缺少必填字段 recipe"),
    };

    let mut allowed = COMMON_KEYS.to_vec();
    match kind {
        Kind::Product => allowed.extend([
            "series",
            "product",
            "extendable",
            "components",
            "component_recipes",
            "core_components",
            "deps",
            "version",
        ]),
        Kind::Component => allowed.extend(["product", "compat"]),
        Kind::Dep => allowed.extend(["provides", "recipes"]),
        Kind::Tool => allowed.push("version"),
    }
    for key in table.keys() {
        if !allowed.iter().any(|item| item == key) {
            bail!(
                "{at}: 字段 {key} 不允许出现在 {} package 中（允许：{}）",
                kind.as_str(),
                allowed.join(", ")
            );
        }
    }

    let mut series = Vec::new();
    let mut version = None;
    let mut extendable = false;
    let mut product = None;
    let mut components = BTreeMap::new();
    let mut provides = BTreeMap::new();
    let mut line_recipes = BTreeMap::new();
    let mut compat = BTreeMap::new();
    let mut deps = BTreeMap::new();

    match kind {
        Kind::Product => {
            let value = table
                .get("series")
                .ok_or_else(|| anyhow!("{at}: product package 缺少 series"))?;
            series = parse_product_series(value, path)?;
            let logical_product = match table.get("product") {
                Some(value) => {
                    let text = value
                        .as_str()
                        .ok_or_else(|| anyhow!("{at}: product 必须是字符串"))?;
                    if text.trim().is_empty() {
                        bail!("{at}: product 不能为空");
                    }
                    text.to_owned()
                }
                None => name.clone(),
            };
            product = Some(logical_product);
            if let Some(value) = table.get("version") {
                version = Some(parse_version_field(value, path)?);
            }
            if let Some(value) = table.get("extendable") {
                extendable = value
                    .as_bool()
                    .ok_or_else(|| anyhow!("{at}: extendable 必须是布尔值"))?;
            }
            let mut recipe_components = BTreeSet::new();
            let mut recipe_files: BTreeMap<PathBuf, String> = BTreeMap::new();
            if let Some(value) = table.get("component_recipes") {
                let body = value
                    .as_table()
                    .ok_or_else(|| anyhow!("{at}: [component_recipes] 必须是表"))?;
                for (component, path_value) in body {
                    if component.trim().is_empty() {
                        bail!("{at}: [component_recipes] 里有空组件名");
                    }
                    let recipe_text = path_value.as_str().ok_or_else(|| {
                        anyhow!("{at}: component_recipes.{component} 必须是字符串")
                    })?;
                    let (recipe_path, real) = resolve_package_file_with_real(
                        &root,
                        recipe_text,
                        &format!("component_recipes.{component}"),
                        path,
                    )?;
                    if let Some(previous) = recipe_files.insert(real, component.clone()) {
                        bail!(
                            "{at}: component_recipes.{component} 与 component_recipes.{previous} 指向同一个 Recipe 文件 {recipe_text}"
                        );
                    }
                    recipe_components.insert(component.clone());
                    components.insert(
                        component.clone(),
                        ComponentEntry {
                            recipe: Some(recipe_path),
                            deps: BTreeMap::new(),
                        },
                    );
                }
            }
            let mut core_components = BTreeSet::new();
            if let Some(value) = table.get("core_components") {
                for component in parse_string_list(value, path, "core_components", true)? {
                    if recipe_components.contains(&component) {
                        bail!(
                            "{at}: core_components 里的 {component} 同时出现在 [component_recipes] 中"
                        );
                    }
                    core_components.insert(component.clone());
                    components.insert(component, ComponentEntry::default());
                }
            }
            if let Some(value) = table.get("components") {
                let body = value
                    .as_table()
                    .ok_or_else(|| anyhow!("{at}: [components] 必须是表"))?;
                for (component, entry) in body {
                    if component.trim().is_empty() {
                        bail!("{at}: [components] 里有空组件名");
                    }
                    let entry_table = entry
                        .as_table()
                        .ok_or_else(|| anyhow!("{at}: components.{component} 必须是表"))?;
                    if entry_table.contains_key("recipe") {
                        bail!(
                            "{at}: components.{component}.recipe 已移除；请在 [component_recipes] 里登记 {component} 的 Recipe"
                        );
                    }
                    for key in entry_table.keys() {
                        if key != "deps" {
                            bail!("{at}: components.{component} 的未知字段 {key}（只允许 deps）");
                        }
                    }
                    if core_components.contains(component.as_str()) {
                        bail!("{at}: components.{component} 是核心组件，不能声明 deps");
                    }
                    if !recipe_components.contains(component.as_str()) {
                        bail!(
                            "{at}: components.{component} 未在 [component_recipes] 登记；核心组件请写到 core_components"
                        );
                    }
                    let component_deps = match entry_table.get("deps") {
                        Some(value) => parse_product_deps(
                            value,
                            path,
                            &series,
                            &format!("components.{component}.deps"),
                        )?,
                        None => BTreeMap::new(),
                    };
                    let entry = components
                        .get_mut(component.as_str())
                        .expect("component_recipes 已插入组件");
                    entry.deps = component_deps;
                }
            }
            if let Some(value) = table.get("deps") {
                deps = parse_product_deps(value, path, &series, "deps")?;
            }
        }
        Kind::Component => {
            let value = table
                .get("product")
                .ok_or_else(|| anyhow!("{at}: component package 缺少 product"))?;
            let text = value
                .as_str()
                .ok_or_else(|| anyhow!("{at}: product 必须是字符串"))?;
            if text.trim().is_empty() {
                bail!("{at}: product 不能为空");
            }
            product = Some(text.to_owned());
            let value = table
                .get("compat")
                .ok_or_else(|| anyhow!("{at}: component package 缺少 [compat]"))?;
            let body = value
                .as_table()
                .ok_or_else(|| anyhow!("{at}: [compat] 必须是表"))?;
            for (line, entry) in body {
                if line.trim().is_empty() {
                    bail!("{at}: [compat] 里有空版本线");
                }
                let entry_table = entry
                    .as_table()
                    .ok_or_else(|| anyhow!("{at}: compat.{line} 必须是表"))?;
                for key in entry_table.keys() {
                    if !matches!(key.as_str(), "series" | "platform" | "deps" | "recipe") {
                        bail!(
                            "{at}: compat.{line} 的未知字段 {key}（只允许 series / platform / deps / recipe）"
                        );
                    }
                }
                let compat_recipe = match entry_table.get("recipe") {
                    Some(value) => {
                        let text = value
                            .as_str()
                            .ok_or_else(|| anyhow!("{at}: compat.{line}.recipe 必须是字符串"))?;
                        Some(resolve_package_file(
                            &root,
                            text,
                            &format!("compat.{line}.recipe"),
                            path,
                        )?)
                    }
                    None => None,
                };
                let series_value = entry_table
                    .get("series")
                    .ok_or_else(|| anyhow!("{at}: compat.{line} 缺少 series"))?;
                let compat_series =
                    parse_string_list(series_value, path, &format!("compat.{line}.series"), true)?;
                let platform = match entry_table.get("platform") {
                    Some(value) => {
                        let text = value
                            .as_str()
                            .ok_or_else(|| anyhow!("{at}: compat.{line}.platform 必须是字符串"))?;
                        if text.trim().is_empty() {
                            bail!("{at}: compat.{line}.platform 不能为空");
                        }
                        Some(text.to_owned())
                    }
                    None => None,
                };
                let compat_deps = match entry_table.get("deps") {
                    Some(value) => {
                        parse_dep_line_table(value, path, &format!("compat.{line}.deps"))?
                    }
                    None => BTreeMap::new(),
                };
                compat.insert(
                    line.clone(),
                    Compat {
                        series: compat_series,
                        platform,
                        deps: compat_deps,
                        recipe: compat_recipe,
                    },
                );
            }
            if recipe.is_none() {
                if compat.is_empty() {
                    bail!(
                        "{at}: component package 缺少 recipe（顶层未写，且没有 [compat.<线>] 可指定）"
                    );
                }
                for line in compat.keys() {
                    if compat[line].recipe.is_none() {
                        bail!("{at}: compat.{line} 缺少 recipe（顶层 recipe 未提供）");
                    }
                }
            }
        }
        Kind::Dep => {
            if let Some(value) = table.get("recipes") {
                let body = value
                    .as_table()
                    .ok_or_else(|| anyhow!("{at}: [recipes] 必须是表"))?;
                if body.is_empty() {
                    bail!("{at}: [recipes] 不能为空");
                }
                for (line, file) in body {
                    if line.trim().is_empty() {
                        bail!("{at}: [recipes] 里有空版本线");
                    }
                    let text = file
                        .as_str()
                        .ok_or_else(|| anyhow!("{at}: recipes.{line} 必须是字符串"))?;
                    line_recipes.insert(
                        line.clone(),
                        resolve_package_file(&root, text, &format!("recipes.{line}"), path)?,
                    );
                }
            }
            if let Some(value) = table.get("provides") {
                let body = value
                    .as_table()
                    .ok_or_else(|| anyhow!("{at}: [provides] 必须是表"))?;
                for (line, slots) in body {
                    if line.trim().is_empty() {
                        bail!("{at}: [provides] 里有空版本线");
                    }
                    let slots_table = slots
                        .as_table()
                        .ok_or_else(|| anyhow!("{at}: provides.{line} 必须是表"))?;
                    let mut parsed = BTreeMap::new();
                    for (slot, lines) in slots_table {
                        if slot.trim().is_empty() {
                            bail!("{at}: provides.{line} 里有空依赖槽名");
                        }
                        let values = parse_string_list(
                            lines,
                            path,
                            &format!("provides.{line}.{slot}"),
                            true,
                        )?;
                        parsed.insert(slot.clone(), values);
                    }
                    provides.insert(line.clone(), parsed);
                }
            }
        }
        Kind::Tool => {
            if let Some(value) = table.get("version") {
                version = Some(parse_version_field(value, path)?);
            }
        }
    }

    let catalog = match catalog {
        Some(catalog) => catalog,
        None if kind == Kind::Product => product.as_deref().unwrap_or(&name).to_owned(),
        None if kind == Kind::Component => format!(
            "{}-{}",
            product
                .as_deref()
                .expect("component 已在解析时要求 product"),
            name
        ),
        None => name.clone(),
    };
    // Package 定义没有手写 id；内部键按作用域生成，保证跨类型不冲突且可稳定引用。
    let id = match kind {
        Kind::Product => format!("product:{name}:{}", series.join(",")),
        Kind::Component => format!(
            "component:{}:{name}",
            product
                .as_deref()
                .expect("component 已在解析时要求 product")
        ),
        Kind::Dep => format!("dep:{name}"),
        Kind::Tool => format!("tool:{name}"),
    };
    let source_file = root.join("source.toml");
    let source_file = if source_file.is_file() {
        Some(source_file)
    } else {
        None
    };

    let _ = (schema, extendable);
    Ok(Package {
        kind,
        name,
        catalog,
        id,
        manifest: path.to_path_buf(),
        recipe,
        source_file,
        version,
        series,
        product,
        components,
        provides,
        compat,
        line_recipes,
        deps,
    })
}

fn parse_version_field(value: &toml::Value, path: &Path) -> Result<String> {
    let text = value
        .as_str()
        .ok_or_else(|| anyhow!("{}: version 必须是字符串", path.display()))?;
    if text.trim().is_empty() {
        bail!("{}: version 不能为空", path.display());
    }
    Ok(text.to_owned())
}

fn required_string(table: &toml::Table, key: &str, path: &Path) -> Result<String> {
    let value = table
        .get(key)
        .ok_or_else(|| anyhow!("{}: 缺少必填字段 {key}", path.display()))?;
    let text = value
        .as_str()
        .ok_or_else(|| anyhow!("{}: {key} 必须是字符串", path.display()))?;
    if key != "recipe" && text.is_empty() {
        bail!("{}: {key} 不能为空", path.display());
    }
    Ok(text.to_owned())
}

fn parse_product_series(value: &toml::Value, path: &Path) -> Result<Vec<String>> {
    if let Some(text) = value.as_str() {
        if text.trim().is_empty() {
            bail!("{}: series 不能为空", path.display());
        }
        return Ok(vec![text.to_owned()]);
    }
    if value.is_array() {
        let list = parse_string_list(value, path, "series", true)?;
        if list.len() < 2 {
            bail!(
                "{}: 多系列 series 至少需要两个元素；单系列请写成字符串 series = \"...\"",
                path.display()
            );
        }
        return Ok(list);
    }
    bail!("{}: series 必须是字符串或字符串数组", path.display())
}

fn parse_product_deps(
    value: &toml::Value,
    path: &Path,
    package_series: &[String],
    field: &str,
) -> Result<BTreeMap<String, BTreeMap<String, Vec<String>>>> {
    if package_series.len() != 1 {
        return parse_component_deps(value, path, package_series, field);
    }
    let table = value
        .as_table()
        .ok_or_else(|| anyhow!("{}: {field} 必须是表", path.display()))?;
    for (slot, lines) in table {
        if lines.is_table() {
            bail!(
                "{}: {field}.{slot} 是系列键；单系列 Package 的 {field} 直接写依赖槽，不写系列层",
                path.display()
            );
        }
    }
    let parsed = parse_dep_line_table(value, path, field)?;
    let mut out = BTreeMap::new();
    out.insert(package_series[0].clone(), parsed);
    Ok(out)
}

fn parse_string_list(
    value: &toml::Value,
    path: &Path,
    field: &str,
    nonempty: bool,
) -> Result<Vec<String>> {
    let items = value
        .as_array()
        .ok_or_else(|| anyhow!("{}: {field} 必须是字符串数组", path.display()))?;
    if nonempty && items.is_empty() {
        bail!("{}: {field} 不能为空", path.display());
    }
    let mut out = Vec::new();
    for item in items {
        let text = item
            .as_str()
            .ok_or_else(|| anyhow!("{}: {field} 里必须是字符串", path.display()))?;
        if text.trim().is_empty() {
            bail!("{}: {field} 里有空名字", path.display());
        }
        if out.iter().any(|existing: &String| existing == text) {
            bail!("{}: {field} 重复: {text}", path.display());
        }
        out.push(text.to_owned());
    }
    Ok(out)
}

fn parse_dep_line_table(
    value: &toml::Value,
    path: &Path,
    field: &str,
) -> Result<BTreeMap<String, Vec<String>>> {
    let table = value
        .as_table()
        .ok_or_else(|| anyhow!("{}: {field} 必须是表", path.display()))?;
    let mut out = BTreeMap::new();
    for (slot, lines) in table {
        if slot.trim().is_empty() {
            bail!("{}: {field} 里有空依赖槽名", path.display());
        }
        let values = parse_string_list(lines, path, &format!("{field}.{slot}"), true)?;
        out.insert(slot.clone(), values);
    }
    Ok(out)
}

fn parse_component_deps(
    value: &toml::Value,
    path: &Path,
    package_series: &[String],
    field: &str,
) -> Result<BTreeMap<String, BTreeMap<String, Vec<String>>>> {
    let table = value
        .as_table()
        .ok_or_else(|| anyhow!("{}: {field} 必须是表", path.display()))?;
    let mut out = BTreeMap::new();
    for (series, deps) in table {
        if !package_series.iter().any(|item| item == series) {
            bail!(
                "{}: {field} 的系列 {series} 不在 product package 的 series 里（{}）",
                path.display(),
                package_series.join(", ")
            );
        }
        out.insert(
            series.clone(),
            parse_dep_line_table(deps, path, &format!("{field}.{series}"))?,
        );
    }
    Ok(out)
}

fn resolve_package_file(root: &Path, rel: &str, field: &str, manifest: &Path) -> Result<PathBuf> {
    Ok(resolve_package_file_with_real(root, rel, field, manifest)?.0)
}

fn resolve_package_file_with_real(
    root: &Path,
    rel: &str,
    field: &str,
    manifest: &Path,
) -> Result<(PathBuf, PathBuf)> {
    let at = manifest.display();
    if rel.trim().is_empty() {
        bail!("{at}: {field} 不能为空");
    }
    let path = Path::new(rel);
    if path.is_absolute()
        || path
            .components()
            .any(|part| !matches!(part, Component::Normal(_)))
    {
        bail!("{at}: {field}={rel} 必须是 Package 内的相对路径");
    }
    if path.extension().and_then(|ext| ext.to_str()) != Some("star") {
        bail!("{at}: {field}={rel} 必须是 .star 文件");
    }
    let candidate = root.join(path);
    let root_real =
        fs::canonicalize(root).with_context(|| format!("{at}: 解析 Package 目录失败"))?;
    let real = fs::canonicalize(&candidate)
        .with_context(|| format!("{at}: {field} 指向的文件不存在: {rel}"))?;
    if !real.starts_with(&root_real) {
        bail!("{at}: {field}={rel} 解析后越出 Package 根目录");
    }
    if !real.is_file() {
        bail!("{at}: {field}={rel} 不是文件");
    }
    Ok((candidate, real))
}

// ---------------------------------------------------------------------------
// source.toml
// ---------------------------------------------------------------------------

#[derive(Debug, Deserialize)]
#[serde(deny_unknown_fields)]
struct SourceFile {
    versions: BTreeMap<String, SourceVersion>,
    #[serde(default)]
    upstream: Option<UpstreamFile>,
    #[serde(default)]
    upstreams: BTreeMap<String, UpstreamFile>,
}

#[derive(Debug, Deserialize)]
#[serde(deny_unknown_fields)]
struct SourceVersion {
    artifacts: Vec<SourceArtifact>,
    #[serde(default)]
    upstream: Option<String>,
}

#[derive(Debug, Deserialize)]
#[serde(deny_unknown_fields)]
struct SourceArtifact {
    version: String,
    url: String,
    #[serde(default)]
    sha256: String,
}

#[derive(Debug, Deserialize)]
#[serde(deny_unknown_fields)]
struct UpstreamFile {
    url: String,
    link: String,
    #[serde(default)]
    version: Option<String>,
    #[serde(default)]
    join: Option<String>,
}

fn parse_source(path: &Path) -> Result<Source> {
    let text = fs::read_to_string(path).with_context(|| format!("读不到 {}", path.display()))?;
    let raw: SourceFile = toml::from_str(&text)
        .with_context(|| format!("{} 不是合法的 source.toml", path.display()))?;
    let SourceFile {
        versions: raw_versions,
        upstream: raw_upstream,
        upstreams: raw_upstreams,
    } = raw;
    if raw_versions.is_empty() {
        bail!("{}: source.toml 的 [versions] 不能为空", path.display());
    }
    let default_upstream = raw_upstream
        .map(|upstream| parse_upstream_rule(upstream, "[upstream]", path))
        .transpose()?;
    let mut named_upstreams = BTreeMap::new();
    for (name, upstream) in raw_upstreams {
        if name.trim().is_empty() {
            bail!("{}: [upstreams] 里有空规则名", path.display());
        }
        let rule = parse_upstream_rule(upstream, &format!("[upstreams.{name}]"), path)?;
        named_upstreams.insert(name, rule);
    }
    let mut versions = BTreeMap::new();
    let mut line_upstreams = BTreeMap::new();
    for (line, value) in raw_versions {
        if line.trim().is_empty() {
            bail!("{}: [versions] 里有空版本线", path.display());
        }
        if value.artifacts.is_empty() {
            bail!("{}: versions.{line}.artifacts 不能为空", path.display());
        }
        let rule = match value.upstream {
            Some(name) => {
                if name.trim().is_empty() {
                    bail!("{}: versions.{line}.upstream 不能为空", path.display());
                }
                let Some(rule) = named_upstreams.get(&name) else {
                    bail!(
                        "{}: versions.{line}.upstream 引用了不存在的 [upstreams.{name}]",
                        path.display()
                    );
                };
                Some(rule.clone())
            }
            None => default_upstream.clone(),
        };
        if let Some(rule) = rule {
            line_upstreams.insert(line.clone(), rule);
        }
        let mut seen = BTreeSet::new();
        let mut artifacts = Vec::new();
        for artifact in value.artifacts {
            if artifact.version.trim().is_empty() {
                bail!(
                    "{}: versions.{line} 有 artifact 缺少 version",
                    path.display()
                );
            }
            if artifact.url.trim().is_empty() {
                bail!(
                    "{}: versions.{line}.{} 缺少 url",
                    path.display(),
                    artifact.version
                );
            }
            if !seen.insert(artifact.version.clone()) {
                bail!(
                    "{}: versions.{line} 的补丁 {} 重复",
                    path.display(),
                    artifact.version
                );
            }
            artifacts.push(Artifact {
                version: artifact.version,
                url: artifact.url,
                sha256: artifact.sha256,
            });
        }
        versions.insert(line, artifacts);
    }
    Ok(Source {
        versions,
        upstream: default_upstream,
        line_upstreams,
    })
}

fn parse_upstream_rule(upstream: UpstreamFile, label: &str, path: &Path) -> Result<Upstream> {
    if upstream.url.trim().is_empty() || upstream.link.trim().is_empty() {
        bail!("{}: {label} 的 url / link 不能为空", path.display());
    }
    if let Some(version) = &upstream.version
        && version.trim().is_empty()
    {
        bail!("{}: {label}.version 不能为空", path.display());
    }
    if let Some(join) = &upstream.join
        && join.trim().is_empty()
    {
        bail!("{}: {label}.join 不能为空", path.display());
    }
    Ok(Upstream {
        url: upstream.url,
        link: upstream.link,
        version: upstream.version,
        join: upstream.join,
    })
}

#[cfg(test)]
mod tests {
    use super::*;

    fn repo_root() -> PathBuf {
        PathBuf::from(env!("CARGO_MANIFEST_DIR"))
    }

    fn temp_package(name: &str, manifest: &str) -> PathBuf {
        let dir = std::env::temp_dir().join(format!("phprt-package-{name}-{}", std::process::id()));
        let _ = fs::remove_dir_all(&dir);
        fs::create_dir_all(&dir).unwrap();
        fs::write(dir.join("recipe.star"), "TARGET = {}\n").unwrap();
        fs::write(dir.join("package.toml"), manifest).unwrap();
        dir
    }

    #[test]
    fn package_catalog_defaults_to_name_and_can_alias_source_segment() {
        let dir = temp_package(
            "catalog-default",
            "schema = 1\nkind = \"dep\"\nname = \"zlib\"\nrecipe = \"recipe.star\"\n",
        );
        let package = parse_package(&dir.join("package.toml")).unwrap();
        assert_eq!(package.name, "zlib");
        assert_eq!(package.catalog, "zlib");
        let _ = fs::remove_dir_all(dir);

        let dir = temp_package(
            "catalog-alias",
            "schema = 1\nkind = \"dep\"\nname = \"zlib-ng-compat\"\ncatalog = \"zlib-ng\"\nrecipe = \"recipe.star\"\n",
        );
        let package = parse_package(&dir.join("package.toml")).unwrap();
        assert_eq!(package.name, "zlib-ng-compat");
        assert_eq!(package.catalog, "zlib-ng");
        let _ = fs::remove_dir_all(dir);
    }

    #[test]
    fn repository_index_loads_nginx_closure() {
        let resources = Resources::discover(&repo_root()).unwrap();
        let (index, sources) = resources.load().unwrap();
        let product = index.product("nginx").unwrap();
        assert_eq!(product.id, "product:nginx:1.29,1.30,1.31");
        assert_eq!(product.series, ["1.29", "1.30", "1.31"]);
        assert_eq!(product.deps["1.29"]["openssl"], ["3.0", "3.5", "4.0"]);

        let component = index
            .packages
            .iter()
            .find(|package| package.kind == Kind::Component && package.name == "lua-nginx-module")
            .unwrap();
        assert_eq!(component.product.as_deref(), Some("nginx"));
        assert_eq!(component.compat["0.10"].series, ["1.29", "1.30", "1.31"]);

        let provider = index
            .packages
            .iter()
            .find(|package| package.kind == Kind::Dep && package.name == "zlib-ng-compat")
            .unwrap();
        assert_eq!(provider.provides["2.3"]["zlib"], ["1.3"]);

        let catalog = sources.to_catalog();
        assert_eq!(catalog.get("nginx", "1.29").unwrap().version, "1.29.8");
        assert_eq!(provider.catalog, "zlib-ng");
        assert_eq!(catalog.get("zlib-ng", "2.3").unwrap().version, "2.3.3");
        assert!(sources.sources["nginx"].upstream.is_some());
        assert!(!sources.sources.contains_key("perl"));
    }

    #[test]
    fn libpq_uses_named_upstreams_per_line_as_demo() {
        let resources = Resources::discover(&repo_root()).unwrap();
        let (_index, sources) = resources.load().unwrap();
        let source = &sources.sources["libpq"];
        assert!(source.upstream.is_none());
        assert_eq!(source.line_upstreams.len(), 2);
        assert_eq!(
            source.line_upstreams["18"].link,
            r#"href="v(?P<link>18\.[0-9]+)/""#
        );
        assert_eq!(
            source.line_upstreams["19"].link,
            r#"href="v(?P<link>19\.[0-9]+)/""#
        );
        let catalog = sources.to_catalog();
        assert_eq!(catalog.get("libpq", "18").unwrap().version, "18.7");
        assert_eq!(catalog.get("libpq", "19").unwrap().version, "19.0");
    }

    #[test]
    fn source_artifact_without_sha256_parses_as_empty() {
        let dir = temp_package(
            "no-sha256",
            "schema = 1\nkind = \"dep\"\nname = \"demo\"\nrecipe = \"recipe.star\"\n",
        );
        let path = dir.join("source.toml");
        fs::write(
            &path,
            r#"[versions."1.0"]
artifacts = [
  { version = "1.0.1", url = "https://x/demo-1.0.1.tar.gz" },
  { version = "1.0.0", url = "https://x/demo-1.0.0.tar.gz", sha256 = "" },
]
"#,
        )
        .unwrap();
        let source = parse_source(&path).unwrap();
        let artifacts = &source.versions["1.0"];
        assert!(
            artifacts.iter().all(|a| a.sha256.is_empty()),
            "{artifacts:?}"
        );
    }

    #[test]
    fn named_upstream_reference_must_exist_and_line_can_inherit_default() {
        let dir = temp_package(
            "upstream-named",
            "schema = 1\nkind = \"dep\"\nname = \"demo\"\nrecipe = \"recipe.star\"\n",
        );
        let path = dir.join("source.toml");
        fs::write(
            &path,
            r#"[versions."1.0"]
artifacts = [{ version = "1.0.0", url = "https://x/demo-1.0.0.tar.gz", sha256 = "a" }]

[upstream]
url = "https://x/"
link = '(?P<link>demo-[0-9.]+\\.tar\\.gz)'
version = 'demo-(?P<version>[0-9.]+)\\.tar\\.gz'

[upstreams.one]
url = "https://y/"
link = '(?P<link>demo-[0-9.]+\\.tar\\.gz)'
version = 'demo-(?P<version>[0-9.]+)\\.tar\\.gz'
"#,
        )
        .unwrap();
        let source = parse_source(&path).unwrap();
        assert_eq!(source.line_upstreams["1.0"].url, "https://x/");
        assert!(source.upstream.is_some());

        fs::write(
            &path,
            r#"[versions."1.0"]
upstream = "missing"
artifacts = [{ version = "1.0.0", url = "https://x/demo-1.0.0.tar.gz", sha256 = "a" }]

[upstreams.one]
url = "https://y/"
link = '(?P<link>demo-[0-9.]+\\.tar\\.gz)'
version = 'demo-(?P<version>[0-9.]+)\\.tar\\.gz'
"#,
        )
        .unwrap();
        let err = parse_source(&path).unwrap_err().to_string();
        assert!(
            err.contains("versions.1.0.upstream") && err.contains("[upstreams.missing]"),
            "{err}"
        );
        let _ = fs::remove_dir_all(dir);
    }

    #[test]
    fn component_selects_recipe_per_compat_line() {
        let dir = temp_package(
            "per-line",
            r#"
schema = 1
kind = "component"
name = "demo"
product = "php"

[compat."1.0"]
recipe = "demo-1.0.star"
series = ["8.0"]

[compat."2.0"]
recipe = "demo-2.0.star"
series = ["8.5"]
"#,
        );
        fs::write(dir.join("demo-1.0.star"), "TARGET = {}\n").unwrap();
        fs::write(dir.join("demo-2.0.star"), "TARGET = {}\n").unwrap();
        let package = parse_package(&dir.join("package.toml")).unwrap();
        assert!(package.recipe.is_none());
        assert_eq!(
            package.recipe_for_line("1.0").unwrap(),
            dir.join("demo-1.0.star")
        );
        assert_eq!(
            package.recipe_for_line("2.0").unwrap(),
            dir.join("demo-2.0.star")
        );
        assert_eq!(package.recipe_path(), dir.join("demo-1.0.star"));
        let _ = fs::remove_dir_all(dir);
    }

    #[test]
    fn dep_selects_recipe_per_line() {
        let dir = temp_package(
            "dep-per-line",
            r#"
schema = 1
kind = "dep"
name = "demo"

[recipes]
"1.1" = "demo-1.star"
"3.0" = "demo-3.star"
"3.5" = "demo-3.star"
"#,
        );
        fs::write(dir.join("demo-1.star"), "TARGET = {}\n").unwrap();
        fs::write(dir.join("demo-3.star"), "TARGET = {}\n").unwrap();
        let package = parse_package(&dir.join("package.toml")).unwrap();
        assert!(package.recipe.is_none());
        assert_eq!(
            package.recipe_for_line("1.1").unwrap(),
            dir.join("demo-1.star")
        );
        assert_eq!(
            package.recipe_for_line("3.5").unwrap(),
            dir.join("demo-3.star")
        );
        assert!(package.recipe_for_line("9.9").is_err());
        let _ = fs::remove_dir_all(dir);
    }

    #[test]
    fn component_top_level_recipe_is_fallback_and_line_overrides() {
        let dir = temp_package(
            "per-line-fallback",
            r#"
schema = 1
kind = "component"
name = "demo"
product = "php"
recipe = "recipe.star"

[compat."1.0"]
series = ["8.0"]

[compat."2.0"]
recipe = "demo-2.0.star"
series = ["8.5"]
"#,
        );
        fs::write(dir.join("demo-2.0.star"), "TARGET = {}\n").unwrap();
        let package = parse_package(&dir.join("package.toml")).unwrap();
        assert_eq!(
            package.recipe_for_line("1.0").unwrap(),
            dir.join("recipe.star")
        );
        assert_eq!(
            package.recipe_for_line("2.0").unwrap(),
            dir.join("demo-2.0.star")
        );
        let _ = fs::remove_dir_all(dir);
    }

    #[test]
    fn component_requires_a_recipe_for_every_compat_line() {
        let dir = temp_package(
            "per-line-missing",
            r#"
schema = 1
kind = "component"
name = "demo"
product = "php"

[compat."1.0"]
recipe = "demo-1.0.star"
series = ["8.0"]

[compat."2.0"]
series = ["8.5"]
"#,
        );
        fs::write(dir.join("demo-1.0.star"), "TARGET = {}\n").unwrap();
        let err = parse_package(&dir.join("package.toml"))
            .unwrap_err()
            .to_string();
        assert!(
            err.contains("compat.2.0") && err.contains("recipe"),
            "{err}"
        );
        let _ = fs::remove_dir_all(dir);
    }

    #[test]
    fn non_component_package_still_requires_top_level_recipe() {
        let dir = temp_package(
            "no-recipe",
            r#"
schema = 1
kind = "dep"
name = "demo"
"#,
        );
        let err = parse_package(&dir.join("package.toml"))
            .unwrap_err()
            .to_string();
        assert!(err.contains("缺少必填字段 recipe"), "{err}");
        let _ = fs::remove_dir_all(dir);
    }

    #[test]
    fn compat_recipe_must_stay_inside_package() {
        let dir = temp_package(
            "compat-escape",
            r#"
schema = 1
kind = "component"
name = "demo"
product = "php"

[compat."1.0"]
recipe = "../outside.star"
series = ["8.0"]
"#,
        );
        let err = parse_package(&dir.join("package.toml"))
            .unwrap_err()
            .to_string();
        assert!(
            err.contains("compat.1.0.recipe") && err.contains("相对路径"),
            "{err}"
        );
        let _ = fs::remove_dir_all(dir);
    }

    #[test]
    fn package_schema_rejects_unknown_fields() {
        let dir = temp_package(
            "unknown",
            r#"
schema = 1
kind = "tool"
name = "demo"
recipe = "recipe.star"
source = "source.toml"
"#,
        );
        let err = parse_package(&dir.join("package.toml"))
            .unwrap_err()
            .to_string();
        assert!(err.contains("source") && err.contains("不允许"), "{err}");
        let _ = fs::remove_dir_all(dir);
    }

    #[test]
    fn package_recipe_must_stay_inside_package() {
        let dir = temp_package(
            "escape",
            r#"
schema = 1
kind = "tool"
name = "demo"
recipe = "../outside.star"
"#,
        );
        let err = parse_package(&dir.join("package.toml"))
            .unwrap_err()
            .to_string();
        assert!(err.contains("相对路径"), "{err}");
        let _ = fs::remove_dir_all(dir);
    }

    #[test]
    fn external_component_requires_compat() {
        let dir = temp_package(
            "compat",
            r#"
schema = 1
kind = "component"
name = "demo"
product = "nginx"
recipe = "recipe.star"
"#,
        );
        let err = parse_package(&dir.join("package.toml"))
            .unwrap_err()
            .to_string();
        assert!(err.contains("compat"), "{err}");
        let _ = fs::remove_dir_all(dir);
    }

    #[test]
    fn multiple_product_packages_merge_source_lines_and_reject_duplicates() {
        let root =
            std::env::temp_dir().join(format!("phprt-package-multi-source-{}", std::process::id()));
        let _ = fs::remove_dir_all(&root);
        for (dir, id, line, version) in [
            ("php85", "php-8.5", "8.5", "8.5.13"),
            ("php86", "php-8.6", "8.6", "8.6.0"),
        ] {
            let package = root.join("packages").join(dir);
            fs::create_dir_all(&package).unwrap();
            fs::write(package.join("recipe.star"), "TARGET = {}\n").unwrap();
            fs::write(
                package.join("package.toml"),
                format!(
                    "schema = 1\nkind = \"product\"\nname = \"php\"\nseries = \"{line}\"\nrecipe = \"recipe.star\"\n"
                ),
            )
            .unwrap();
            fs::write(
                package.join("source.toml"),
                format!(
                    "[versions.\"{line}\"]\nartifacts = [{{ version = \"{version}\", url = \"https://example.invalid/php-{version}.tar.gz\", sha256 = \"{id}\" }}]\n"
                ),
            )
            .unwrap();
        }
        let resources = Resources {
            root: root.clone(),
            packages_root: root.join("packages"),
        };
        let (packages, sources) = resources.load().unwrap();
        assert_eq!(packages.product_series("php").unwrap(), ["8.5", "8.6"]);
        let catalog = sources.to_catalog();
        assert_eq!(catalog.get("php", "8.5").unwrap().version, "8.5.13");
        assert_eq!(catalog.get("php", "8.6").unwrap().version, "8.6.0");

        // 同一逻辑名重复声明同一条版本线必须报错，不能静默覆盖。
        let dup = root.join("packages/php85-dup");
        fs::create_dir_all(&dup).unwrap();
        fs::write(dup.join("recipe.star"), "TARGET = {}\n").unwrap();
        fs::write(
            dup.join("package.toml"),
            "schema = 1\nkind = \"product\"\nname = \"php\"\nseries = \"8.5\"\nrecipe = \"recipe.star\"\n",
        )
        .unwrap();
        fs::write(
            dup.join("source.toml"),
            "[versions.\"8.5\"]\nartifacts = [{ version = \"8.5.13\", url = \"https://example.invalid/php-8.5.13.tar.gz\", sha256 = \"dup\" }]\n",
        )
        .unwrap();
        let err = resources.load().unwrap_err().to_string();
        assert!(err.contains("8.5") && err.contains("重复"), "{err}");
        let _ = fs::remove_dir_all(root);
    }

    #[test]
    fn php_86_product_and_ssh2_packages_match_index_contract() {
        let resources = Resources::discover(&repo_root()).unwrap();
        let (index, sources) = resources.load().unwrap();
        let php = index.product_named_series("php", "8.6").unwrap();
        assert_eq!(php.name, "php");
        assert_eq!(php.series, ["8.6"]);
        assert_eq!(php.components.len(), 64);
        assert_eq!(
            php.components
                .values()
                .filter(|entry| entry.recipe.is_some())
                .count(),
            53
        );
        assert!(php.components["openssl"].recipe.is_some());
        assert!(php.components["bcmath"].recipe.is_some());
        assert!(php.components["date"].recipe.is_none());
        assert!(php.components["odbc"].recipe.is_some());
        assert!(php.components["pdo_odbc"].recipe.is_some());
        assert!(php.components["enchant"].recipe.is_some());
        assert_eq!(php.components["odbc"].deps["8.6"]["unixodbc"], ["2.3"]);
        assert_eq!(php.components["pdo_odbc"].deps["8.6"]["unixodbc"], ["2.3"]);
        assert_eq!(
            php.components["openssl"].deps["8.6"]["openssl"],
            ["1.1.1", "3.0", "3.5", "4.0"]
        );
        assert_eq!(php.components["gd"].deps["8.6"]["libtiff"], ["4.7"]);
        assert_eq!(php.components["intl"].deps["8.6"]["icu"], ["78.3", "79.1"]);
        for name in [
            "gmp",
            "tidy",
            "pgsql",
            "pdo_pgsql",
            "readline",
            "bz2",
            "ldap",
            "ftp",
            "soap",
            "snmp",
            "xsl",
            "dom",
            "simplexml",
            "xml",
            "xmlreader",
            "xmlwriter",
        ] {
            assert!(php.components[name].recipe.is_some(), "{name}");
        }
        assert_eq!(php.components["simplexml"].deps["8.6"]["libxml2"], ["2.15"]);
        assert_eq!(php.components["xml"].deps["8.6"]["libxml2"], ["2.15"]);
        assert_eq!(php.components["xmlreader"].deps["8.6"]["libxml2"], ["2.15"]);
        assert_eq!(php.components["xmlwriter"].deps["8.6"]["libxml2"], ["2.15"]);
        assert_eq!(php.components["gmp"].deps["8.6"]["gmp"], ["6.3"]);
        assert_eq!(php.components["tidy"].deps["8.6"]["tidy"], ["5.8"]);
        assert_eq!(php.components["pgsql"].deps["8.6"]["libpq"], ["18", "19"]);
        assert_eq!(
            php.components["pdo_pgsql"].deps["8.6"]["libpq"],
            ["18", "19"]
        );
        assert_eq!(php.components["readline"].deps["8.6"]["editline"], ["3.1"]);
        assert_eq!(php.components["bz2"].deps["8.6"]["bzip2"], ["1.0"]);
        assert_eq!(php.components["ldap"].deps["8.6"]["openldap"], ["2.6"]);
        assert_eq!(php.components["snmp"].deps["8.6"]["net-snmp"], ["5.9"]);
        assert_eq!(php.components["soap"].deps["8.6"]["libxml2"], ["2.15"]);
        assert_eq!(php.components["xsl"].deps["8.6"]["libxslt"], ["1.1"]);
        assert_eq!(php.components["dom"].deps["8.6"]["libxml2"], ["2.15"]);

        let ssh2 = index
            .packages
            .iter()
            .find(|package| package.kind == Kind::Component && package.name == "ssh2")
            .unwrap();
        assert_eq!(ssh2.product.as_deref(), Some("php"));
        assert_eq!(ssh2.compat["1.6"].series, ["8.6"]);
        assert_eq!(ssh2.compat["1.6"].deps["libssh2"], ["1.11"]);
        let catalog = sources.to_catalog();
        assert_eq!(catalog.get("php", "8.6").unwrap().version, "8.6.1");
        assert_eq!(catalog.get("php-ssh2", "1.6").unwrap().version, "1.6.1");
        let php_source = &sources.sources["php"];
        assert_eq!(php_source.versions.len(), 8);
        assert!(php_source.upstream.is_some());
    }

    #[test]
    fn php_85_external_components_and_deps_match_index_contract() {
        let resources = Resources::discover(&repo_root()).unwrap();
        let (index, sources) = resources.load().unwrap();
        let catalog = sources.to_catalog();

        for name in [
            "libyaml",
            "libmemcached",
            "imagemagick",
            "rabbitmq-c",
            "librdkafka",
        ] {
            let package = index
                .packages
                .iter()
                .find(|package| package.kind == Kind::Dep && package.name == name)
                .unwrap_or_else(|| panic!("缺少 dep package {name}"));
            assert!(package.source_file.is_some(), "{name} 缺少 source.toml");
            assert!(catalog.lines(name).is_some(), "{name} 缺少 catalog 版本线");
            assert!(
                sources.sources[name].upstream.is_some(),
                "{name} 缺少 upstream"
            );
        }
        assert_eq!(catalog.get("libyaml", "0.2").unwrap().version, "0.2.5");
        assert_eq!(
            catalog.get("imagemagick", "7.1").unwrap().version,
            "7.1.2-39"
        );
        assert_eq!(catalog.get("rabbitmq-c", "0.18").unwrap().version, "0.18.2");
        assert_eq!(catalog.get("librdkafka", "2.16").unwrap().version, "2.16.0");

        for name in [
            "igbinary",
            "imagick",
            "memcached",
            "msgpack",
            "protobuf",
            "rdkafka",
            "swoole",
            "xdebug",
            "yaml",
        ] {
            let package = index
                .packages
                .iter()
                .find(|package| package.kind == Kind::Component && package.name == name)
                .unwrap_or_else(|| panic!("缺少 component package {name}"));
            assert_eq!(package.product.as_deref(), Some("php"), "{name}");
            assert!(package.source_file.is_some(), "{name} 缺少 source.toml");
            assert!(
                package
                    .compat
                    .values()
                    .all(|compat| !compat.series.iter().any(|series| series == "8.6")),
                "{name} 不应兼容 8.6"
            );
        }
        for (name, old_line, new_line) in [("apcu", "5.1", "5.2"), ("redis", "6.3", "6.4")] {
            let package = index
                .packages
                .iter()
                .find(|package| package.kind == Kind::Component && package.name == name)
                .unwrap_or_else(|| panic!("缺少 component package {name}"));
            assert_eq!(package.product.as_deref(), Some("php"), "{name}");
            assert!(package.source_file.is_some(), "{name} 缺少 source.toml");
            assert!(
                !package.compat[old_line]
                    .series
                    .iter()
                    .any(|series| series == "8.6"),
                "{name} 旧线 {old_line} 不应兼容 8.6"
            );
            assert!(
                package.compat[new_line]
                    .series
                    .iter()
                    .any(|series| series == "8.6"),
                "{name} 新线 {new_line} 应兼容 8.6"
            );
        }

        let amqp = index
            .packages
            .iter()
            .find(|package| package.kind == Kind::Component && package.name == "amqp")
            .unwrap();
        assert_eq!(
            amqp.compat["2.2"].series,
            ["7.4", "8.0", "8.1", "8.2", "8.3", "8.4", "8.5"]
        );
        assert_eq!(
            amqp.compat["2.3"].series,
            ["7.4", "8.0", "8.1", "8.2", "8.3", "8.4", "8.5", "8.6"]
        );

        let swoole = index
            .packages
            .iter()
            .find(|package| package.kind == Kind::Component && package.name == "swoole")
            .unwrap();
        assert_eq!(swoole.compat["6.2"].series, ["8.4", "8.5"]);
        assert_eq!(
            swoole.compat["6.2"].platform.as_deref(),
            Some("cfg(not(windows))")
        );
        assert_eq!(
            swoole.compat["6.2"].deps["openssl"],
            ["1.1.1", "3.0", "3.5", "4.0"]
        );
        assert_eq!(swoole.compat["6.3"].series, ["8.2", "8.3", "8.4", "8.5"]);
        assert_eq!(swoole.compat["6.3"].platform, None);
        assert!(swoole.recipe.is_none());
        for line in ["4.8", "5.1", "6.0", "6.2", "6.3"] {
            assert_eq!(
                swoole.recipe_for_line(line).unwrap(),
                swoole
                    .manifest
                    .parent()
                    .unwrap()
                    .join(format!("swoole-{line}.star"))
            );
        }

        let protobuf = index
            .packages
            .iter()
            .find(|package| package.kind == Kind::Component && package.name == "protobuf")
            .unwrap();
        assert_eq!(protobuf.compat["5.36"].series, ["8.2", "8.3", "8.4", "8.5"]);

        let xdebug = index
            .packages
            .iter()
            .find(|package| package.kind == Kind::Component && package.name == "xdebug")
            .unwrap();
        assert_eq!(xdebug.compat["3.1"].series, ["7.4", "8.0", "8.1"]);
        assert_eq!(
            xdebug.compat["3.5"].series,
            ["8.0", "8.1", "8.2", "8.3", "8.4", "8.5"]
        );
    }

    #[test]
    fn php_85_product_package_matches_index_contract() {
        let resources = Resources::discover(&repo_root()).unwrap();
        let (index, sources) = resources.load().unwrap();
        let php = index.product_named_series("php", "8.5").unwrap();
        assert_eq!(php.name, "php");
        assert_eq!(php.series, ["8.5"]);
        assert_eq!(php.components.len(), 64);
        assert_eq!(
            php.components
                .values()
                .filter(|entry| entry.recipe.is_some())
                .count(),
            53
        );
        assert!(php.components["openssl"].recipe.is_some());
        assert!(php.components["bcmath"].recipe.is_some());
        assert!(php.components["date"].recipe.is_none());
        assert!(php.components["odbc"].recipe.is_some());
        assert!(php.components["pdo_odbc"].recipe.is_some());
        assert!(php.components["enchant"].recipe.is_some());
        assert_eq!(php.components["odbc"].deps["8.5"]["unixodbc"], ["2.3"]);
        assert_eq!(php.components["pdo_odbc"].deps["8.5"]["unixodbc"], ["2.3"]);
        assert_eq!(
            php.components["openssl"].deps["8.5"]["openssl"],
            ["1.1.1", "3.0", "3.5", "4.0"]
        );
        assert_eq!(php.components["intl"].deps["8.5"]["icu"], ["77.1"]);
        assert_eq!(php.components["gd"].deps["8.5"]["libtiff"], ["4.7"]);

        let catalog = sources.to_catalog();
        assert_eq!(catalog.get("php", "8.5").unwrap().version, "8.5.14");
        assert_eq!(sources.sources["php"].versions["8.5"].len(), 4);
        assert_eq!(sources.sources["php"].versions["8.6"].len(), 2);
    }

    #[test]
    fn php_84_83_82_product_packages_match_index_contract() {
        let resources = Resources::discover(&repo_root()).unwrap();
        let (index, sources) = resources.load().unwrap();
        let catalog = sources.to_catalog();
        for (series, components, version, patches, openssl) in [
            (
                "8.4",
                62usize,
                "8.4.29",
                6usize,
                vec!["1.1.1", "3.0", "3.5"],
            ),
            ("8.3", 62, "8.3.38", 3, vec!["1.1.1", "3.0", "3.5"]),
            ("8.2", 62, "8.2.37", 3, vec!["1.1.1", "3.0", "3.5"]),
        ] {
            let php = index.product_named_series("php", series).unwrap();
            assert_eq!(php.name, "php", "{series}");
            assert_eq!(php.series, [series], "{series}");
            assert_eq!(php.components.len(), components, "{series}");
            assert_eq!(
                php.components
                    .values()
                    .filter(|entry| entry.recipe.is_some())
                    .count(),
                53,
                "{series}"
            );
            assert!(php.components["openssl"].recipe.is_some(), "{series}");
            assert!(php.components["bcmath"].recipe.is_some(), "{series}");
            assert!(php.components["opcache"].recipe.is_some(), "{series}");
            assert!(php.components["date"].recipe.is_none(), "{series}");
            let openssl_key = format!("openssl.deps.{series}");
            let openssl_entry = php.components["openssl"].deps[series].clone();
            assert_eq!(openssl_entry["openssl"], openssl, "{series}");
            let _ = openssl_key;
            assert_eq!(
                php.components["intl"].deps[series]["icu"],
                ["77.1"],
                "{series}"
            );
            assert_eq!(
                php.components["gd"].deps[series]["libtiff"],
                ["4.7"],
                "{series}"
            );
            assert_eq!(
                catalog.get("php", series).unwrap().version,
                version,
                "{series}"
            );
            assert_eq!(
                sources.sources["php"].versions[series].len(),
                patches,
                "{series}"
            );
            assert!(!php.components.contains_key("imap"), "{series}");
            assert!(php.components["dba"].recipe.is_some(), "{series}");
            assert_eq!(
                php.components["odbc"].deps[series]["unixodbc"],
                ["2.3"],
                "{series}"
            );
            assert_eq!(
                php.components["pdo_odbc"].deps[series]["unixodbc"],
                ["2.3"],
                "{series}"
            );
            assert!(php.components["odbc"].recipe.is_some(), "{series}");
            assert!(php.components["pdo_odbc"].recipe.is_some(), "{series}");
            assert!(php.components.contains_key("date"), "{series}");
            if series == "8.2" {
                assert!(php.components.contains_key("random"), "{series}");
            }
        }
        assert!(sources.sources["php"].upstream.is_some());
    }

    #[test]
    fn php_81_80_product_packages_match_index_contract() {
        let resources = Resources::discover(&repo_root()).unwrap();
        let (index, sources) = resources.load().unwrap();
        let catalog = sources.to_catalog();
        for (series, components, version, openssl, libcurl, libxml2, icu, random) in [
            (
                "8.1",
                61usize,
                "8.1.34",
                vec!["1.1.1", "3.0", "3.5"],
                vec!["8.23", "8.24"],
                vec!["2.15"],
                vec!["77.1"],
                false,
            ),
            (
                "8.0",
                61usize,
                "8.0.30",
                vec!["1.1.1"],
                vec!["7.88"],
                vec!["2.11"],
                vec!["73.2"],
                false,
            ),
        ] {
            let php = index.product_named_series("php", series).unwrap();
            assert_eq!(php.name, "php", "{series}");
            assert_eq!(php.series, [series], "{series}");
            assert_eq!(php.components.len(), components, "{series}");
            assert_eq!(
                php.components
                    .values()
                    .filter(|entry| entry.recipe.is_some())
                    .count(),
                53,
                "{series}"
            );
            assert!(php.components["openssl"].recipe.is_some(), "{series}");
            assert!(php.components["bcmath"].recipe.is_some(), "{series}");
            assert!(php.components["date"].recipe.is_none(), "{series}");
            assert_eq!(
                php.components["openssl"].deps[series]["openssl"], openssl,
                "{series}"
            );
            assert_eq!(
                php.components["curl"].deps[series]["libcurl"], libcurl,
                "{series}"
            );
            assert_eq!(
                php.components["libxml"].deps[series]["libxml2"], libxml2,
                "{series}"
            );
            assert_eq!(php.components["intl"].deps[series]["icu"], icu, "{series}");
            assert_eq!(
                php.components["odbc"].deps[series]["unixodbc"],
                ["2.3"],
                "{series}"
            );
            assert_eq!(
                php.components["pdo_odbc"].deps[series]["unixodbc"],
                ["2.3"],
                "{series}"
            );
            assert!(php.components["odbc"].recipe.is_some(), "{series}");
            assert!(php.components["pdo_odbc"].recipe.is_some(), "{series}");
            assert_eq!(php.deps[series]["libxcrypt"], ["4.5"], "{series}");
            assert!(!php.components.contains_key("dl_test"), "{series}");
            assert!(!php.components.contains_key("imap"), "{series}");
            assert_eq!(php.components.contains_key("random"), random, "{series}");
            assert_eq!(
                catalog.get("php", series).unwrap().version,
                version,
                "{series}"
            );
            assert_eq!(sources.sources["php"].versions[series].len(), 1, "{series}");
        }
        assert!(sources.sources["php"].upstream.is_some());
    }

    #[test]
    fn php_74_product_package_matches_index_contract() {
        let resources = Resources::discover(&repo_root()).unwrap();
        let (index, sources) = resources.load().unwrap();
        let php = index.product_named_series("php", "7.4").unwrap();
        assert_eq!(php.name, "php");
        assert_eq!(php.series, ["7.4"]);
        assert_eq!(php.components.len(), 61);
        assert_eq!(
            php.components
                .values()
                .filter(|entry| entry.recipe.is_some())
                .count(),
            53
        );
        assert!(php.components["openssl"].recipe.is_some());
        assert!(php.components["bcmath"].recipe.is_some());
        assert!(php.components["date"].recipe.is_none());
        assert!(php.components["odbc"].recipe.is_some());
        assert!(php.components["pdo_odbc"].recipe.is_some());
        assert!(php.components["enchant"].recipe.is_some());
        assert_eq!(php.components["odbc"].deps["7.4"]["unixodbc"], ["2.3"]);
        assert_eq!(php.components["pdo_odbc"].deps["7.4"]["unixodbc"], ["2.3"]);
        assert!(!php.components.contains_key("xmlrpc"));
        assert!(!php.components.contains_key("dl_test"));
        assert!(!php.components.contains_key("random"));
        assert_eq!(php.deps["7.4"]["libxcrypt"], ["4.5"]);
        assert_eq!(php.components["openssl"].deps["7.4"]["openssl"], ["1.1.1"]);
        assert_eq!(php.components["curl"].deps["7.4"]["libcurl"], ["7.88"]);
        assert_eq!(php.components["libxml"].deps["7.4"]["libxml2"], ["2.11"]);
        assert_eq!(php.components["intl"].deps["7.4"]["icu"], ["73.2"]);
        let catalog = sources.to_catalog();
        assert_eq!(catalog.get("php", "7.4").unwrap().version, "7.4.33");
        assert_eq!(sources.sources["php"].versions["7.4"].len(), 1);
        assert!(sources.sources["php"].upstream.is_some());
    }

    #[test]
    fn frankenphp_closure_matches_package_index_contract() {
        let resources = Resources::discover(&repo_root()).unwrap();
        let (index, sources) = resources.load().unwrap();
        let catalog = sources.to_catalog();

        let product = index.product_named_series("frankenphp", "1.14").unwrap();
        assert_eq!(product.name, "frankenphp");
        assert_eq!(product.series, ["1.14"]);
        assert_eq!(product.version.as_deref(), Some("1.14.0"));
        assert!(product.source_file.is_none());
        assert!(product.components.is_empty());
        assert!(catalog.get("frankenphp", "1.14").is_none());

        let watcher = index
            .packages
            .iter()
            .find(|package| package.kind == Kind::Dep && package.name == "watcher")
            .unwrap();
        assert!(watcher.source_file.is_some());
        assert_eq!(watcher.version, None);
        assert_eq!(catalog.get("watcher", "0.14").unwrap().version, "0.14.5");
        assert!(sources.sources["watcher"].upstream.is_some());

        let go = index
            .packages
            .iter()
            .find(|package| package.kind == Kind::Tool && package.name == "go")
            .unwrap();
        assert!(go.source_file.is_some());
        assert_eq!(go.version, None);
        assert_eq!(catalog.get("go", "1.27").unwrap().version, "1.27.5");

        let xcaddy = index
            .packages
            .iter()
            .find(|package| package.kind == Kind::Tool && package.name == "xcaddy")
            .unwrap();
        assert!(xcaddy.source_file.is_none());
        assert_eq!(xcaddy.version.as_deref(), Some("0.4.7"));
        assert!(catalog.lines("xcaddy").is_none());
    }

    #[test]
    fn version_field_is_only_for_source_less_product_or_tool() {
        let dir = temp_package(
            "product-no-version",
            r#"
schema = 1
kind = "product"
name = "demo"
series = "1.0"
recipe = "recipe.star"
"#,
        );
        let root = dir.join("root");
        fs::create_dir_all(root.join("packages/product")).unwrap();
        let pkg = root.join("packages/product/demo");
        fs::create_dir_all(&pkg).unwrap();
        fs::write(pkg.join("recipe.star"), "TARGET = {}\n").unwrap();
        fs::copy(dir.join("package.toml"), pkg.join("package.toml")).unwrap();
        let resources = Resources {
            root: root.clone(),
            packages_root: root.join("packages"),
        };
        let err = resources.load().unwrap_err().to_string();
        assert!(err.contains("必须声明 version"), "{err}");
        let _ = fs::remove_dir_all(&dir);

        let dir = temp_package(
            "version-with-source",
            r#"
schema = 1
kind = "tool"
name = "demo"
version = "1.0.0"
recipe = "recipe.star"
"#,
        );
        fs::write(
            dir.join("source.toml"),
            r#"[versions."1.0"]
artifacts = [
  { version = "1.0.0", url = "https://example.invalid/demo-1.0.0.tar.gz", sha256 = "aaaa" },
]
"#,
        )
        .unwrap();
        let resources = Resources {
            root: dir.clone(),
            packages_root: dir.clone(),
        };
        let err = resources.load().unwrap_err().to_string();
        assert!(err.contains("同时声明了 version 和 source.toml"), "{err}");
        let _ = fs::remove_dir_all(&dir);
    }

    #[test]
    fn product_declaration_parses_series_and_component_zones() {
        let dir = temp_package(
            "product-zones",
            r#"
schema = 1
kind = "product"
name = "demo"
series = "1.0"
recipe = "recipe.star"

core_components = ["core_only"]

[component_recipes]
x = "xxx.star"

[components.x.deps]
libfoo = ["1.0"]

[deps]
libbar = ["2.0"]
"#,
        );
        fs::write(dir.join("xxx.star"), "TARGET = {}\n").unwrap();
        let package = parse_package(&dir.join("package.toml")).unwrap();
        assert_eq!(package.series, ["1.0"]);
        assert_eq!(package.components.len(), 2);
        assert_eq!(
            package.components["x"].recipe.as_deref(),
            Some(dir.join("xxx.star").as_path())
        );
        assert_eq!(package.components["x"].deps["1.0"]["libfoo"], ["1.0"]);
        assert!(package.components["core_only"].recipe.is_none());
        assert!(package.components["core_only"].deps.is_empty());
        assert_eq!(package.deps["1.0"]["libbar"], ["2.0"]);
        let _ = fs::remove_dir_all(dir);
    }

    #[test]
    fn product_series_rejects_invalid_shapes() {
        for (name, series, needle) in [
            ("single-array", r#"["1.0"]"#, "至少需要两个元素"),
            ("empty-array", "[]", "不能为空"),
            ("dup-array", r#"["1.0", "1.0"]"#, "重复"),
            ("empty-string", r#""""#, "不能为空"),
            ("number", "1.0", "字符串或字符串数组"),
        ] {
            let dir = temp_package(
                name,
                &format!(
                    "schema = 1\nkind = \"product\"\nname = \"demo\"\nseries = {series}\nrecipe = \"recipe.star\"\n"
                ),
            );
            let err = parse_package(&dir.join("package.toml"))
                .unwrap_err()
                .to_string();
            assert!(err.contains(needle), "{name}: {err}");
            let _ = fs::remove_dir_all(dir);
        }
    }

    #[test]
    fn product_deps_shape_requires_declared_series() {
        let dir = temp_package(
            "single-series-old-deps",
            r#"
schema = 1
kind = "product"
name = "demo"
series = "1.0"
recipe = "recipe.star"

[deps."1.0"]
libbar = ["1.0"]
"#,
        );
        let err = parse_package(&dir.join("package.toml"))
            .unwrap_err()
            .to_string();
        assert!(
            err.contains("单系列") && err.contains("不写系列层"),
            "{err}"
        );
        let _ = fs::remove_dir_all(dir);

        let dir = temp_package(
            "multi-series-flat-deps",
            r#"
schema = 1
kind = "product"
name = "demo"
series = ["1.0", "2.0"]
recipe = "recipe.star"

[deps]
libbar = ["1.0"]
"#,
        );
        let err = parse_package(&dir.join("package.toml"))
            .unwrap_err()
            .to_string();
        assert!(err.contains("不在") && err.contains("series"), "{err}");
        let _ = fs::remove_dir_all(dir);

        let dir = temp_package(
            "multi-series-deps",
            r#"
schema = 1
kind = "product"
name = "demo"
series = ["1.0", "2.0"]
recipe = "recipe.star"

[deps."1.0"]
libbar = ["1.0"]

[deps."2.0"]
libbar = ["2.0"]
"#,
        );
        let package = parse_package(&dir.join("package.toml")).unwrap();
        assert_eq!(package.series, ["1.0", "2.0"]);
        assert_eq!(package.deps["1.0"]["libbar"], ["1.0"]);
        assert_eq!(package.deps["2.0"]["libbar"], ["2.0"]);
        let _ = fs::remove_dir_all(dir);
    }

    #[test]
    fn component_recipe_paths_must_stay_inside_package_and_be_unique() {
        for (name, body, needle) in [
            (
                "recipe-escape",
                "[component_recipes]\nx = \"../outside.star\"\n",
                "相对路径",
            ),
            (
                "recipe-absolute",
                "[component_recipes]\nx = \"/tmp/outside.star\"\n",
                "相对路径",
            ),
            (
                "recipe-missing",
                "[component_recipes]\nx = \"missing.star\"\n",
                "不存在",
            ),
            (
                "recipe-ext",
                "[component_recipes]\nx = \"recipe.txt\"\n",
                ".star",
            ),
        ] {
            let dir = temp_package(
                name,
                &format!(
                    "schema = 1\nkind = \"product\"\nname = \"demo\"\nseries = \"1.0\"\nrecipe = \"recipe.star\"\n\n{body}"
                ),
            );
            let err = parse_package(&dir.join("package.toml"))
                .unwrap_err()
                .to_string();
            assert!(err.contains(needle), "{name}: {err}");
            let _ = fs::remove_dir_all(dir);
        }

        let dir = temp_package(
            "recipe-duplicate",
            r#"
schema = 1
kind = "product"
name = "demo"
series = "1.0"
recipe = "recipe.star"

[component_recipes]
a = "a.star"
b = "b.star"
"#,
        );
        fs::write(dir.join("a.star"), "TARGET = {}\n").unwrap();
        std::os::unix::fs::symlink("a.star", dir.join("b.star")).unwrap();
        let err = parse_package(&dir.join("package.toml"))
            .unwrap_err()
            .to_string();
        assert!(err.contains("同一个 Recipe 文件"), "{err}");
        let _ = fs::remove_dir_all(dir);
    }

    #[test]
    fn component_declarations_reject_old_syntax_and_unregistered_names() {
        for (name, body, needle) in [
            (
                "old-recipe",
                "[components.x]\nrecipe = \"recipe.star\"\n",
                "已移除",
            ),
            (
                "old-core",
                "[components.core_only]\n",
                "未在 [component_recipes] 登记",
            ),
            (
                "unknown-deps",
                "[components.missing.deps]\nlibfoo = [\"1.0\"]\n",
                "未在 [component_recipes] 登记",
            ),
            (
                "core-deps",
                "core_components = [\"core_only\"]\n\n[components.core_only.deps]\nlibfoo = [\"1.0\"]\n",
                "核心组件",
            ),
            (
                "overlap",
                "core_components = [\"x\"]\n\n[component_recipes]\nx = \"recipe.star\"\n",
                "同时出现",
            ),
            ("core-dup", "core_components = [\"a\", \"a\"]\n", "重复"),
            ("core-empty", "core_components = []\n", "不能为空"),
        ] {
            let dir = temp_package(
                name,
                &format!(
                    "schema = 1\nkind = \"product\"\nname = \"demo\"\nseries = \"1.0\"\nrecipe = \"recipe.star\"\n\n{body}"
                ),
            );
            let err = parse_package(&dir.join("package.toml"))
                .unwrap_err()
                .to_string();
            assert!(err.contains(needle), "{name}: {err}");
            let _ = fs::remove_dir_all(dir);
        }
    }

    #[test]
    fn greatsql_closure_matches_package_index_contract() {
        let resources = Resources::discover(&repo_root()).unwrap();
        let (index, sources) = resources.load().unwrap();
        let catalog = sources.to_catalog();

        let product = index.product("greatsql").unwrap();
        assert_eq!(product.id, "product:greatsql:8.4");
        assert_eq!(product.series, ["8.4"]);
        assert_eq!(product.deps["8.4"]["openssl"], ["3.5"]);
        assert_eq!(product.deps["8.4"]["libaio"], ["0.3"]);
        assert_eq!(product.deps["8.4"]["ncurses"], ["6.5"]);
        assert_eq!(product.deps["8.4"]["icu"], ["73.2"]);
        assert_eq!(product.deps["8.4"]["lz4"], ["1.10"]);
        assert_eq!(product.deps["8.4"]["rapidjson"], ["1.1"]);
        assert_eq!(product.deps["8.4"]["editline"], ["3.1"]);
        assert_eq!(product.deps["8.4"]["tirpc"], ["1.3"]);
        assert_eq!(product.deps["8.4"]["protobuf"], ["24"]);
        assert_eq!(catalog.get("greatsql", "8.4").unwrap().version, "8.4.4-5");
        assert_eq!(sources.sources["greatsql"].versions["8.4"].len(), 1);
        assert!(sources.sources["greatsql"].upstream.is_some());

        for (name, line, version) in [
            ("abseil", "20230802", "20230802.3"),
            ("libaio", "0.3", "0.3.113"),
            ("libedit", "3.1", "3.1-20240808"),
            ("protobuf", "24", "24.4"),
            ("libtirpc", "1.3", "1.3.8"),
            ("lz4", "1.10", "1.10.0"),
            ("ncurses", "6.5", "6.5"),
            ("rapidjson", "1.1", "1.1.0-06d58b9e"),
        ] {
            let package = index
                .packages
                .iter()
                .find(|package| package.kind == Kind::Dep && package.name == name)
                .unwrap_or_else(|| panic!("缺少 dep package {name}"));
            assert!(package.source_file.is_some(), "{name}");
            assert_eq!(catalog.get(name, line).unwrap().version, version, "{name}");
            assert!(sources.sources[name].upstream.is_some(), "{name}");
        }
        let libedit = index
            .packages
            .iter()
            .find(|package| package.kind == Kind::Dep && package.name == "libedit")
            .unwrap();
        assert_eq!(libedit.provides["3.1"]["editline"], ["3.1"]);
        let libtirpc = index
            .packages
            .iter()
            .find(|package| package.kind == Kind::Dep && package.name == "libtirpc")
            .unwrap();
        assert_eq!(libtirpc.provides["1.3"]["tirpc"], ["1.3"]);

        let rpcgen = index
            .packages
            .iter()
            .find(|package| package.kind == Kind::Tool && package.name == "rpcgen")
            .unwrap();
        assert!(rpcgen.source_file.is_some());
        assert_eq!(catalog.get("rpcgen", "1.4").unwrap().version, "1.4.4");
        assert!(sources.sources["rpcgen"].upstream.is_some());
    }
}
