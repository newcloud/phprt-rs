//! 安装完成标记 `.phprt/<产品>-<版本>/.phprt-installed`。
//!
//! 安装树目录存在只说明“试过”，标记存在才说明“装完”。标记在整条流水线
//! （下载、编译、收库、ini、产品校验、写入口）成功后最后一步原子写入，
//! 内容是补丁号和写标记时的方案指纹。

use std::collections::{BTreeMap, BTreeSet};
use std::fs;
use std::path::{Path, PathBuf};
use std::process::Command;

use anyhow::{Context, Result, bail};

use crate::recipe::{ComponentSpec, Kind, Selection, Target, TargetSelection};
use crate::spec::{Spec, SpecAttribute, SpecValue};

pub const FILE_NAME: &str = ".phprt-installed";

/// 安装树在磁盘上的样子。
#[allow(clippy::large_enum_variant)]
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum Site {
    /// 目录和标记都没有。
    Absent,
    /// 目录在、标记不在：上次失败或中断，可以继续。
    Interrupted,
    /// 标记在，内容就是这棵树装的到底是什么。
    Complete(InstalledTree),
}

/// 一棵安装树里某个组件留下的东西：删组件时按它删文件、核对 ini 有没有被改。
#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub struct ComponentFacts {
    pub name: String,
    pub mode: String,
    /// ini 相对安装树；空表示这棵树里没有它的登记文件（如 fold 组件）。
    pub ini: String,
    /// ini 内容指纹；ini 为空时为空。
    pub ini_hash: String,
    /// 产物相对安装树。
    pub artifacts: Vec<String>,
}

/// 完成标记的内容：补丁号、方案指纹、每个组件的产物和 ini。
#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub struct InstalledTree {
    pub version: String,
    /// 用户安装目标（不带 `@series`），如 `php`、`php-zts-embed`。
    pub target: String,
    /// 逻辑 Product，如 `php`。
    pub product: String,
    pub series: String,
    pub tag: String,
    pub package_name: String,
    /// 方案指纹，用来快速判断“配置一致不一致”。
    pub scheme: String,
    /// 本次实际解析出的版本指纹；只用于比较，不参与解析。
    pub resolution: String,
    /// 构建参数指纹：recipe 的构建参数 + 选中项；版本没变时用它判断要不要增量重编。
    pub inputs: String,
    /// 当时那条可复制的 install 命令，用来给用户看差异。
    pub scheme_cmd: String,
    /// 实际编译器环境，如 `gcc 15.3.1 triple=x86_64-linux-gnu`；只用于展示。
    pub toolchain: String,
    pub components: Vec<ComponentFacts>,
}

impl InstalledTree {
    pub fn component(&self, name: &str) -> Option<&ComponentFacts> {
        self.components.iter().find(|item| item.name == name)
    }

    /// 标记里是否带 Bundle 身份；旧标记没有这些字段，按兼容处理。
    pub fn has_identity(&self) -> bool {
        !self.target.is_empty()
            || !self.product.is_empty()
            || !self.series.is_empty()
            || !self.tag.is_empty()
            || !self.package_name.is_empty()
    }

    /// 校验标记记录的 Bundle 身份与当前解析结果一致。
    pub fn check_identity(&self, identity: &crate::bundle::InstallTarget) -> Result<()> {
        if !self.has_identity() {
            return Ok(());
        }
        identity.validate()?;
        // 旧标记的 package_name 是 Product Package 内部 id（如 php-8.6）；现为自然名。
        let legacy_package_name = format!("{}-{}", identity.product, identity.series);
        let package_name_matches = self.package_name == identity.package_name
            || (identity.package_name == identity.product
                && self.package_name == legacy_package_name);
        if self.target != identity.target
            || self.product != identity.product
            || self.series != identity.series
            || self.tag != identity.tag
            || !package_name_matches
        {
            bail!(
                "安装标记的 Bundle 身份与当前目标不一致：标记是 {}（product={} tag={} package_name={}），当前是 {}（product={} tag={} package_name={}）",
                if self.series.is_empty() {
                    self.target.clone()
                } else {
                    format!("{}@{}", self.target, self.series)
                },
                self.product,
                self.tag,
                self.package_name,
                identity.label(),
                identity.product,
                identity.tag,
                identity.package_name
            );
        }
        Ok(())
    }
}

/// install 的判定结果：直接装、先备份旧树再装、接着装没装完的，或增量重编。
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Plan {
    Install,
    InstallAfterBackup,
    Continue,
    /// 版本和方案都没变，只是 recipe 的构建参数变了：保留安装树，按签名增量重编。
    Rebuild,
    /// 版本、方案、解析结果都没变：已经是目标状态，本次不需要做任何事。
    UpToDate,
}

/// `install` 之前看到的现场。全是判定需要的输入，不看磁盘状态以外的东西。
pub struct InstallFacts<'a> {
    pub product: &'a str,
    pub series: &'a str,
    /// 本次要装的补丁。
    pub target: &'a str,
    /// state 记录的已装补丁；空表示没写过状态。
    pub installed: &'a str,
    /// 用户写的是补丁号（`php@8.5.12`），不是系列（`php@8.5`）。
    pub explicit_patch: bool,
    /// 目标补丁的安装树。
    pub site: Site,
    /// 当前方案指纹。
    pub scheme: &'a str,
    /// 本次实际解析出的版本指纹。
    pub resolution: &'a str,
    /// 本次的构建参数指纹。
    pub inputs: &'a str,
    /// 本次方案的可执行命令，配置不一致时打给用户对比。
    pub requested_command: &'a str,
    /// 本次目标安装树的显示路径（全局模式是绝对路径）。
    pub tree: String,
    /// 已装版本安装树的显示路径。
    pub installed_tree: String,
    /// 建议命令的前缀，如 `phprt` 或 `phprt --global --prefix /usr/local/php`。
    pub command: &'a str,
    /// 本次的 `--targets '...'` 片段（含前导空格）；空表示产品没有 targets。
    pub sapi_args: &'a str,
}

pub fn tree_path(root: &Path, target: &str, version: &str) -> PathBuf {
    crate::layout::tree_path(root, target, version)
}

pub fn marker_path(root: &Path, target: &str, version: &str) -> PathBuf {
    tree_path(root, target, version).join(FILE_NAME)
}

/// 读安装树现状。标记内容读不懂时按“没有标记”处理：宁可多装一次，
/// 也不把半截的树当成装完。
pub fn site(root: &Path, target: &str, version: &str) -> Site {
    let tree = tree_path(root, target, version);
    if let Some(installed) = read_marker(&tree.join(FILE_NAME))
        && installed.version == version
    {
        return Site::Complete(installed);
    }
    // 标记里的补丁和期望补丁不一致（目录被改名、全局 prefix 换了补丁）
    // 按“没有标记”处理：宁可多装一次，也不把错的树当成装完。
    if tree.is_dir() {
        Site::Interrupted
    } else {
        Site::Absent
    }
}

fn read_marker(path: &Path) -> Option<InstalledTree> {
    let text = fs::read_to_string(path).ok()?;
    let mut tree = InstalledTree::default();
    for line in text.lines() {
        let line = line.trim();
        if let Some(value) = line.strip_prefix("version=") {
            tree.version = value.trim().to_owned();
        } else if let Some(value) = line.strip_prefix("target=") {
            tree.target = value.trim().to_owned();
        } else if let Some(value) = line.strip_prefix("product=") {
            tree.product = value.trim().to_owned();
        } else if let Some(value) = line.strip_prefix("series=") {
            tree.series = value.trim().to_owned();
        } else if let Some(value) = line.strip_prefix("tag=") {
            tree.tag = value.trim().to_owned();
        } else if let Some(value) = line.strip_prefix("package=") {
            tree.package_name = value.trim().to_owned();
        } else if let Some(value) = line.strip_prefix("scheme=") {
            tree.scheme = value.trim().to_owned();
        } else if let Some(value) = line.strip_prefix("resolution=") {
            tree.resolution = value.trim().to_owned();
        } else if let Some(value) = line.strip_prefix("inputs=") {
            tree.inputs = value.trim().to_owned();
        } else if let Some(value) = line.strip_prefix("scheme_cmd=") {
            tree.scheme_cmd = value.trim().to_owned();
        } else if let Some(value) = line.strip_prefix("toolchain=") {
            tree.toolchain = value.trim().to_owned();
        } else if let Some(value) = line.strip_prefix("component=") {
            let (name, mode) = value.split_once(" mode=").unwrap_or((value, ""));
            tree.components.push(ComponentFacts {
                name: name.trim().to_owned(),
                mode: mode.trim().to_owned(),
                ..ComponentFacts::default()
            });
        } else if let Some(value) = line.strip_prefix("ini=") {
            if let Some((name, path)) = value.split_once(' ')
                && let Some(item) = tree.components.iter_mut().find(|item| item.name == name)
            {
                item.ini = path.trim().to_owned();
            }
        } else if let Some(value) = line.strip_prefix("ini_hash=") {
            if let Some((name, hash)) = value.split_once(' ')
                && let Some(item) = tree.components.iter_mut().find(|item| item.name == name)
            {
                item.ini_hash = hash.trim().to_owned();
            }
        } else if let Some(value) = line.strip_prefix("artifact=")
            && let Some((name, path)) = value.split_once(' ')
            && let Some(item) = tree.components.iter_mut().find(|item| item.name == name)
        {
            item.artifacts.push(path.trim().to_owned());
        }
    }
    if tree.version.is_empty() || tree.scheme.is_empty() {
        return None;
    }
    Some(tree)
}

/// 最后一步调用的写标记：先写同目录临时文件再改名，进程被杀不会留下半个标记。
///
/// 补丁号显式传入，不从内容反推路径；内容里的 `version=` 必须和它一致。
pub fn write(root: &Path, target: &str, version: &str, tree: &InstalledTree) -> Result<()> {
    let path = marker_path(root, target, version);
    let dir = path
        .parent()
        .with_context(|| format!("算不出 {} 的目录", path.display()))?;
    fs::create_dir_all(dir).with_context(|| format!("建不了 {}", dir.display()))?;

    let mut text = format!("version={version}\nscheme={}\n", tree.scheme);
    if tree.has_identity() {
        if !tree.target.is_empty() {
            text.push_str(&format!("target={}\n", tree.target));
        }
        if !tree.product.is_empty() {
            text.push_str(&format!("product={}\n", tree.product));
        }
        if !tree.series.is_empty() {
            text.push_str(&format!("series={}\n", tree.series));
        }
        if !tree.tag.is_empty() {
            text.push_str(&format!("tag={}\n", tree.tag));
        }
        if !tree.package_name.is_empty() {
            text.push_str(&format!("package={}\n", tree.package_name));
        }
    }
    if !tree.resolution.is_empty() {
        text.push_str(&format!("resolution={}\n", tree.resolution));
    }
    if !tree.inputs.is_empty() {
        text.push_str(&format!("inputs={}\n", tree.inputs));
    }
    if !tree.scheme_cmd.is_empty() {
        text.push_str(&format!("scheme_cmd={}\n", tree.scheme_cmd));
    }
    if !tree.toolchain.is_empty() {
        text.push_str(&format!("toolchain={}\n", tree.toolchain));
    }
    for item in &tree.components {
        text.push_str(&format!("component={} mode={}\n", item.name, item.mode));
        if !item.ini.is_empty() {
            text.push_str(&format!("ini={} {}\n", item.name, item.ini));
        }
        if !item.ini_hash.is_empty() {
            text.push_str(&format!("ini_hash={} {}\n", item.name, item.ini_hash));
        }
        for artifact in &item.artifacts {
            text.push_str(&format!("artifact={} {}\n", item.name, artifact));
        }
    }

    let tmp = dir.join(format!("{FILE_NAME}.tmp"));
    fs::write(&tmp, text).with_context(|| format!("写不了 {}", tmp.display()))?;
    fs::rename(&tmp, &path)
        .with_context(|| format!("改名不了 {} → {}", tmp.display(), path.display()))?;
    Ok(())
}

/// 一次构建的方案：指纹 + 可复制的 install 命令。
pub struct Scheme {
    pub digest: String,
    pub command: String,
}

impl Scheme {
    #[allow(clippy::too_many_arguments)]
    pub fn new(
        product: &str,
        series: &str,
        sel: &Selection,
        component_bindings: &BTreeMap<String, crate::bind::SlotChoice>,
        dep_bindings: &BTreeMap<String, crate::bind::SlotChoice>,
        sections: &BTreeMap<String, TargetSelection>,
        thread_safety: &str,
        configure: &[String],
        inputs: &BTreeMap<String, String>,
        product_features: &[String],
    ) -> Self {
        Self {
            digest: scheme_digest_scoped(
                sel,
                component_bindings,
                dep_bindings,
                sections,
                thread_safety,
                product_features,
            ),
            command: scheme_command_scoped(
                product,
                series,
                sel,
                component_bindings,
                dep_bindings,
                sections,
                thread_safety,
                configure,
                inputs,
                product_features,
            ),
        }
    }
}

/// 把方案渲染成一条可复制执行的 install 命令（组件 / 依赖绑定分开）。
#[allow(clippy::too_many_arguments)]
pub fn scheme_command_scoped(
    product: &str,
    series: &str,
    sel: &Selection,
    component_bindings: &BTreeMap<String, crate::bind::SlotChoice>,
    dep_bindings: &BTreeMap<String, crate::bind::SlotChoice>,
    sections: &BTreeMap<String, TargetSelection>,
    thread_safety: &str,
    configure: &[String],
    inputs: &BTreeMap<String, String>,
    product_features: &[String],
) -> String {
    render_scheme_scoped(
        product,
        series,
        None,
        sel,
        component_bindings,
        dep_bindings,
        sections,
        thread_safety,
        configure,
        inputs,
        None,
        None,
        product_features,
    )
}

/// `scheme --lock`：组件和依赖的精确版本表分开传入。
#[allow(clippy::too_many_arguments)]
pub fn scheme_command_locked_scoped(
    product: &str,
    series: &str,
    version: &str,
    sel: &Selection,
    component_bindings: &BTreeMap<String, crate::bind::SlotChoice>,
    dep_bindings: &BTreeMap<String, crate::bind::SlotChoice>,
    sections: &BTreeMap<String, TargetSelection>,
    thread_safety: &str,
    configure: &[String],
    inputs: &BTreeMap<String, String>,
    exact_components: &BTreeMap<String, String>,
    exact_deps: &BTreeMap<String, String>,
    product_features: &[String],
) -> String {
    render_scheme_scoped(
        product,
        series,
        Some(version),
        sel,
        component_bindings,
        dep_bindings,
        sections,
        thread_safety,
        configure,
        inputs,
        Some(exact_components),
        Some(exact_deps),
        product_features,
    )
}

/// 把方案渲染成一条可复制执行的 install 命令。
///
/// 含：完整组件列表、mode、组件自己的 feature、依赖转授、用户钉的版本线、
/// 用户附加的 configure 参数；
/// 不含：补丁号、解析出来的依赖线交集、feature 并集、recipe 的 configure 参数。
#[cfg(test)]
#[allow(clippy::too_many_arguments)]
pub fn scheme_command(
    product: &str,
    series: &str,
    sel: &Selection,
    bindings: &BTreeMap<String, crate::bind::SlotChoice>,
    sections: &BTreeMap<String, TargetSelection>,
    thread_safety: &str,
    configure: &[String],
    inputs: &BTreeMap<String, String>,
    is_dep: &dyn Fn(&str) -> bool,
    product_features: &[String],
) -> String {
    let (components, deps) = split_legacy_bindings(bindings, is_dep);
    scheme_command_scoped(
        product,
        series,
        sel,
        &components,
        &deps,
        sections,
        thread_safety,
        configure,
        inputs,
        product_features,
    )
}

/// `scheme --lock`：和普通 `scheme` 共用渲染，只额外写产品补丁和精确版本。
#[cfg(test)]
#[allow(clippy::too_many_arguments)]
pub fn scheme_command_locked(
    product: &str,
    series: &str,
    version: &str,
    sel: &Selection,
    bindings: &BTreeMap<String, crate::bind::SlotChoice>,
    sections: &BTreeMap<String, TargetSelection>,
    thread_safety: &str,
    configure: &[String],
    inputs: &BTreeMap<String, String>,
    exact: &BTreeMap<String, String>,
    is_dep: &dyn Fn(&str) -> bool,
    product_features: &[String],
) -> String {
    let (components, deps) = split_legacy_bindings(bindings, is_dep);
    let mut exact_components = BTreeMap::new();
    let mut exact_deps = BTreeMap::new();
    for (name, version) in exact {
        if is_dep(name) {
            exact_deps.insert(name.clone(), version.clone());
        } else {
            exact_components.insert(name.clone(), version.clone());
        }
    }
    scheme_command_locked_scoped(
        product,
        series,
        version,
        sel,
        &components,
        &deps,
        sections,
        thread_safety,
        configure,
        inputs,
        &exact_components,
        &exact_deps,
        product_features,
    )
}

#[cfg(test)]
fn split_legacy_bindings(
    bindings: &BTreeMap<String, crate::bind::SlotChoice>,
    is_dep: &dyn Fn(&str) -> bool,
) -> (
    BTreeMap<String, crate::bind::SlotChoice>,
    BTreeMap<String, crate::bind::SlotChoice>,
) {
    let mut components = BTreeMap::new();
    let mut deps = BTreeMap::new();
    for (name, choice) in bindings {
        if is_dep(name) {
            deps.insert(name.clone(), choice.clone());
        } else {
            components.insert(name.clone(), choice.clone());
        }
    }
    (components, deps)
}

fn choice_text(choice: &crate::bind::SlotChoice, slot: &str) -> String {
    if choice.package.is_empty() || choice.package == slot {
        choice.line.clone()
    } else {
        format!("{}@{}", choice.package, choice.line)
    }
}

/// 一条 `--dep` 的导出内容；只包含要写回命令的显式意图。
#[derive(Debug, Default)]
struct DepExport {
    source: Option<String>,
    provider: Option<String>,
    version: Option<String>,
    variant: Option<String>,
    features: Vec<String>,
}

#[allow(clippy::too_many_arguments)]
fn render_scheme_scoped(
    product: &str,
    series: &str,
    version: Option<&str>,
    sel: &Selection,
    component_bindings: &BTreeMap<String, crate::bind::SlotChoice>,
    dep_bindings: &BTreeMap<String, crate::bind::SlotChoice>,
    sections: &BTreeMap<String, TargetSelection>,
    thread_safety: &str,
    configure: &[String],
    inputs: &BTreeMap<String, String>,
    exact_components: Option<&BTreeMap<String, String>>,
    exact_deps: Option<&BTreeMap<String, String>>,
    product_features: &[String],
) -> String {
    let mut specs: Vec<Spec> = Vec::new();
    for (name, spec) in &sel.per_component {
        let mut attributes = Vec::new();
        if let Some(mode) = &spec.mode
            && !mode.is_empty()
        {
            attributes.push(SpecAttribute {
                key: "mode".to_owned(),
                value: SpecValue::Scalar(mode.clone()),
            });
        }
        if let Some(features) = feature_tokens(spec)
            && !features.is_empty()
        {
            attributes.push(SpecAttribute {
                key: "feature".to_owned(),
                value: SpecValue::List(features),
            });
        }
        for (dep, features) in &spec.deps {
            attributes.push(SpecAttribute {
                key: "dep".to_owned(),
                value: SpecValue::DepFeatures {
                    name: dep.clone(),
                    features: features.clone(),
                },
            });
        }
        for (target, features) in &spec.component_deps {
            attributes.push(SpecAttribute {
                key: "component".to_owned(),
                value: SpecValue::ComponentFeatures {
                    name: target.clone(),
                    features: features.clone(),
                },
            });
        }
        let pinned = exact_components.and_then(|exact| exact.get(name)).cloned();
        let line = pinned.or_else(|| spec.version.clone()).or_else(|| {
            component_bindings
                .get(name)
                .map(|choice| choice.line.clone())
        });
        if let Some(line) = line {
            attributes.push(SpecAttribute {
                key: "version".to_owned(),
                value: SpecValue::Scalar(line),
            });
        }
        specs.push(Spec {
            name: name.clone(),
            attributes,
            bare: None,
        });
    }
    // 依赖的显式意图：source / provider / version / variant / feature。
    let mut dep_export: BTreeMap<String, DepExport> = BTreeMap::new();
    for (name, intent) in &sel.dep_intents {
        let entry = dep_export.entry(name.clone()).or_default();
        entry.source = intent.source.clone();
        entry.variant = intent.variant.clone();
        entry.features = intent.features.clone();
    }
    if let Some(exact) = exact_deps {
        for (name, version) in exact {
            let entry = dep_export.entry(name.clone()).or_default();
            entry.version = Some(version.clone());
            if let Some(choice) = dep_bindings.get(name)
                && !choice.package.is_empty()
                && choice.package != *name
            {
                entry.provider = Some(choice.package.clone());
            }
        }
    }
    for (name, choice) in dep_bindings {
        let already_exact = exact_deps.is_some_and(|exact| exact.contains_key(name));
        let entry = dep_export.entry(name.clone()).or_default();
        if !already_exact {
            entry.version = Some(choice.line.clone());
        }
        if !choice.package.is_empty() && choice.package != *name {
            entry.provider = Some(choice.package.clone());
        }
    }
    let mut pins = String::new();
    for (name, dep) in &dep_export {
        // 只有版本线且没有别的显式意图时保留旧简写，读起来短。
        let simple = dep.source.is_none()
            && dep.variant.is_none()
            && dep.features.is_empty()
            && dep.provider.is_none();
        if simple {
            if let Some(version) = &dep.version {
                pins.push_str(&format!(" --dep {name}={version}"));
            }
            continue;
        }
        let mut attrs = Vec::new();
        if let Some(source) = &dep.source {
            attrs.push(format!("source:{source}"));
        }
        if let Some(provider) = &dep.provider {
            attrs.push(format!("provider:{provider}"));
        }
        if let Some(version) = &dep.version {
            attrs.push(format!("version:{version}"));
        }
        if let Some(variant) = &dep.variant {
            attrs.push(format!("variant:{variant}"));
        }
        if !dep.features.is_empty() {
            attrs.push(format!("feature:[{}]", dep.features.join(",")));
        }
        if attrs.is_empty() {
            continue;
        }
        let spec = format!("{name}={}", attrs.join(","));
        pins.push_str(&format!(" --dep {}", crate::render::shell_quote(&spec)));
    }
    let target = match version {
        Some(version) => format!("{product}@{version}"),
        None => format!("{product}@{series}"),
    };
    let thread = if thread_safety.is_empty() {
        String::new()
    } else {
        format!(" --thread-safety {thread_safety}")
    };
    let sections: String = sections
        .iter()
        .map(|(section, selection)| crate::sections::scheme_args(section, selection))
        .collect();
    let extra: String = configure
        .iter()
        .map(|arg| format!(" --configure={}", crate::render::shell_quote(arg)))
        .collect();
    let features = render_product_features(product_features);
    let inputs: String = inputs
        .iter()
        .map(|(name, value)| {
            let flag = name.replace('_', "-");
            format!(" --{flag}={}", crate::render::shell_quote(value))
        })
        .collect();
    let scheme = if specs.is_empty() {
        String::new()
    } else {
        let text: Vec<String> = specs.iter().map(Spec::render).collect();
        format!(" '{}'", text.join(";"))
    };
    format!("phprt install {target}{scheme}{sections}{thread}{extra}{features}{inputs}{pins}")
}

#[cfg(test)]
#[allow(clippy::too_many_arguments)]
fn render_scheme(
    product: &str,
    series: &str,
    version: Option<&str>,
    sel: &Selection,
    bindings: &BTreeMap<String, crate::bind::SlotChoice>,
    sections: &BTreeMap<String, TargetSelection>,
    thread_safety: &str,
    configure: &[String],
    inputs: &BTreeMap<String, String>,
    exact: Option<&BTreeMap<String, String>>,
    is_dep: &dyn Fn(&str) -> bool,
    product_features: &[String],
) -> String {
    let (components, deps) = split_legacy_bindings(bindings, is_dep);
    let mut exact_components = BTreeMap::new();
    let mut exact_deps = BTreeMap::new();
    if let Some(exact) = exact {
        for (name, version) in exact {
            if is_dep(name) {
                exact_deps.insert(name.clone(), version.clone());
            } else {
                exact_components.insert(name.clone(), version.clone());
            }
        }
    }
    render_scheme_scoped(
        product,
        series,
        version,
        sel,
        &components,
        &deps,
        sections,
        thread_safety,
        configure,
        inputs,
        exact.map(|_| &exact_components),
        exact.map(|_| &exact_deps),
        product_features,
    )
}

/// 产品 feature 的规范导出：按名字字典序，`-名字` 保留关闭语义。
///
/// 只有负项时值以 `-` 开头，必须写成 `--feature=-a,-b`，否则会被当成命令行选项。
fn render_product_features(features: &[String]) -> String {
    if features.is_empty() {
        return String::new();
    }
    // 正项在前、负项在后，各自按名字排序，得到稳定文本 `a,-b`；
    // 只有负项时整串以 `-` 开头，改用 `--feature=-a,-b`。
    let mut on: Vec<&str> = features
        .iter()
        .filter(|item| !item.starts_with('-'))
        .map(String::as_str)
        .collect();
    let mut off: Vec<&str> = features
        .iter()
        .filter_map(|item| item.strip_prefix('-'))
        .collect();
    on.sort_unstable();
    on.dedup();
    off.sort_unstable();
    off.dedup();
    let mut parts: Vec<String> = on.iter().map(|item| (*item).to_owned()).collect();
    parts.extend(off.iter().map(|item| format!("-{item}")));
    let joined = parts.join(",");
    if joined.starts_with('-') {
        format!(" --feature={}", crate::render::shell_quote(&joined))
    } else {
        format!(" --feature {}", crate::render::shell_quote(&joined))
    }
}

/// 组件 feature 的导出 token：表达式优先，其次求值后的集合；都没写时 None。
fn feature_tokens(spec: &ComponentSpec) -> Option<Vec<String>> {
    match (&spec.feature_expr, &spec.features) {
        (Some(expr), _) => Some(expr.to_tokens()),
        (None, Some(set)) => Some(set.iter().cloned().collect()),
        (None, None) => None,
    }
}

/// 指纹用的组件 feature：表达式按 v17 写法记（[`legacy_tokens`]），求值后的集合原样记。
fn digest_feature_tokens(spec: &ComponentSpec) -> Option<Vec<String>> {
    match (&spec.feature_expr, &spec.features) {
        (Some(expr), _) => Some(legacy_tokens(&expr.to_tokens())),
        (None, Some(set)) => Some(set.iter().cloned().collect()),
        (None, None) => None,
    }
}

/// 方案指纹：只含用户输入——组件名、mode、feature、依赖转授、版本线、绑定。
/// 不含补丁号、解析出的依赖线交集、configure 参数、环境变量。
#[cfg(test)]
pub fn scheme_digest(
    sel: &Selection,
    bindings: &BTreeMap<String, crate::bind::SlotChoice>,
    sections: &BTreeMap<String, TargetSelection>,
    thread_safety: &str,
    product_features: &[String],
) -> String {
    let mut text = String::new();
    for (section, selection) in sections {
        text.push_str(&format!("section={section}\n"));
        text.push_str(&crate::sections::digest_text(selection));
    }
    text.push_str(&format!("thread_safety={thread_safety}\n"));
    if !product_features.is_empty() {
        let legacy = legacy_tokens(product_features);
        let mut features: Vec<&String> = legacy.iter().collect();
        features.sort();
        features.dedup();
        for feature in features {
            text.push_str(&format!("product_feature={feature}\n"));
        }
    }
    for (name, spec) in &sel.per_component {
        text.push_str(&format!("component={name}\n"));
        text.push_str(&format!("mode={}\n", spec.mode.as_deref().unwrap_or("")));
        match digest_feature_tokens(spec) {
            Some(features) => {
                // `[]`（显式空集合）和空集合对构建等价，指纹不区分这两种写法。
                let features: Vec<String> =
                    features.into_iter().filter(|item| item != "[]").collect();
                text.push_str("features=expression\n");
                for feature in features {
                    text.push_str(&format!("feature={feature}\n"));
                }
            }
            None => text.push_str("features=default\n"),
        }
        for (dep, features) in &spec.deps {
            let features = legacy_request(features);
            let mut features: Vec<&String> = features.iter().collect();
            features.sort();
            let joined: Vec<&str> = features.iter().map(|item| item.as_str()).collect();
            text.push_str(&format!("dep={dep}[{}]\n", joined.join(",")));
        }
        for (target, features) in &spec.component_deps {
            let features = legacy_request(features);
            let mut features: Vec<&String> = features.iter().collect();
            features.sort();
            let joined: Vec<&str> = features.iter().map(|item| item.as_str()).collect();
            text.push_str(&format!("component_dep={target}[{}]\n", joined.join(",")));
        }
        if let Some(line) = &spec.version {
            text.push_str(&format!("version={line}\n"));
        }
    }
    for (name, choice) in bindings {
        text.push_str(&format!("binding={name}={}\n", choice_text(choice, name)));
    }
    // 依赖级意图也是用户输入：source / variant / feature 任一变化都要改变指纹。
    for (name, intent) in &sel.dep_intents {
        text.push_str(&format!("dep_intent={name}\n"));
        if let Some(source) = &intent.source {
            text.push_str(&format!("source={source}\n"));
        }
        if let Some(variant) = &intent.variant {
            text.push_str(&format!("variant={variant}\n"));
        }
        let legacy = legacy_tokens(&intent.features);
        let mut features: Vec<&String> = legacy.iter().collect();
        features.sort();
        for feature in features {
            text.push_str(&format!("dep_feature={feature}\n"));
        }
    }
    digest(&text)
}

/// 方案指纹（组件 / 依赖绑定分开）；没有重名时与旧版 `scheme_digest` 等价。
pub fn scheme_digest_scoped(
    sel: &Selection,
    component_bindings: &BTreeMap<String, crate::bind::SlotChoice>,
    dep_bindings: &BTreeMap<String, crate::bind::SlotChoice>,
    sections: &BTreeMap<String, TargetSelection>,
    thread_safety: &str,
    product_features: &[String],
) -> String {
    let mut text = String::new();
    for (section, selection) in sections {
        text.push_str(&format!("section={section}\n"));
        text.push_str(&crate::sections::digest_text(selection));
    }
    text.push_str(&format!("thread_safety={thread_safety}\n"));
    if !product_features.is_empty() {
        let legacy = legacy_tokens(product_features);
        let mut features: Vec<&String> = legacy.iter().collect();
        features.sort();
        features.dedup();
        for feature in features {
            text.push_str(&format!("product_feature={feature}\n"));
        }
    }
    for (name, spec) in &sel.per_component {
        text.push_str(&format!("component={name}\n"));
        text.push_str(&format!("mode={}\n", spec.mode.as_deref().unwrap_or("")));
        match digest_feature_tokens(spec) {
            Some(features) => {
                // `[]`（显式空集合）和空集合对构建等价，指纹不区分这两种写法。
                let features: Vec<String> =
                    features.into_iter().filter(|item| item != "[]").collect();
                text.push_str("features=expression\n");
                for feature in features {
                    text.push_str(&format!("feature={feature}\n"));
                }
            }
            None => text.push_str("features=default\n"),
        }
        for (dep, features) in &spec.deps {
            let features = legacy_request(features);
            let mut features: Vec<&String> = features.iter().collect();
            features.sort();
            let joined: Vec<&str> = features.iter().map(|item| item.as_str()).collect();
            text.push_str(&format!("dep={dep}[{}]\n", joined.join(",")));
        }
        for (target, features) in &spec.component_deps {
            let features = legacy_request(features);
            let mut features: Vec<&String> = features.iter().collect();
            features.sort();
            let joined: Vec<&str> = features.iter().map(|item| item.as_str()).collect();
            text.push_str(&format!("component_dep={target}[{}]\n", joined.join(",")));
        }
        if let Some(line) = &spec.version {
            text.push_str(&format!("version={line}\n"));
        }
    }
    // 同名组件和依赖槽同时存在时分别带作用域前缀；没有重名时保持旧格式。
    let mut names: BTreeSet<&str> = BTreeSet::new();
    names.extend(component_bindings.keys().map(String::as_str));
    names.extend(dep_bindings.keys().map(String::as_str));
    for name in names {
        let component = component_bindings.get(name);
        let dep = dep_bindings.get(name);
        match (component, dep) {
            (Some(choice), Some(choice_dep)) => {
                text.push_str(&format!(
                    "component_binding={name}={}\n",
                    choice_text(choice, name)
                ));
                text.push_str(&format!(
                    "dep_binding={name}={}\n",
                    choice_text(choice_dep, name)
                ));
            }
            (Some(choice), None) => {
                text.push_str(&format!("binding={name}={}\n", choice_text(choice, name)));
            }
            (None, Some(choice)) => {
                text.push_str(&format!("binding={name}={}\n", choice_text(choice, name)));
            }
            (None, None) => {}
        }
    }
    // 依赖级意图也是用户输入：source / variant / feature 任一变化都要改变指纹。
    for (name, intent) in &sel.dep_intents {
        text.push_str(&format!("dep_intent={name}\n"));
        if let Some(source) = &intent.source {
            text.push_str(&format!("source={source}\n"));
        }
        if let Some(variant) = &intent.variant {
            text.push_str(&format!("variant={variant}\n"));
        }
        let legacy = legacy_tokens(&intent.features);
        let mut features: Vec<&String> = legacy.iter().collect();
        features.sort();
        for feature in features {
            text.push_str(&format!("dep_feature={feature}\n"));
        }
    }
    digest(&text)
}

/// 文件内容指纹，用来判断 ini 有没有被手改过。
pub fn file_digest(path: &Path) -> Result<String> {
    let bytes = fs::read(path).with_context(|| format!("读不了 {}", path.display()))?;
    Ok(digest(&String::from_utf8_lossy(&bytes)))
}

/// 一次解析的版本指纹：产品补丁 + 每个构建节点的 line / version / sha256。
///
/// 结果与节点传入顺序无关：先按 `Target::id` 建 BTreeMap，再按固定字段顺序
/// 序列化，最后算 sha256。同一组节点无论以什么顺序收集，指纹都相同。
///
/// 只用于比较“这次解析和上次是不是同一批补丁”，不能拿来还原版本。
pub fn resolution_digest(product_version: &str, nodes: &[&Target]) -> String {
    let mut canonical: BTreeMap<String, String> = BTreeMap::new();
    for node in nodes {
        // 工具是可重建的构建缓存，不是版本解析的一部分。
        if node.kind == Kind::Tool {
            continue;
        }
        canonical.insert(
            node.id(),
            format!(
                "kind={}\nname={}\nline={}\nversion={}\nsha256={}\n",
                node.kind.as_str(),
                node.name,
                node.line,
                node.version,
                node.sha256
            ),
        );
    }
    let mut text = format!("product={product_version}\n");
    for (id, body) in canonical {
        text.push_str(&format!("node={id}\n{body}"));
    }
    digest(&text)
}

/// 构建参数指纹：recipe 的构建参数 + 本次选中项。
///
/// 只序列化 recipe 数据（占位符不展开、不含宿主路径和编译器版本），所以换机器
/// 不会误判。工具节点是可重建缓存，不参与；`desc` / `ignored` / `runtime_ignore` 不影响产物，清掉。
#[cfg(test)]
pub fn inputs_digest(
    nodes: &[&Target],
    sel: &Selection,
    build: &str,
    goruntime: crate::config::GoRuntime,
    gocache: crate::config::GoCache,
) -> String {
    inputs_digest_with_linker(
        nodes,
        sel,
        build,
        goruntime,
        gocache,
        None,
        crate::config::DependencyLayout::ProductLocal,
        std::path::Path::new(""),
        &BTreeMap::new(),
        &crate::strip::StripConfig::default(),
        "lto=off\n",
        "",
    )
}

/// 同 `inputs_digest`，额外记录解析后的具名 Linker、依赖布局和 shared-opt 的 opt 根。
///
/// `system` / 未配置 / 不可用都不加任何行，指纹与改动前完全一致。
#[allow(clippy::too_many_arguments)]
pub fn inputs_digest_with_linker(
    nodes: &[&Target],
    sel: &Selection,
    build: &str,
    goruntime: crate::config::GoRuntime,
    gocache: crate::config::GoCache,
    linker: Option<&crate::linker::Resolved>,
    layout: crate::config::DependencyLayout,
    opt_root: &std::path::Path,
    dep_variants: &BTreeMap<String, String>,
    product_strip: &crate::strip::StripConfig,
    lto_identity: &str,
    compiler_identity: &str,
) -> String {
    let mut canonical: BTreeMap<String, String> = BTreeMap::new();
    for node in nodes {
        if node.kind == Kind::Tool {
            continue;
        }
        let mut copy = (*node).clone();
        copy.desc.clear();
        copy.ignored.clear();
        copy.runtime_ignore.clear();
        let body = serde_json::to_string(&copy).unwrap_or_default();
        canonical.insert(node.id(), body);
    }
    let sections = nodes
        .iter()
        .find(|node| node.kind == Kind::Product)
        .map(|product| product.selected_sections.clone())
        .unwrap_or_default();
    let mut text = String::from("inputs\n");
    if build != "host" {
        text.push_str(&format!("build={build}\n"));
    }
    text.push_str(&format!("goruntime={}\n", goruntime.as_str()));
    text.push_str(&format!("gocache={}\n", gocache.as_str()));
    // 布局始终进身份：切换必须重建。shared-opt 的 opt 根也进：rpath 烧的是它。
    text.push_str(&format!("dependency_layout={}\n", layout.as_str()));
    if layout == crate::config::DependencyLayout::SharedOpt && !opt_root.as_os_str().is_empty() {
        text.push_str(&format!("opt_root={}\n", opt_root.display()));
    }
    text.push_str(&format!(
        "selection={}\n",
        serde_json::to_string(sel).unwrap_or_default()
    ));
    for (slot, variant) in dep_variants {
        text.push_str(&format!("dep_variant={slot}={variant}\n"));
    }
    text.push_str(&product_strip.identity_text());
    text.push_str(lto_identity);
    text.push_str(compiler_identity);
    text.push_str(&format!(
        "sections={}\n",
        serde_json::to_string(&sections).unwrap_or_default()
    ));
    if let Some(product) = nodes.iter().find(|node| node.kind == Kind::Product) {
        for arg in &product.extra_configure {
            text.push_str(&format!("configure={arg}\n"));
        }
        // 迁移包的 Feature 选择与行为不再回写声明字段；把 ResolvedTarget 的
        // 最终 Feature 集合显式计入输入指纹，切 Feature 必须触发增量重编。
        if product.definition.is_some() {
            for feature in &product.selected_features {
                text.push_str(&format!("feature={feature}\n"));
            }
            for need in crate::behavior::effective_needs(product, Some(sel), None) {
                text.push_str(&format!("need={}\n", need.slot()));
            }
            for artifact in crate::behavior::product_artifacts(product) {
                text.push_str(&format!("artifact={artifact}\n"));
            }
            for (key, values) in crate::behavior::product_configure_options(product) {
                for value in values {
                    text.push_str(&format!("option={key}={value}\n"));
                }
            }
        }
    }
    if let Some(crate::linker::Resolved::Named { name, flows, .. }) = linker {
        text.push_str(&format!("linker={name}\n"));
        let mut used: BTreeSet<crate::linker::FlowKind> = BTreeSet::new();
        for node in nodes {
            if let Some(kind) = crate::linker::flow_kind(node.kind, node.build.as_ref()) {
                used.insert(kind);
            }
        }
        for kind in used {
            if let Some(spec) = flows.get(&kind) {
                text.push_str(&format!("flow.{}={}\n", kind.as_str(), spec.canonical()));
            }
        }
    }
    for (id, body) in canonical {
        text.push_str(&format!("node={id}\n{body}\n"));
    }
    digest(&text)
}

/// 指纹里的 feature 表达式按 v17 的写法记，保证 state 从 v17 迁到 v18 后已装的树指纹不变：
/// 加减表达式记成 `...` + 各项，`-*` 开头的精确集合记成去掉 `-*` 的各项，只有 `-*` 记成 `[]`。
/// 产品 / 依赖 / 组件 / 运行时库的表达式都走这里；组件的 `dep:` 请求原来就是 delta，不走。
fn legacy_tokens(tokens: &[String]) -> Vec<String> {
    if tokens.is_empty() {
        return Vec::new();
    }
    if tokens.first().map(String::as_str) == Some("-*") {
        let rest: Vec<String> = tokens[1..].to_vec();
        return if rest.is_empty() {
            vec!["[]".to_owned()]
        } else {
            rest
        };
    }
    let mut out = vec!["...".to_owned()];
    out.extend(tokens.iter().cloned());
    out
}

/// 组件 `dep:` / `component:` 请求：v17 里 `[]` 是清空，v18 写 `-*`。
fn legacy_request(tokens: &[String]) -> Vec<String> {
    tokens
        .iter()
        .map(|item| {
            if item == "-*" {
                "[]".to_owned()
            } else {
                item.clone()
            }
        })
        .collect()
}

fn digest(text: &str) -> String {
    use sha2::Digest;
    let value = sha2::Sha256::digest(text.as_bytes());
    value.iter().map(|b| format!("{b:02x}")).collect()
}

/// `install` 的现场判定。`--reinstall` / `--reset` 只跳过这里的拒绝，不影响后面的下载和编译错误。
pub fn decide(facts: &InstallFacts<'_>, force: bool) -> Result<Plan> {
    let InstallFacts {
        product,
        series,
        target,
        installed,
        explicit_patch,
        site,
        scheme,
        resolution,
        inputs,
        requested_command,
        tree,
        installed_tree,
        command,
        sapi_args,
    } = facts;

    if !installed.is_empty() && installed == target {
        return match (site, force) {
            // state 说装过，树被删了：没有什么要保护的东西，直接装。
            (Site::Absent, _) => Ok(Plan::Install),
            // 目标补丁已经装过：先把现有树改名备份，再全新安装。
            (_, true) => Ok(Plan::InstallAfterBackup),
            // 目录在、标记不在：上次没装完。
            (Site::Interrupted, false) => Ok(Plan::Continue),
            (Site::Complete(record), false) => {
                let mut head = format!(
                    "{product} {target} 已安装（{tree}），已装方案与本次不同，没有改动任何文件"
                );
                if record.scheme != *scheme {
                    if !record.scheme_cmd.is_empty() {
                        head.push_str(&format!(
                            "\n  已装方案: {}\n  本次方案: {}",
                            record.scheme_cmd, requested_command
                        ));
                    } else {
                        head.push_str(&format!(
                            "\n  本次方案: {requested_command}\n  已装方案没记录，用 phprt scheme {product}@{series} 查看"
                        ));
                    }
                } else if !record.resolution.is_empty() && record.resolution != *resolution {
                    head = format!(
                        "{product} {target} 已安装（{tree}），本次解析出的版本与已装不同，没有改动任何文件"
                    );
                } else if !record.inputs.is_empty() && record.inputs != *inputs {
                    // 版本没变、只是 recipe 的构建参数变了：保留树，走增量构建。
                    return Ok(Plan::Rebuild);
                } else {
                    // 版本、方案、解析结果都一样：已经是目标状态，这次没有要装的东西。
                    return Ok(Plan::UpToDate);
                }
                bail!(
                    "{head}\n  \
                     用本次方案覆盖（旧树改名为 {tree}-backup-<日期> 保留）：\n    \
                     {command} install {product}@{target}{sapi_args} --reinstall\n  \
                     旧树不要了（删掉后按本次方案全新安装）：\n    \
                     rm -rf {tree} && {command} install {product}@{target}{sapi_args}"
                )
            }
        };
    }

    if force {
        // 补丁不同：直接装目标补丁，不动已装版本的安装树。
        return Ok(Plan::Install);
    }
    if *explicit_patch {
        return Ok(Plan::Install);
    }
    if matches!(site, Site::Interrupted) {
        // 目标补丁的树是半成品：接着装。
        return Ok(Plan::Continue);
    }
    if installed.is_empty() {
        return Ok(Plan::Install);
    }

    bail!(
        "已存在旧版本 {product} {installed}（{installed_tree}），本次解析到 {target}\n  \
         要装 {target}，请显式写补丁号：\n    \
         {command} install {product}@{target}{sapi_args}\n  \
         或者按本次方案重装：直接装 {target}，不动 {installed} 这个版本\n    \
         {command} install {product}@{series}{sapi_args} --reinstall"
    )
}

/// 把一棵安装树改名成 `<产品>-<补丁>-backup-<日期>`；重名依次加 `-2`、`-3`。
pub fn backup_tree(root: &Path, target: &str, version: &str) -> Result<PathBuf> {
    let from = tree_path(root, target, version);
    if !from.is_dir() {
        bail!("{} 不存在", from.display());
    }
    let parent = from
        .parent()
        .with_context(|| format!("算不出 {} 的目录", from.display()))?;
    let stamp = stamp()?;
    let base = if crate::layout::is_global() {
        let name = from
            .file_name()
            .map(|name| name.to_string_lossy().into_owned())
            .unwrap_or_else(|| format!("{target}-{version}"));
        format!("{name}-backup-{stamp}")
    } else {
        format!("{target}-{version}-backup-{stamp}")
    };
    let mut target = parent.join(&base);
    let mut index = 1;
    while target.exists() {
        index += 1;
        target = parent.join(format!("{base}-{index}"));
    }
    fs::rename(&from, &target)
        .with_context(|| format!("改名不了 {} → {}", from.display(), target.display()))?;
    Ok(target)
}

/// 备份目录名里的日期，用宿主 `date`，和文档里的 `$(date +%F-%H%M)` 一致。
fn stamp() -> Result<String> {
    let output = Command::new("date")
        .arg("+%F-%H%M")
        .output()
        .context("跑不起来 date")?;
    if !output.status.success() {
        bail!("date 退出 {}，拿不到当前日期", output.status);
    }
    let text = String::from_utf8_lossy(&output.stdout).trim().to_owned();
    if text.is_empty() {
        bail!("date 没有输出，拿不到当前日期");
    }
    Ok(text)
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::recipe::{ComponentSpec, Selection};

    fn facts<'a>(site: Site, scheme: &'a str) -> InstallFacts<'a> {
        InstallFacts {
            product: "php",
            series: "8.4",
            target: "8.4.14",
            installed: "8.4.14",
            explicit_patch: true,
            site,
            scheme,
            resolution: "res",
            inputs: "in",
            requested_command: "phprt install php@8.4 'swoole=mode=shared'",
            tree: ".phprt/php-8.4.14".into(),
            installed_tree: ".phprt/php-8.4.14".into(),
            command: "phprt",
            sapi_args: "",
        }
    }

    fn complete(scheme: &str) -> Site {
        Site::Complete(InstalledTree {
            version: "8.4.14".into(),
            target: String::new(),
            product: String::new(),
            series: String::new(),
            tag: String::new(),
            package_name: String::new(),
            scheme: scheme.to_owned(),
            resolution: String::new(),
            inputs: String::new(),
            scheme_cmd: "phprt install php@8.4 'gd=mode:static'".to_string(),
            toolchain: String::new(),
            components: Vec::new(),
        })
    }

    #[test]
    fn duplicate_install_is_up_to_date() {
        assert_eq!(
            decide(&facts(complete("abc"), "abc"), false).unwrap(),
            Plan::UpToDate
        );
    }

    #[test]
    fn duplicate_install_says_config_differs() {
        let err = decide(&facts(complete("old"), "new"), false)
            .unwrap_err()
            .to_string();
        assert!(
            err.contains(
                "php 8.4.14 已安装（.phprt/php-8.4.14），已装方案与本次不同，没有改动任何文件"
            ),
            "方案不同要拒绝并说明现场：{err}"
        );
        // 两份方案都打出来，用户能直接对比。
        assert!(
            err.contains("已装方案: phprt install php@8.4 'gd=mode:static'"),
            "{err}"
        );
        assert!(
            err.contains("本次方案: phprt install php@8.4 'swoole=mode=shared'"),
            "{err}"
        );
        // 两条出路都是可直接复制的命令：覆盖（备份旧树）、删除重装。
        assert!(
            err.contains("phprt install php@8.4.14 --reinstall"),
            "{err}"
        );
        assert!(
            err.contains("rm -rf .phprt/php-8.4.14 && phprt install php@8.4.14"),
            "{err}"
        );
    }

    #[test]
    fn reinstall_on_installed_patch_backs_up_then_installs() {
        assert_eq!(
            decide(&facts(complete("abc"), "abc"), true).unwrap(),
            Plan::InstallAfterBackup
        );
        // 半成品树也可以先改名再全新装。
        assert_eq!(
            decide(&facts(Site::Interrupted, "abc"), true).unwrap(),
            Plan::InstallAfterBackup
        );
    }

    #[test]
    fn unfinished_install_continues() {
        assert_eq!(
            decide(&facts(Site::Interrupted, "abc"), false).unwrap(),
            Plan::Continue
        );
    }

    #[test]
    fn deleted_tree_installs_directly() {
        assert_eq!(
            decide(&facts(Site::Absent, "abc"), false).unwrap(),
            Plan::Install
        );
    }

    #[test]
    fn series_install_over_older_patch_asks_for_explicit_patch() {
        let mut facts = facts(Site::Absent, "abc");
        facts.installed = "8.4.12";
        facts.installed_tree = ".phprt/php-8.4.12".into();
        facts.explicit_patch = false;
        let err = decide(&facts, false).unwrap_err().to_string();
        assert!(
            err.contains("已存在旧版本 php 8.4.12（.phprt/php-8.4.12），本次解析到 8.4.14"),
            "{err}"
        );
        assert!(err.contains("phprt install php@8.4.14"), "{err}");
        assert!(!err.contains("catalog"), "不要说 catalog 是不是最新：{err}");
    }

    #[test]
    fn force_over_older_patch_installs_without_backup() {
        let mut facts = facts(Site::Absent, "abc");
        facts.installed = "8.4.12";
        facts.explicit_patch = false;
        assert_eq!(decide(&facts, true).unwrap(), Plan::Install);
    }

    #[test]
    fn explicit_patch_over_older_patch_installs() {
        let mut facts = facts(Site::Absent, "abc");
        facts.installed = "8.4.12";
        facts.explicit_patch = true;
        assert_eq!(decide(&facts, false).unwrap(), Plan::Install);
    }

    #[test]
    fn first_install_is_always_allowed() {
        let mut facts = facts(Site::Absent, "abc");
        facts.installed = "";
        assert_eq!(decide(&facts, false).unwrap(), Plan::Install);
    }

    #[test]
    fn backup_tree_renames_and_avoids_collision() {
        let root = std::env::temp_dir().join(format!("phprt-backup-{}", std::process::id()));
        let _ = fs::remove_dir_all(&root);
        let tree = tree_path(&root, "php", "8.4.14");
        fs::create_dir_all(&tree).unwrap();
        fs::write(tree.join(FILE_NAME), "version=8.4.14\nscheme=abc\n").unwrap();

        let first = backup_tree(&root, "php", "8.4.14").unwrap();
        let name = first.file_name().unwrap().to_string_lossy().into_owned();
        assert!(name.starts_with("php-8.4.14-backup-"), "{name}");
        assert!(!tree.exists(), "原树应该已经改名");
        assert!(first.join(FILE_NAME).is_file(), "备份里要保留标记");

        // 同一分钟再备份一次：加 -2。
        fs::create_dir_all(&tree).unwrap();
        let second = backup_tree(&root, "php", "8.4.14").unwrap();
        let name = second.file_name().unwrap().to_string_lossy().into_owned();
        assert!(name.ends_with("-2"), "{name}");
        let _ = fs::remove_dir_all(&root);
    }

    #[test]
    fn backup_tree_reports_missing_tree() {
        let root = std::env::temp_dir().join(format!("phprt-backup-none-{}", std::process::id()));
        let _ = fs::remove_dir_all(&root);
        let err = backup_tree(&root, "php", "8.4.14").unwrap_err().to_string();
        assert!(err.contains("不存在"), "{err}");
    }

    fn node(kind: &str, name: &str, version: &str, sha256: &str) -> Target {
        serde_json::from_value(serde_json::json!({
            "kind": kind,
            "name": name,
            "version": version,
            "sha256": sha256,
        }))
        .unwrap()
    }

    #[test]
    fn resolution_digest_ignores_node_order() {
        let php = node("product", "php", "8.5.12", "aaa");
        let openssl = node("dep", "openssl", "3.5.9", "bbb");
        let zlib = node("dep", "zlib", "1.3.2", "ccc");

        let forward = resolution_digest("8.5.12", &[&php, &openssl, &zlib]);
        let backward = resolution_digest("8.5.12", &[&zlib, &php, &openssl]);
        assert_eq!(forward, backward);

        let newer = resolution_digest(
            "8.5.12",
            &[&php, &node("dep", "openssl", "3.5.10", "bbb"), &zlib],
        );
        assert_ne!(forward, newer);
    }

    #[test]
    fn marker_version_must_match_the_expected_tree() {
        let root = std::env::temp_dir().join(format!("phprt-marker-ver-{}", std::process::id()));
        let _ = fs::remove_dir_all(&root);
        let dir = tree_path(&root, "php", "8.5.13");
        fs::create_dir_all(&dir).unwrap();
        fs::write(
            dir.join(FILE_NAME),
            "version=8.5.12\nscheme=abc\nresolution=res\n",
        )
        .unwrap();
        // 目录被改名或 prefix 换了补丁：标记不能证明这棵树是 8.5.13。
        assert_eq!(site(&root, "php", "8.5.13"), Site::Interrupted);
        assert_eq!(site(&root, "php", "8.5.12"), Site::Absent);
        let _ = fs::remove_dir_all(&root);
    }

    #[test]
    fn same_scheme_different_resolution_is_not_consistent() {
        let mut site = complete("abc");
        if let Site::Complete(tree) = &mut site {
            tree.resolution = "old".into();
        }
        let err = decide(&facts(site, "abc"), false).unwrap_err().to_string();
        assert!(
            err.contains("本次解析出的版本与已装不同，没有改动任何文件"),
            "{err}"
        );
    }

    #[test]
    fn changed_build_inputs_mean_incremental_rebuild() {
        // 版本和方案都没变，只是构建参数不同：保留树，增量重编。
        let mut changed = match complete("abc") {
            Site::Complete(mut record) => {
                record.inputs = "old".into();
                Site::Complete(record)
            }
            other => other,
        };
        assert_eq!(
            decide(&facts(changed.clone(), "abc"), false).unwrap(),
            Plan::Rebuild
        );

        // 参数相同：已经是目标状态，本次没有要做的。
        changed = match changed {
            Site::Complete(mut record) => {
                record.inputs = "in".into();
                Site::Complete(record)
            }
            other => other,
        };
        assert_eq!(
            decide(&facts(changed, "abc"), false).unwrap(),
            Plan::UpToDate
        );
    }

    #[test]
    fn inputs_digest_follows_go_policies() {
        use crate::config::{GoCache, GoRuntime};
        let php = node("product", "php", "8.5.12", "aaa");
        let base = inputs_digest(
            &[&php],
            &Selection::default(),
            "host",
            GoRuntime::Auto,
            GoCache::Local,
        );
        assert_ne!(
            base,
            inputs_digest(
                &[&php],
                &Selection::default(),
                "host",
                GoRuntime::System,
                GoCache::Local
            )
        );
        assert_ne!(
            base,
            inputs_digest(
                &[&php],
                &Selection::default(),
                "host",
                GoRuntime::Auto,
                GoCache::System
            )
        );
    }

    #[test]
    fn inputs_digest_follows_recipe_build_parameters() {
        let mut openssl = node("dep", "openssl", "3.5.9", "bbb");
        let php = node("product", "php", "8.5.12", "aaa");
        let first = inputs_digest(
            &[&php, &openssl],
            &Selection::default(),
            "host",
            crate::config::GoRuntime::Auto,
            crate::config::GoCache::Local,
        );

        // 节点顺序不影响。
        assert_eq!(
            first,
            inputs_digest(
                &[&openssl, &php],
                &Selection::default(),
                "host",
                crate::config::GoRuntime::Auto,
                crate::config::GoCache::Local
            )
        );

        // 改 configure 参数就变。
        openssl.configure = vec!["--openssldir=/etc/ssl".into()];
        let second = inputs_digest(
            &[&php, &openssl],
            &Selection::default(),
            "host",
            crate::config::GoRuntime::Auto,
            crate::config::GoCache::Local,
        );
        assert_ne!(first, second);

        // 只改描述和 audit 理由不变。
        let mut described = openssl.clone();
        described.desc = "换了描述".into();
        described.ignored.insert("x".into(), "理由".into());
        assert_eq!(
            second,
            inputs_digest(
                &[&php, &described],
                &Selection::default(),
                "host",
                crate::config::GoRuntime::Auto,
                crate::config::GoCache::Local
            )
        );

        // 选中项变化也变。
        let mut sel = Selection::default();
        sel.per_component.insert(
            "gd".into(),
            ComponentSpec {
                mode: Some("static".into()),
                ..Default::default()
            },
        );
        assert_ne!(
            second,
            inputs_digest(
                &[&php, &openssl],
                &sel,
                "host",
                crate::config::GoRuntime::Auto,
                crate::config::GoCache::Local
            )
        );
        assert_ne!(
            inputs_digest(
                &[&php, &openssl],
                &sel,
                "host",
                crate::config::GoRuntime::Auto,
                crate::config::GoCache::Local
            ),
            inputs_digest(
                &[&php, &openssl],
                &sel,
                "oci:sha256:aa",
                crate::config::GoRuntime::Auto,
                crate::config::GoCache::Local
            )
        );
    }

    #[test]
    fn inputs_digest_records_resolved_product_features_for_packages() {
        let mut product = node("product", "nginx", "1.29.8", "aaa");
        product.definition = Some(Box::new(crate::recipe::BuildDefinition::default()));
        product
            .features
            .insert("xcrypt".into(), crate::recipe::Feature::default());
        let empty = inputs_digest(
            &[&product],
            &Selection::default(),
            "host",
            crate::config::GoRuntime::Auto,
            crate::config::GoCache::Local,
        );
        product.selected_features = vec!["xcrypt".into()];
        let selected = inputs_digest(
            &[&product],
            &Selection::default(),
            "host",
            crate::config::GoRuntime::Auto,
            crate::config::GoCache::Local,
        );
        assert_ne!(empty, selected);
    }

    #[test]
    fn inputs_digest_follows_extra_configure() {
        let openssl = node("dep", "openssl", "3.5.9", "bbb");
        let php = node("product", "php", "8.5.12", "aaa");
        let first = inputs_digest(
            &[&php, &openssl],
            &Selection::default(),
            "host",
            crate::config::GoRuntime::Auto,
            crate::config::GoCache::Local,
        );

        let mut extra = php.clone();
        extra.extra_configure = vec!["--disable-zend-signals".into()];
        let second = inputs_digest(
            &[&extra, &openssl],
            &Selection::default(),
            "host",
            crate::config::GoRuntime::Auto,
            crate::config::GoCache::Local,
        );
        assert_ne!(first, second);

        extra
            .extra_configure
            .push("--enable-zend-max-execution-timers".into());
        assert_ne!(
            second,
            inputs_digest(
                &[&extra, &openssl],
                &Selection::default(),
                "host",
                crate::config::GoRuntime::Auto,
                crate::config::GoCache::Local
            )
        );
    }

    #[test]
    fn inputs_digest_records_the_resolved_linker_only() {
        use crate::linker::{Candidate, FlowKind, FlowSpec, Resolved, Source, Strength};

        let php = node("product", "php", "8.5.12", "aaa");
        let digest = |linker: Option<&Resolved>| {
            inputs_digest_with_linker(
                &[&php],
                &Selection::default(),
                "host",
                crate::config::GoRuntime::Auto,
                crate::config::GoCache::Local,
                linker,
                crate::config::DependencyLayout::ProductLocal,
                std::path::Path::new(""),
                &BTreeMap::new(),
                &crate::strip::StripConfig::default(),
                "lto=off\n",
                "",
            )
        };
        let base = digest(None);
        let named = |name: &str| Resolved::Named {
            name: name.to_owned(),
            entry: Default::default(),
            executable: "x".to_owned(),
            flows: BTreeMap::from([(
                FlowKind::Autoconf,
                FlowSpec {
                    rules: vec![crate::linker::Rule {
                        version: crate::linker::VersionReq::Any,
                        method: crate::linker::Method::Env {
                            name: "LDFLAGS".to_owned(),
                            template: "-fuse-ld={linker}".to_owned(),
                        },
                    }],
                },
            )]),
            request: crate::linker::Request {
                strength: Strength::Requirement,
                source: Source::Cli,
                chain: vec![Candidate::Named(name.to_owned())],
            },
            used_fallback: false,
        };
        let bfd = named("bfd");
        let first = digest(Some(&bfd));
        assert_ne!(base, first);
        // 回退到 bfd 和直接选 bfd 指纹相同：只记解析后的名字。
        let fallback = match named("bfd") {
            Resolved::Named {
                name,
                entry,
                executable,
                flows,
                request,
                ..
            } => Resolved::Named {
                name,
                entry,
                executable,
                flows,
                request,
                used_fallback: true,
            },
            _ => unreachable!(),
        };
        assert_eq!(first, digest(Some(&fallback)));
        assert_ne!(first, digest(Some(&named("mold"))));
        // system / 未配置不产生额外的行。
        let system = Resolved::System {
            request: crate::linker::Request {
                strength: Strength::Preference,
                source: Source::Implicit,
                chain: vec![Candidate::System],
            },
        };
        assert_eq!(base, digest(Some(&system)));
    }

    #[test]
    fn marker_roundtrip() {
        let root = std::env::temp_dir().join(format!("phprt-marker-{}", std::process::id()));
        let _ = fs::remove_dir_all(&root);
        assert_eq!(site(&root, "php", "8.5.12"), Site::Absent);

        fs::create_dir_all(tree_path(&root, "php", "8.5.12")).unwrap();
        assert_eq!(site(&root, "php", "8.5.12"), Site::Interrupted);

        let tree = InstalledTree {
            version: "8.5.12".into(),
            target: String::new(),
            product: String::new(),
            series: String::new(),
            tag: String::new(),
            package_name: String::new(),
            scheme: "abc123".into(),
            resolution: "res123".into(),
            inputs: String::new(),
            scheme_cmd: "phprt install php@8.5 'swoole=mode:shared'".into(),
            toolchain: String::new(),
            components: vec![ComponentFacts {
                name: "swoole".into(),
                mode: "shared".into(),
                ini: "etc/conf.d/27-swoole.ini".into(),
                ini_hash: "deadbeef".into(),
                artifacts: vec!["lib/php/extensions/x/swoole.so".into()],
            }],
        };
        write(&root, "php", "8.5.12", &tree).unwrap();
        assert_eq!(site(&root, "php", "8.5.12"), Site::Complete(tree.clone()));
        assert_eq!(
            tree.component("swoole").map(|item| item.ini.as_str()),
            Some("etc/conf.d/27-swoole.ini")
        );
        assert_eq!(
            marker_path(&root, "php", "8.5.12"),
            root.join(".phprt/php-8.5.12/.phprt-installed")
        );
        let _ = fs::remove_dir_all(&root);
    }

    #[test]
    fn unreadable_marker_counts_as_interrupted() {
        let root = std::env::temp_dir().join(format!("phprt-marker-bad-{}", std::process::id()));
        let _ = fs::remove_dir_all(&root);
        let tree = tree_path(&root, "php", "8.5.12");
        fs::create_dir_all(&tree).unwrap();
        fs::write(tree.join(FILE_NAME), "{}").unwrap();
        assert_eq!(site(&root, "php", "8.5.12"), Site::Interrupted);
        let _ = fs::remove_dir_all(&root);
    }

    fn spec(mode: Option<&str>, features: Option<&[&str]>, line: Option<&str>) -> ComponentSpec {
        ComponentSpec {
            mode: mode.map(str::to_owned),
            features: features.map(|list| list.iter().map(|item| item.to_string()).collect()),
            version: line.map(str::to_owned),
            ..ComponentSpec::default()
        }
    }

    fn targets(spec: &str) -> TargetSelection {
        crate::sections::parse_cli(&[spec.to_owned()]).unwrap()
    }

    #[test]
    fn scheme_digest_and_command_include_sapi() {
        let sel = Selection::default();
        let empty = BTreeMap::new();
        let a = BTreeMap::from([(
            "sapi".to_owned(),
            targets("cli,fpm=user:www-data,group:www-data"),
        )]);
        let b = BTreeMap::from([(
            "sapi".to_owned(),
            targets("fpm=group:www-data,user:www-data,cli"),
        )]);
        let none = BTreeMap::new();
        assert_eq!(
            scheme_digest(&sel, &empty, &a, "", &[]),
            scheme_digest(&sel, &empty, &b, "", &[]),
            "sapi / 配置顺序不应改变指纹"
        );
        assert_ne!(
            scheme_digest(&sel, &empty, &a, "", &[]),
            scheme_digest(&sel, &empty, &none, "", &[]),
            "sapi 变化必须改变指纹"
        );
        let command = scheme_command(
            "php",
            "8.5",
            &sel,
            &empty,
            &a,
            "",
            &[],
            &BTreeMap::new(),
            &|_| false,
            &[],
        );
        assert!(
            command.contains("--sapi 'cli,fpm=group:www-data,user:www-data'"),
            "{command}"
        );
        let with_zts = scheme_command(
            "php",
            "8.5",
            &sel,
            &empty,
            &a,
            "zts",
            &[],
            &BTreeMap::new(),
            &|_| false,
            &[],
        );
        assert!(with_zts.contains("--thread-safety zts"), "{with_zts}");
        assert_ne!(
            scheme_digest(&sel, &empty, &a, "nts", &[]),
            scheme_digest(&sel, &empty, &a, "zts", &[]),
            "线程模型变化必须改变指纹"
        );
    }

    #[test]
    fn scheme_command_renders_disabled_dep_feature() {
        let mut sel = Selection::default();
        sel.per_component.insert(
            "gd".into(),
            ComponentSpec {
                deps: BTreeMap::from([("jpeg".into(), vec!["-simd".into()])]),
                ..Default::default()
            },
        );
        let bindings: BTreeMap<String, crate::bind::SlotChoice> = BTreeMap::new();
        let empty_sections: BTreeMap<String, TargetSelection> = BTreeMap::new();
        let command = scheme_command(
            "php",
            "8.6",
            &sel,
            &bindings,
            &empty_sections,
            "",
            &[],
            &BTreeMap::new(),
            &|_| false,
            &[],
        );
        assert!(command.contains("'gd=dep:jpeg[-simd]'"), "{command}");

        let mut enabled = Selection::default();
        enabled.per_component.insert(
            "gd".into(),
            ComponentSpec {
                deps: BTreeMap::from([("jpeg".into(), vec!["simd".into()])]),
                ..Default::default()
            },
        );
        assert_ne!(
            scheme_digest(&sel, &bindings, &empty_sections, "", &[]),
            scheme_digest(&enabled, &bindings, &empty_sections, "", &[]),
            "开/关同一个依赖 feature 必须得到不同指纹"
        );
    }

    #[test]
    fn scheme_command_exports_dep_intents() {
        let mut sel = Selection::default();
        sel.dep_intents.insert(
            "icu".into(),
            crate::recipe::DepIntent {
                source: Some("system".into()),
                variant: Some("static".into()),
                features: vec!["-simd".into()],
                explicit_dirty: false,
            },
        );
        let bindings =
            BTreeMap::from([("openssl".to_string(), crate::bind::SlotChoice::bare("3.5"))]);
        let sections = BTreeMap::new();
        let command = scheme_command(
            "php",
            "8.6",
            &sel,
            &bindings,
            &sections,
            "",
            &[],
            &BTreeMap::new(),
            &|name| name == "openssl" || name == "icu",
            &[],
        );
        assert!(
            command.contains("--dep 'icu=source:system,variant:static,feature:[-simd]'"),
            "{command}"
        );
        // 只有版本线的依赖保留短写法。
        assert!(command.contains("--dep openssl=3.5"), "{command}");

        let mut other = sel.clone();
        other.dep_intents.get_mut("icu").unwrap().source = Some("managed".into());
        assert_ne!(
            scheme_digest(&sel, &bindings, &sections, "", &[]),
            scheme_digest(&other, &bindings, &sections, "", &[]),
            "source 变化必须改变指纹"
        );
    }

    #[test]
    fn scheme_command_exports_configure_arguments() {
        let sel = Selection::default();
        let bindings: BTreeMap<String, crate::bind::SlotChoice> = BTreeMap::new();
        let sections = BTreeMap::new();
        let command = scheme_command(
            "php",
            "8.6",
            &sel,
            &bindings,
            &sections,
            "",
            &[
                "--disable-zend-signals".to_owned(),
                "--with-foo=a b".to_owned(),
            ],
            &BTreeMap::new(),
            &|_| false,
            &[],
        );
        assert!(
            command.contains("--configure=--disable-zend-signals"),
            "{command}"
        );
        assert!(
            command.contains("--configure='--with-foo=a b'"),
            "{command}"
        );
    }

    #[test]
    fn scheme_command_exports_product_inputs() {
        let sel = Selection::default();
        let bindings: BTreeMap<String, crate::bind::SlotChoice> = BTreeMap::new();
        let sections = BTreeMap::new();
        let inputs = BTreeMap::from([("php_path".to_owned(), "/srv/php trees/8.5".to_owned())]);
        let command = scheme_command(
            "frankenphp",
            "1.14",
            &sel,
            &bindings,
            &sections,
            "",
            &[],
            &inputs,
            &|_| false,
            &[],
        );
        assert!(
            command.contains("--php-path='/srv/php trees/8.5'"),
            "{command}"
        );
    }

    #[test]
    fn scheme_digest_follows_user_input_only() {
        let mut sel = Selection::default();
        sel.per_component
            .insert("gd".into(), spec(Some("static"), None, None));
        let empty = BTreeMap::new();
        let sections = BTreeMap::new();
        let base = scheme_digest(&sel, &empty, &sections, "", &[]);

        // 同样的输入必然得到同样的指纹。
        assert_eq!(base, scheme_digest(&sel, &empty, &sections, "", &[]));

        // mode / feature / 版本线 / 绑定 任一变化都会变。
        for changed in [
            spec(Some("shared"), None, None),
            spec(Some("static"), Some(&["jpeg"]), None),
            spec(Some("static"), None, Some("3.5")),
        ] {
            let mut other = Selection::default();
            other.per_component.insert("gd".into(), changed);
            assert_ne!(base, scheme_digest(&other, &empty, &sections, "", &[]));
        }
        let bindings =
            BTreeMap::from([("openssl".to_string(), crate::bind::SlotChoice::bare("3.5"))]);
        assert_ne!(base, scheme_digest(&sel, &bindings, &sections, "", &[]));

        // 依赖转授的书写顺序不影响指纹。
        let mut a = Selection::default();
        let mut one = spec(Some("static"), None, None);
        one.deps
            .insert("libcurl".into(), vec!["ssl".into(), "nghttp2".into()]);
        a.per_component.insert("curl".into(), one);
        let mut b = Selection::default();
        let mut two = spec(Some("static"), None, None);
        two.deps
            .insert("libcurl".into(), vec!["nghttp2".into(), "ssl".into()]);
        b.per_component.insert("curl".into(), two);
        assert_eq!(
            scheme_digest(&a, &empty, &sections, "", &[]),
            scheme_digest(&b, &empty, &sections, "", &[]),
            "依赖 feature 顺序不应改变指纹"
        );
    }

    #[test]
    fn scheme_command_renders_product_features() {
        let sel = Selection::default();
        let empty = BTreeMap::new();
        let sections = BTreeMap::new();
        let render = |features: &[String]| {
            scheme_command(
                "nginx",
                "1.31",
                &sel,
                &empty,
                &sections,
                "",
                &[],
                &BTreeMap::new(),
                &|_| false,
                features,
            )
        };

        assert!(render(&["xcrypt".to_owned()]).contains("--feature xcrypt"));
        // 只有负项时值以 - 开头，必须用 = 形式。
        assert!(render(&["-xcrypt".to_owned()]).contains("--feature=-xcrypt"));
        // 正项在前、负项在后。
        assert!(
            render(&["-router".to_owned(), "xcrypt".to_owned()])
                .contains("--feature 'xcrypt,-router'")
        );
    }

    #[test]
    fn scoped_scheme_keeps_same_named_component_and_dep() {
        let mut sel = Selection::default();
        sel.per_component
            .insert("lz4".into(), spec(None, None, None));
        let sections = BTreeMap::new();
        let inputs = BTreeMap::new();
        let component_bindings =
            BTreeMap::from([("lz4".to_owned(), crate::bind::SlotChoice::bare("0.8"))]);
        let dep_bindings =
            BTreeMap::from([("lz4".to_owned(), crate::bind::SlotChoice::bare("1.10"))]);
        let command = scheme_command_scoped(
            "php",
            "8.5",
            &sel,
            &component_bindings,
            &dep_bindings,
            &sections,
            "",
            &[],
            &inputs,
            &[],
        );
        assert!(command.contains("lz4=version:0.8"), "{command}");
        assert!(command.contains("--dep lz4=1.10"), "{command}");

        let digest =
            scheme_digest_scoped(&sel, &component_bindings, &dep_bindings, &sections, "", &[]);
        let changed_component =
            BTreeMap::from([("lz4".to_owned(), crate::bind::SlotChoice::bare("0.8.1"))]);
        assert_ne!(
            digest,
            scheme_digest_scoped(&sel, &changed_component, &dep_bindings, &sections, "", &[])
        );
        let changed_dep =
            BTreeMap::from([("lz4".to_owned(), crate::bind::SlotChoice::bare("1.10.1"))]);
        assert_ne!(
            digest,
            scheme_digest_scoped(&sel, &component_bindings, &changed_dep, &sections, "", &[])
        );

        let exact_components = BTreeMap::from([("lz4".to_owned(), "0.8.2".to_owned())]);
        let exact_deps = BTreeMap::from([("lz4".to_owned(), "1.10.0".to_owned())]);
        let locked = scheme_command_locked_scoped(
            "php",
            "8.5",
            "8.5.14",
            &sel,
            &component_bindings,
            &dep_bindings,
            &sections,
            "",
            &[],
            &inputs,
            &exact_components,
            &exact_deps,
            &[],
        );
        assert!(locked.contains("lz4=version:0.8.2"), "{locked}");
        assert!(locked.contains("--dep lz4=1.10.0"), "{locked}");
        assert!(locked.contains("php@8.5.14"), "{locked}");
    }

    #[test]
    fn scheme_digest_includes_product_features() {
        let sel = Selection::default();
        let empty = BTreeMap::new();
        let sections = BTreeMap::new();
        let base = scheme_digest(&sel, &empty, &sections, "", &[]);
        assert_ne!(
            base,
            scheme_digest(&sel, &empty, &sections, "", &["xcrypt".to_owned()])
        );
    }
}
