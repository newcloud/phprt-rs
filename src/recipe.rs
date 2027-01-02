use std::collections::{BTreeMap, BTreeSet};
use std::fs;
use std::path::{Path, PathBuf};

use anyhow::{Context, Result, anyhow, bail};
use serde::{Deserialize, Serialize};
use starlark::environment::{Globals, Module};
use starlark::eval::Evaluator;
use starlark::syntax::{AstModule, Dialect};

use crate::bind::Bindings;
use crate::catalog::Catalog;
use crate::platform::{PlatformContext, PlatformDecl, Scope, platform_false};
use crate::spec::{self, SpecValue};

/// 三层目标：产品、组件、依赖库。
#[derive(Debug, Clone, Copy, Default, PartialEq, Eq, PartialOrd, Ord, Serialize, Deserialize)]
#[serde(rename_all = "lowercase")]
pub enum Kind {
    #[default]
    Dep,
    Component,
    Product,
    Tool,
}

impl Kind {
    pub fn as_str(self) -> &'static str {
        match self {
            Kind::Dep => "dep",
            Kind::Component => "component",
            Kind::Product => "product",
            Kind::Tool => "tool",
        }
    }
}

/// 挂载策略：fold 只把参数/源码交给产品，standalone 在产品之后单独构建。
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Strategy {
    Fold,
    Standalone,
}

/// 依赖来源：谁来提供这个库。
#[derive(
    Debug, Clone, Copy, Default, PartialEq, Eq, PartialOrd, Ord, Hash, Serialize, Deserialize,
)]
#[serde(rename_all = "lowercase")]
pub enum DepSource {
    /// phprt 独立构建，进共享 opt，可复用。
    #[default]
    Managed,
    /// 产品源码自带，不生成独立构建任务。
    Bundled,
    /// 宿主提供，不构建。
    System,
}

impl DepSource {
    pub fn parse(text: &str) -> Option<Self> {
        match text {
            "managed" => Some(DepSource::Managed),
            "bundled" => Some(DepSource::Bundled),
            "system" => Some(DepSource::System),
            _ => None,
        }
    }

    pub fn as_str(self) -> &'static str {
        match self {
            DepSource::Managed => "managed",
            DepSource::Bundled => "bundled",
            DepSource::System => "system",
        }
    }
}

impl std::fmt::Display for DepSource {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.write_str(self.as_str())
    }
}

/// 消费边：裸字符串是只有 managed 的旧写法。
///
/// `need(...)` 在消费方声明这个槽能接受的来源和每个来源对应的 configure 参数。
/// dep recipe 不声明来源；来源能力属于使用它的产品 / 组件。
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(untagged)]
pub enum Need {
    Slot(String),
    Spec(NeedSpec),
}

/// `need(名字, sources = [...], configure = {来源: [参数]})`。
///
/// 规范化后的 Need 条目使用 `slot`；反序列化时兼容旧字段名 `name`。
/// `sources` 非空且不重复；`configure` 省略时等价于每个来源都贡献空数组。
#[derive(Debug, Clone, Default, PartialEq, Eq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct NeedSpec {
    #[serde(alias = "name")]
    pub slot: String,
    #[serde(default)]
    pub sources: Vec<String>,
    /// 来源 -> 追加到消费方 configure 的参数。
    #[serde(default)]
    pub configure: BTreeMap<String, Vec<String>>,
}

impl Need {
    pub fn name(&self) -> &str {
        self.slot()
    }

    pub fn slot(&self) -> &str {
        match self {
            Need::Slot(name) => name,
            Need::Spec(spec) => &spec.slot,
        }
    }

    pub fn spec(&self) -> Option<&NeedSpec> {
        match self {
            Need::Slot(_) => None,
            Need::Spec(spec) => Some(spec),
        }
    }

    /// 规范化后的允许来源集合。裸字符串等价于只有 managed。
    pub fn source_set(&self) -> BTreeSet<DepSource> {
        match self {
            Need::Slot(_) => BTreeSet::from([DepSource::Managed]),
            Need::Spec(spec) => spec
                .sources
                .iter()
                .filter_map(|item| DepSource::parse(item))
                .collect(),
        }
    }

    /// 规范化后的来源 -> configure 参数映射；省略 configure 时每个来源都是空数组。
    pub fn configure_map(&self) -> BTreeMap<DepSource, Vec<String>> {
        let mut out = BTreeMap::new();
        match self {
            Need::Slot(_) => {
                out.insert(DepSource::Managed, Vec::new());
            }
            Need::Spec(spec) => {
                for source in self.source_set() {
                    out.insert(
                        source,
                        spec.configure
                            .get(source.as_str())
                            .cloned()
                            .unwrap_or_default(),
                    );
                }
            }
        }
        out
    }

    /// 指定来源分支的 configure 参数；未声明的来源返回空数组。
    pub fn configure_for(&self, source: DepSource) -> Vec<String> {
        self.configure_map().remove(&source).unwrap_or_default()
    }
}

impl From<String> for Need {
    fn from(name: String) -> Self {
        Need::Slot(name)
    }
}

impl From<&str> for Need {
    fn from(name: &str) -> Self {
        Need::Slot(name.to_owned())
    }
}

impl std::fmt::Display for Need {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.write_str(self.name())
    }
}

impl std::ops::Deref for Need {
    type Target = str;

    fn deref(&self) -> &str {
        self.name()
    }
}

impl PartialEq<str> for Need {
    fn eq(&self, other: &str) -> bool {
        self.name() == other
    }
}

impl PartialEq<&str> for Need {
    fn eq(&self, other: &&str) -> bool {
        self.name() == *other
    }
}

impl PartialEq<String> for Need {
    fn eq(&self, other: &String) -> bool {
        self.name() == other
    }
}

/// 一条生效的 Need 在最终来源下对消费方的参数贡献。
///
/// 保留 owner（base / feature 名）和 slot，避免多条 Need 指向同一槽时被压平成
/// 无归属的参数列表。
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct NeedContribution {
    pub slot: String,
    pub owner: String,
    pub source: DepSource,
    pub arguments: Vec<String>,
}

#[derive(Debug, Clone, Default, Serialize, Deserialize)]
pub struct Feature {
    /// 仅选中该 Feature 时额外增加的依赖需求，与顶层 `needs` 使用同一 Need 结构。
    #[serde(default)]
    pub needs: Vec<Need>,
    /// 仅选中该 Feature 时额外引入的 PHP 组件目标（`component("名字")`）。
    ///
    /// 与 `needs` 分开存储：`needs` 只表示 dep 槽，组件目标不参与 dep 绑定、
    /// 来源解析和 `dep_configure`。
    #[serde(default)]
    pub component_needs: Vec<String>,
    #[serde(default)]
    pub configure: Vec<String>,
    /// 可组合的 configure 选项：选项名 -> 参数值列表。同一个选项的多个值合并成一条
    /// 参数，避免单值选项（如 nginx 的 `--with-ld-opt`）被后者覆盖。只用于产品 feature。
    #[serde(default)]
    pub configure_options: BTreeMap<String, Vec<String>>,
    /// feature 未启用时应用的参数（关闭上游自动探测或上游默认 ON 的选项）。
    #[serde(default)]
    pub disable: Vec<String>,
    /// 选中该 feature 后追加的构建 / 安装命令，在基础 Flow 之后、变体清理之前执行。
    /// 只用于 dep feature。
    #[serde(default)]
    pub make: Vec<String>,
    /// 选中该 feature 时额外要求的宿主机工具 / 具名检查。只用于产品 feature。
    #[serde(default)]
    pub tools: Vec<ToolSpec>,
    /// feature 的可用条件；dep feature 只允许 commands / platform。
    #[serde(default)]
    pub requires: Requires,
    /// 选中后并入产品产物的安装树相对路径；支持 `{name}`。只用于产品 feature。
    #[serde(default)]
    pub artifacts: Vec<String>,
    /// 选中后执行的安装后验证命令；每条是一个完整 shell 命令，支持 `{tree}`。
    /// 只用于产品 feature。
    #[serde(default)]
    pub verify: Vec<String>,
    /// 展示在 `show` 的说明；不参与构建。Product / Component / Dep feature 都可写。
    #[serde(default)]
    pub desc: String,
}

/// feature 的可用条件：允许的产品系列、允许的依赖线、宿主机命令、原生平台。
#[derive(Debug, Clone, Default, Serialize, Deserialize)]
pub struct Requires {
    #[serde(default)]
    pub product: Vec<String>,
    #[serde(default)]
    pub dep: BTreeMap<String, Vec<String>>,
    /// 需要出现在 PATH 里的宿主机命令，如 `nasm`。
    #[serde(default)]
    pub commands: Vec<String>,
    /// 原生平台条件，如 `cfg(target_arch = "x86_64")`；只用 Recipe 作用域的键。
    #[serde(default)]
    pub platform: Option<String>,
    /// 需要的父产品线程模型（如 `zts`）；只用于 component feature。
    #[serde(default)]
    pub thread_safety: Option<String>,
}

/// 产品的一种组件挂载方式。
#[derive(Debug, Clone, Default, Serialize, Deserialize)]
pub struct ProfileMode {
    /// `fold` 或 `standalone`。
    #[serde(default)]
    pub strategy: String,
    /// standalone 的步骤模板；支持 `{flags}` / `{name}` / `{product}` / `{build}`。
    #[serde(default)]
    pub steps: Vec<String>,
    /// standalone / fold 追加到产品的产物模式；支持 `{name}`。
    #[serde(default)]
    pub artifacts: Vec<String>,
    /// fold 追加到产品 configure 的参数模板；支持 `{component_source}` / `{name}`。
    #[serde(default)]
    pub configure: Vec<String>,
}

/// 产品安装树的运行时整理规则。
#[derive(Debug, Clone, Default, Serialize, Deserialize)]
pub struct Runtime {
    /// 依赖库的统一运行目录，相对安装树；空表示不做运行库收集。
    #[serde(default)]
    pub lib_dir: String,
    /// 安装树内的 rpath 规则：相对路径 glob -> rpath。
    #[serde(default)]
    pub rpath: BTreeMap<String, String>,
    /// 由产品自己装进产品树目录、不由 phprt 复制或写 rpath 的依赖槽。
    #[serde(default)]
    pub self_managed: Vec<String>,
}

impl ProfileMode {
    pub fn strategy_kind(&self) -> Result<Strategy> {
        match self.strategy.as_str() {
            "fold" => Ok(Strategy::Fold),
            "standalone" => Ok(Strategy::Standalone),
            other => bail!("strategy={other} 不合法，只能是 fold 或 standalone"),
        }
    }
}

impl Strategy {
    pub fn as_str(self) -> &'static str {
        match self {
            Strategy::Fold => "fold",
            Strategy::Standalone => "standalone",
        }
    }
}

/// 组件登记文件的备份规则，来自产品 profile 的 `backup(relative_dir, name)`。
#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct BackupPolicy {
    /// 相对工具目录（默认 `.phprt`，构建后的安装树所在），如 `backup`。
    pub relative_dir: String,
    /// 文件名模板，支持 `{timestamp}` / `{component}` / `{mode}`。
    pub name: String,
}

impl BackupPolicy {
    fn validate(&self, at: &str) -> Result<()> {
        if self.relative_dir.is_empty() {
            bail!("{at}: profile.backup.relative_dir 不能为空");
        }
        check_relative(&self.relative_dir, "profile.backup.relative_dir")?;
        if self.name.is_empty() {
            bail!("{at}: profile.backup.name 不能为空");
        }
        if self.name.contains('/') || self.name.contains('\\') {
            bail!("{at}: profile.backup.name 不能带路径分隔符");
        }
        if !self.name.contains("{component}") {
            bail!("{at}: profile.backup.name 必须包含 {{component}}");
        }
        let mut rest = self.name.as_str();
        while let Some(start) = rest.find('{') {
            let Some(end) = rest[start..].find('}').map(|i| i + start) else {
                bail!("{at}: profile.backup.name 里的占位符没有闭合");
            };
            let key = &rest[start + 1..end];
            if !matches!(key, "timestamp" | "component" | "mode") {
                bail!("{at}: profile.backup.name 里的占位符 {{{key}}} 不支持");
            }
            rest = &rest[end + 1..];
        }
        Ok(())
    }
}

/// 产品运行镜像声明，来自产品 profile 的 `image(...)`。
#[derive(Debug, Clone, Default, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct ImageSpec {
    /// exec 数组；支持 `{tree}`。
    #[serde(default)]
    pub entrypoint: Vec<String>,
    /// 运行时环境变量；支持 `{tree}`。
    #[serde(default)]
    pub env: BTreeMap<String, String>,
    /// 工作目录；空表示不设置。
    #[serde(default)]
    pub workdir: String,
    /// `宿主:容器` 端口映射，或只写容器端口。
    #[serde(default)]
    pub ports: Vec<String>,
    /// 镜像内路径 -> 产品目录下的文件名；只作用于镜像。
    #[serde(default)]
    pub config: BTreeMap<String, String>,
}

/// 产品 profile：组件挂载协议、运行时整理、验证和入口。
#[derive(Debug, Clone, Default, Serialize, Deserialize)]
pub struct Profile {
    #[serde(default)]
    pub modes: BTreeMap<String, ProfileMode>,
    /// 产品构建总是需要的宿主机工具。
    #[serde(default)]
    pub tools: Vec<ToolSpec>,
    /// 安装后动作，按顺序执行。
    #[serde(default)]
    pub post_install: Vec<Action>,
    /// 组件来源 -> 默认挂载方式，如 `{ bundled = "static", external = "shared" }`。
    #[serde(default)]
    pub defaults: BTreeMap<String, String>,
    /// bundled 组件在产品源码树里的默认相对路径模板，如 `ext/{name}`。
    #[serde(default)]
    pub bundled_path: String,
    #[serde(default)]
    pub runtime: Runtime,
    /// 挂载方式 -> 登记动作名；由 post_install 的 write_component_ini 消费。
    #[serde(default)]
    pub register: BTreeMap<String, String>,
    /// 组件登记文件的备份规则；不写就不备份。
    #[serde(default)]
    pub backup: Option<BackupPolicy>,
    #[serde(default)]
    pub verify: Vec<String>,
    #[serde(default)]
    pub verify_modules: String,
    /// 入口名模板，如 `myphp-{series}`；空表示不生成入口。
    #[serde(default)]
    pub entry: String,
    /// 入口模板文件，相对产品 recipe 目录，如 `entry.sh`。
    #[serde(default)]
    pub entry_template: String,
    #[serde(default)]
    pub env: BTreeMap<String, String>,
    /// 选项来源：`php-config-m4` / `configure-help` / `none`。
    #[serde(default)]
    pub audit: String,
    /// 从安装树产出最小 OCI 运行镜像的声明；不写就不支持 `build`。
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub image: Option<ImageSpec>,
}

/// 工具的一个具名检查：命令存在且版本满足后再执行，退出码 0 通过。
#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct FeatureCheck {
    /// 检查命令的参数（不带命令本身），如 `["-MFindBin", "-e1"]`。
    pub run: Vec<String>,
    /// 检查失败时怎么处理。
    pub on_fail: CheckFail,
}

/// 检查失败的处理方式；`need_packages` 进统一安装提示，`error_msg` 直接报错。
#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(tag = "kind", rename_all = "snake_case")]
pub enum CheckFail {
    /// 这些命令键需要装包；Rust 侧走 [package_maps.*] 合并成一条安装命令。
    NeedPackages {
        names: Vec<String>,
        /// 给人看的说明，写在装包提示后面；空表示不写。
        #[serde(default)]
        reason: String,
    },
    /// 装包解决不了，直接打印这段文字。
    ErrorMsg { text: String },
}

/// 一个宿主机工具要求：字符串缩写只检查存在，带 min / max 时检查版本区间，
/// `feature_checks` 是要在这条命令上执行的具名检查（定义在工具 recipe 里）。
#[derive(Debug, Clone, Serialize)]
pub struct ToolSpec {
    pub name: String,
    #[serde(default)]
    pub min: String,
    #[serde(default)]
    pub max: String,
    #[serde(default = "default_probe")]
    pub probe: Vec<String>,
    #[serde(default)]
    pub feature_checks: Vec<String>,
    /// 要求工具带的 feature（tool recipe 的 `features`）。recipe 不写，只由 phprt 推导
    /// （如 meson 节点走 wrapper 时要 `keep_rpath`）；非空时宿主工具不满足。
    #[serde(skip)]
    pub features: Vec<String>,
}

fn default_probe() -> Vec<String> {
    vec!["--version".to_owned()]
}

impl<'de> Deserialize<'de> for ToolSpec {
    fn deserialize<D>(deserializer: D) -> std::result::Result<Self, D::Error>
    where
        D: serde::Deserializer<'de>,
    {
        #[derive(Deserialize)]
        #[serde(untagged)]
        enum Raw {
            Name(String),
            Spec {
                name: String,
                #[serde(default)]
                min: String,
                #[serde(default)]
                max: String,
                #[serde(default = "default_probe")]
                probe: Vec<String>,
                #[serde(default)]
                feature_checks: Vec<String>,
            },
        }
        match Raw::deserialize(deserializer)? {
            Raw::Name(name) => Ok(Self {
                name,
                min: String::new(),
                max: String::new(),
                probe: default_probe(),
                feature_checks: Vec::new(),
                features: Vec::new(),
            }),
            Raw::Spec {
                name,
                min,
                max,
                probe,
                feature_checks,
            } => Ok(Self {
                name,
                min,
                max,
                probe,
                feature_checks,
                features: Vec::new(),
            }),
        }
    }
}

/// 产品的编译器版本档位。
#[derive(Debug, Clone, Default, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct Toolchain {
    #[serde(default)]
    pub gcc: Vec<ToolchainRange>,
    #[serde(default)]
    pub gxx: Vec<ToolchainRange>,
    /// Clang 族档位：C 与 C++ 共用一个版本，可同时写 cflags / cxxflags。
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub clang: Vec<ToolchainRange>,
}

/// 节点与某编译器族（可限定版本区间）不兼容的声明；只参与校验，不切换编译器。
#[derive(Debug, Clone, Default, Serialize, Deserialize, PartialEq, Eq)]
#[serde(deny_unknown_fields)]
pub struct CompilerConflict {
    pub family: String,
    #[serde(default)]
    pub min: String,
    #[serde(default)]
    pub max: String,
    pub reason: String,
}

impl CompilerConflict {
    /// 版本区间文字；空区间表示该族所有版本。
    pub fn describe(&self) -> String {
        match (self.min.is_empty(), self.max.is_empty()) {
            (true, true) => self.family.clone(),
            (false, true) => format!("{} >= {}", self.family, self.min),
            (true, false) => format!("{} <= {}", self.family, self.max),
            (false, false) => format!("{} >= {} <= {}", self.family, self.min, self.max),
        }
    }

    /// 该声明是否命中给定族和版本。
    pub fn matches(&self, family: &str, version: &str) -> bool {
        self.family == family && crate::version::in_range(version, &self.min, &self.max)
    }
}

fn validate_compiler_conflicts(conflicts: &[CompilerConflict], at: &str) -> Result<()> {
    for item in conflicts {
        if item.family.trim().is_empty() {
            bail!("{at}: compiler_conflict 的 family 不能为空");
        }
        for (field, value) in [("min", &item.min), ("max", &item.max)] {
            if !value.is_empty() && !is_version_text(value) {
                bail!(
                    "{at}: compiler_conflict({}) 的 {field}={value} 不是数字点分版本",
                    item.family
                );
            }
        }
        if item.reason.trim().is_empty() {
            bail!("{at}: compiler_conflict({}) 必须写 reason", item.family);
        }
    }
    Ok(())
}

/// 一个编译器档位：版本区间 + 该档追加的编译参数。
#[derive(Debug, Clone, Default, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct ToolchainRange {
    #[serde(default)]
    pub min: String,
    #[serde(default)]
    pub max: String,
    #[serde(default)]
    pub cflags: String,
    #[serde(default)]
    pub cxxflags: String,
}

impl Toolchain {
    /// Dep / Tool 的声明只做存在性和版本检查，不选档、不产生 flags。
    fn validate_check_only(&self, at: &str, node: &str) -> Result<()> {
        self.validate(at)?;
        for range in self.gcc.iter().chain(&self.gxx).chain(&self.clang) {
            if !range.cflags.trim().is_empty() || !range.cxxflags.trim().is_empty() {
                bail!("{at}: {node} 的 toolchain 只能写版本范围，不能写 cflags / cxxflags");
            }
        }
        Ok(())
    }

    fn validate(&self, at: &str) -> Result<()> {
        if self.gcc.is_empty() && self.gxx.is_empty() && self.clang.is_empty() {
            bail!("{at}: toolchain 至少要声明 gcc、gxx 或 clang 中的一项");
        }
        validate_ranges(&self.gcc, "gcc", "cflags", at)?;
        validate_ranges(&self.gxx, "gxx", "cxxflags", at)?;
        validate_ranges(&self.clang, "clang", "", at)?;
        Ok(())
    }
}

fn validate_ranges(
    ranges: &[ToolchainRange],
    item: &str,
    flag_field: &str,
    at: &str,
) -> Result<()> {
    let other = if flag_field == "cflags" {
        "cxxflags"
    } else {
        "cflags"
    };
    for range in ranges {
        for (field, value) in [("min", &range.min), ("max", &range.max)] {
            if !value.is_empty() && !is_version_text(value) {
                bail!("{at}: toolchain.{item} 的 {field}={value} 不是数字点分版本");
            }
        }
        if range.min.is_empty() && range.max.is_empty() {
            bail!("{at}: toolchain.{item} 的档位必须有 min 或 max");
        }
        let wrong = if flag_field.is_empty() {
            ""
        } else if flag_field == "cflags" {
            &range.cxxflags
        } else {
            &range.cflags
        };
        if !wrong.trim().is_empty() {
            bail!("{at}: toolchain.{item} 的档位只能写 {flag_field}，不能写 {other}");
        }
    }
    // 同一项里的档位不能重叠，保证“选了哪一档”是确定的。
    for (index, left) in ranges.iter().enumerate() {
        for right in &ranges[index + 1..] {
            if crate::version::ranges_overlap(
                (left.min.as_str(), left.max.as_str()),
                (right.min.as_str(), right.max.as_str()),
            ) {
                bail!(
                    "{at}: toolchain.{item} 的档位重叠：[{}, {}] 与 [{}, {}]",
                    display_bound(&left.min, "-∞"),
                    display_bound(&left.max, "+∞"),
                    display_bound(&right.min, "-∞"),
                    display_bound(&right.max, "+∞")
                );
            }
        }
    }
    Ok(())
}

fn display_bound(value: &str, empty: &str) -> String {
    if value.is_empty() {
        empty.to_owned()
    } else {
        value.to_owned()
    }
}

pub(crate) fn is_version_text(value: &str) -> bool {
    !value.is_empty()
        && value
            .split('.')
            .all(|part| !part.is_empty() && part.chars().all(|c| c.is_ascii_digit()))
}

/// 安装后动作；只允许固定原语，不执行任意 shell。
#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(tag = "kind", rename_all = "kebab-case")]
pub enum Action {
    EnsureDir {
        path: String,
    },
    WriteFile {
        path: String,
        content: String,
        #[serde(default)]
        if_missing: bool,
    },
    CopyCaBundle {
        to: String,
        candidates: Vec<String>,
    },
    WriteComponentIni {
        dir: String,
        register: String,
    },
}

impl Action {
    fn validate(&self) -> Result<()> {
        match self {
            Action::EnsureDir { path } => check_relative(path, "ensure-dir.path"),
            Action::WriteFile { path, .. } => check_relative(path, "write-file.path"),
            Action::CopyCaBundle { to, candidates } => {
                check_relative(to, "copy-ca-bundle.to")?;
                if candidates.is_empty() {
                    bail!("copy-ca-bundle.candidates 不能为空");
                }
                for candidate in candidates {
                    if candidate.is_empty() {
                        bail!("copy-ca-bundle.candidates 里有空路径");
                    }
                }
                Ok(())
            }
            Action::WriteComponentIni { dir, register } => {
                check_relative(dir, "write-component-ini.dir")?;
                if register.is_empty() {
                    bail!("write-component-ini.register 不能为空");
                }
                Ok(())
            }
        }
    }
}

pub(crate) fn check_relative(path: &str, field: &str) -> Result<()> {
    if path.is_empty() {
        bail!("{field} 不能为空");
    }
    let path = Path::new(path);
    if path.is_absolute()
        || path
            .components()
            .any(|part| !matches!(part, std::path::Component::Normal(_)))
    {
        bail!("{field}={} 必须是安装树内的相对路径", path.display());
    }
    Ok(())
}

/// 编译器归 toolchain，永远不会从 Tool catalog 下载或构建。
pub(crate) fn is_compiler_name(name: &str) -> bool {
    matches!(name, "gcc" | "g++" | "gxx" | "cc" | "c++")
}

/// `configure` 里是否用普通参数声明了同一个选项：`--opt` 或 `--opt=value`。
///
/// 只按选项名精确匹配，`--with-ld-opt-extra` 之类不算 `--with-ld-opt`。
fn configure_has_option(configure: &[String], key: &str) -> bool {
    configure.iter().any(|arg| {
        arg == key
            || arg
                .strip_prefix(key)
                .is_some_and(|rest| rest.starts_with('='))
    })
}

/// 从 `-D名字=值` / `--opt=值` 取出选项名；没有 `=` 时整串就是选项名。
fn configure_option_key(arg: &str) -> &str {
    arg.split_once('=').map_or(arg, |(key, _)| key)
}

/// `configure_options` 的声明检查：键是选项名，每个值恰好一个参数。
///
/// 同一个选项不允许既出现在 `configure` 又出现在 `configure_options` 里，
/// 否则最终仍会产生两条同名参数（单值选项会被后者覆盖）。
fn validate_configure_options(
    at: &str,
    what: &str,
    configure: &[String],
    options: &BTreeMap<String, Vec<String>>,
) -> Result<()> {
    for (key, values) in options {
        if !key.starts_with('-') || key.contains(char::is_whitespace) || key.contains('=') {
            bail!(
                "{at}: {what} 的 configure_options 键 {key} 必须是不带值的选项名\
                 （如 --with-ld-opt）"
            );
        }
        if values.is_empty() {
            bail!("{at}: {what} 的 configure_options[{key}] 不能为空");
        }
        for value in values {
            let mut parts = value.split_whitespace();
            if parts.next().is_none() || parts.next().is_some() {
                bail!(
                    "{at}: {what} 的 configure_options[{key}] 里的值 {value:?} \
                     必须恰好是一个参数；多个值请分开写"
                );
            }
        }
        if configure_has_option(configure, key) {
            bail!("{at}: {what} 的 configure 和 configure_options 都声明了 {key}");
        }
    }
    Ok(())
}

/// 校验 `needs` 里的消费边声明。
///
/// 裸字符串保持 managed-only 语义；`need()` 必须写非空且不重复的 `sources`。
/// `configure` 可以省略（规范化后每个来源贡献空数组）；显式写出时必须完整且
/// 只覆盖 `sources`，允许空数组分支。非 managed 分支不能出现 `{dep:...}`。
fn validate_runtime_ignore(
    map: &BTreeMap<String, String>,
    at: &str,
    role_name: &str,
) -> Result<()> {
    for (soname, reason) in map {
        if soname.trim().is_empty() || soname.contains('/') {
            bail!(
                "{at}: {role_name} 的 runtime_ignore key {soname:?} 必须是 SONAME（不能为空或含 /）"
            );
        }
        if reason.trim().is_empty() {
            bail!("{at}: {role_name} 的 runtime_ignore[{soname}] 需要写理由");
        }
    }
    Ok(())
}

fn validate_component_needs(needs: &[String], at: &str) -> Result<()> {
    let mut seen = BTreeSet::new();
    for name in needs {
        let name = name.trim();
        if name.is_empty() {
            bail!("{at}: component_needs 里有空名字");
        }
        if name.contains(char::is_whitespace) {
            bail!("{at}: component_needs 里的 {name:?} 不能包含空白");
        }
        if !seen.insert(name) {
            bail!("{at}: component_needs 重复声明了 {name}");
        }
    }
    Ok(())
}

fn validate_needs(needs: &[Need], at: &str) -> Result<()> {
    let mut seen = BTreeSet::new();
    for need in needs {
        let name = need.slot();
        if name.is_empty() {
            bail!("{at}: needs 里有空名字");
        }
        if !seen.insert(name) {
            bail!("{at}: needs 重复声明了 {name}");
        }
        let Some(spec) = need.spec() else {
            continue;
        };
        if spec.sources.is_empty() {
            bail!("{at}: need({name}) 必须声明 sources");
        }
        let mut sources = BTreeSet::new();
        for source in &spec.sources {
            if DepSource::parse(source).is_none() {
                bail!(
                    "{at}: need({name}) 的 sources 里 {source} 不合法，\
                     只能是 managed / bundled / system"
                );
            }
            if !sources.insert(source.as_str()) {
                bail!("{at}: need({name}) 的 sources 重复声明了 {source}");
            }
        }
        for (source, args) in &spec.configure {
            if !sources.contains(source.as_str()) {
                bail!("{at}: need({name}) 的 configure 里 {source} 不在 sources 里");
            }
            for arg in args {
                if arg.is_empty() {
                    bail!("{at}: need({name}) 的 configure.{source} 里有空参数");
                }
                if source != "managed" && arg.contains("{dep:") {
                    bail!(
                        "{at}: need({name}) 的 configure.{source} 不能包含 {{dep:...}}；\
                         只有 managed 才有依赖前缀"
                    );
                }
            }
        }
        for source in &spec.sources {
            if !spec.configure.is_empty() && !spec.configure.contains_key(source) {
                bail!("{at}: need({name}) 缺少 configure.{source}");
            }
        }
    }
    Ok(())
}

/// `tools` 声明的通用校验；`install_tools` 也复用。
pub(crate) fn validate_tool_specs(tools: &[ToolSpec], at: &str) -> Result<()> {
    validate_tools(tools, at)
}

fn validate_tools(tools: &[ToolSpec], at: &str) -> Result<()> {
    for tool in tools {
        if tool.name.is_empty() {
            bail!("{at}: tools 里有空名字");
        }
        if is_compiler_name(&tool.name) {
            bail!(
                "{at}: tools 里不能写编译器 {}；编译器属于 toolchain，由产品 recipe 的 \
                 toolchain(...) 声明，只探测当前环境、不下载不安装",
                tool.name
            );
        }
        for (field, value) in [("min", &tool.min), ("max", &tool.max)] {
            if value.is_empty() {
                continue;
            }
            if tool.probe.is_empty() {
                bail!("{at}: tool {} 设置了 {field}，但 probe 为空", tool.name);
            }
            if !is_version_text(value) {
                bail!(
                    "{at}: tool {} 的 {field}={} 不是数字点分版本",
                    tool.name,
                    value
                );
            }
        }
        if !tool.min.is_empty()
            && !tool.max.is_empty()
            && crate::version::compare_to_bound(&tool.min, &tool.max) == std::cmp::Ordering::Greater
        {
            bail!(
                "{at}: tool {} 的 min={} 大于 max={}",
                tool.name,
                tool.min,
                tool.max
            );
        }
        for arg in &tool.probe {
            if arg.is_empty() {
                bail!("{at}: tool {} 的 probe 里有空参数", tool.name);
            }
        }
    }
    Ok(())
}

impl ImageSpec {
    fn validate(&self, at: &str) -> Result<()> {
        if self.entrypoint.is_empty() || self.entrypoint[0].trim().is_empty() {
            bail!("{at}: image.entrypoint 不能为空");
        }
        for arg in &self.entrypoint {
            if arg.is_empty() {
                bail!("{at}: image.entrypoint 里有空参数");
            }
        }
        for key in self.env.keys() {
            if key.trim().is_empty() || key.contains('=') {
                bail!("{at}: image.env 的变量名 {key:?} 不合法");
            }
        }
        if !self.workdir.is_empty() && !self.workdir.starts_with('/') {
            bail!("{at}: image.workdir={} 必须是绝对路径", self.workdir);
        }
        for port in &self.ports {
            validate_image_port(port).with_context(|| format!("{at}: image.ports"))?;
        }
        for (dest, source) in &self.config {
            check_relative(dest, "image.config 的目标路径")?;
            if source.is_empty()
                || Path::new(source).is_absolute()
                || Path::new(source)
                    .components()
                    .any(|part| !matches!(part, std::path::Component::Normal(_)))
            {
                bail!("{at}: image.config[{dest}]={source} 必须是产品目录下的文件名");
            }
        }
        Ok(())
    }
}

fn validate_image_port(port: &str) -> Result<()> {
    let parts: Vec<&str> = port.split(':').collect();
    if parts.is_empty() || parts.len() > 2 || parts.iter().any(|part| part.is_empty()) {
        bail!("端口 {port:?} 必须是 容器端口 或 宿主端口:容器端口");
    }
    for part in parts {
        let number: u16 = part
            .parse()
            .with_context(|| format!("端口 {port:?} 的 {part:?} 不是数字"))?;
        if number == 0 {
            bail!("端口 {port:?} 不能是 0");
        }
    }
    Ok(())
}

impl Profile {
    /// 某个登记动作写 ini 的目录，来自 post_install 的 write_component_ini。
    pub fn register_dir(&self, register: &str) -> Option<&str> {
        self.post_install.iter().find_map(|action| match action {
            Action::WriteComponentIni { dir, register: reg } if reg == register => {
                Some(dir.as_str())
            }
            _ => None,
        })
    }

    /// 组件 / 依赖不允许带任何产品 profile 内容。
    fn is_empty(&self) -> bool {
        self.modes.is_empty()
            && self.defaults.is_empty()
            && self.bundled_path.is_empty()
            && self.runtime.lib_dir.is_empty()
            && self.runtime.rpath.is_empty()
            && self.runtime.self_managed.is_empty()
            && self.register.is_empty()
            && self.backup.is_none()
            && self.tools.is_empty()
            && self.post_install.is_empty()
            && self.verify.is_empty()
            && self.verify_modules.is_empty()
            && self.entry.is_empty()
            && self.entry_template.is_empty()
            && self.env.is_empty()
            && self.audit.is_empty()
            && self.image.is_none()
    }

    fn validate(&self, at: &str) -> Result<()> {
        validate_tools(&self.tools, at)?;
        for action in &self.post_install {
            action.validate()?;
        }
        if let Some(image) = &self.image {
            image.validate(at)?;
        }
        if !self.entry_template.is_empty() {
            let path = Path::new(&self.entry_template);
            if path.components().count() != 1
                || !matches!(
                    path.components().next(),
                    Some(std::path::Component::Normal(_))
                )
            {
                bail!(
                    "{at}: entry_template={} 必须是产品目录下的文件名",
                    self.entry_template
                );
            }
        }
        if !self.entry.is_empty() && self.entry_template.is_empty() {
            bail!("{at}: 设置了 entry，但没有 entry_template");
        }
        Ok(())
    }

    pub fn strategy(&self, mode: &str) -> Result<Strategy> {
        let def = self
            .modes
            .get(mode)
            .ok_or_else(|| anyhow!("产品 profile 没有挂载方式 {mode}"))?;
        match def.strategy.as_str() {
            "fold" => Ok(Strategy::Fold),
            "standalone" => Ok(Strategy::Standalone),
            other => bail!("挂载方式 {mode} 的 strategy={other} 不合法，只能是 fold 或 standalone"),
        }
    }
}

/// 产品的一个构建目标（SAPI 等）；条目类型与字段名沿用 targets 时代的声明。
///
/// 只由产品 recipe 的 `domain` 段声明；选中状态由工具注入到 `Target::selected_sections`。
#[derive(Debug, Clone, Default, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct BuildTarget {
    /// target 选中时应用的 configure 参数。
    #[serde(default)]
    pub flags: Vec<String>,
    /// target 未选中时应用的 configure 参数；不写就不生成。
    #[serde(default)]
    pub disable_flags: Vec<String>,
    /// target 选中时追加的产物。
    #[serde(default)]
    pub artifacts: Vec<String>,
    /// 选中这个条目时，同一个段里还必须同时选上这些名字。
    #[serde(default)]
    pub requires: Vec<String>,
    /// 选中这个条目时，同一个段里不能同时选上的名字。
    #[serde(default)]
    pub conflicts: Vec<String>,
    /// `requires` 不满足时的说明；用 `error_msg(...)`。
    #[serde(default)]
    pub on_fail: Option<CheckFail>,
    /// target 选中时追加的安装后动作。
    #[serde(default)]
    pub post_install: Vec<Action>,
    /// target 选中时用于产品校验的命令。
    #[serde(default)]
    pub verify: Vec<String>,
    /// target 选中时用于模块校验的 shell 命令。
    #[serde(default)]
    pub verify_modules: String,
    /// target 选中时生成的入口名模板；空表示不生成。
    #[serde(default)]
    pub entry: String,
    /// 入口模板文件，相对产品 recipe 目录。
    #[serde(default)]
    pub entry_template: String,
    /// target 自己的配置项：名字 -> 类型和构建参数模板。
    #[serde(default)]
    pub config: BTreeMap<String, TargetConfig>,
}

impl BuildTarget {
    pub(crate) fn validate(&self, at: &str, name: &str) -> Result<()> {
        for (kind, list) in [
            ("flags", &self.flags),
            ("disable_flags", &self.disable_flags),
            ("artifacts", &self.artifacts),
        ] {
            let mut seen = BTreeSet::new();
            for item in list {
                if item.is_empty() {
                    bail!("{at}: target:{name} 的 {kind} 里有空值");
                }
                if !seen.insert(item) {
                    bail!("{at}: target:{name} 的 {kind} 重复: {item}");
                }
            }
        }
        let mut seen = BTreeSet::new();
        for item in &self.requires {
            if item.is_empty() {
                bail!("{at}: target:{name} 的 requires 里有空值");
            }
            if item == name {
                bail!("{at}: target:{name} 的 requires 不能包含自己");
            }
            if !seen.insert(item) {
                bail!("{at}: target:{name} 的 requires 重复: {item}");
            }
        }
        if let Some(CheckFail::NeedPackages { .. }) = &self.on_fail {
            bail!("{at}: target:{name} 的 on_fail 只支持 error_msg");
        }
        let mut required = BTreeSet::new();
        for item in &self.requires {
            if item.is_empty() {
                bail!("{at}: target:{name} 的 requires 里有空值");
            }
            if item == name {
                bail!("{at}: target:{name} 的 requires 不能包含自己");
            }
            if !required.insert(item) {
                bail!("{at}: target:{name} 的 requires 重复: {item}");
            }
        }
        if let Some(CheckFail::NeedPackages { .. }) = &self.on_fail {
            bail!("{at}: target:{name} 的 on_fail 只支持 error_msg");
        }
        let mut conflicts = BTreeSet::new();
        for item in &self.conflicts {
            if item.is_empty() {
                bail!("{at}: target:{name} 的 conflicts 里有空值");
            }
            if item == name {
                bail!("{at}: target:{name} 的 conflicts 不能包含自己");
            }
            if !conflicts.insert(item) {
                bail!("{at}: target:{name} 的 conflicts 重复: {item}");
            }
        }
        for action in &self.post_install {
            action.validate()?;
        }
        if !self.entry_template.is_empty() {
            let path = Path::new(&self.entry_template);
            if path.components().count() != 1
                || !matches!(
                    path.components().next(),
                    Some(std::path::Component::Normal(_))
                )
            {
                bail!(
                    "{at}: target:{name} 的 entry_template={} 必须是产品目录下的文件名",
                    self.entry_template
                );
            }
        }
        if !self.entry.is_empty() && self.entry_template.is_empty() {
            bail!("{at}: target:{name} 设置了 entry，但没有 entry_template");
        }
        for (key, config) in &self.config {
            if key.is_empty() {
                bail!("{at}: target:{name} 的 config 里有空名字");
            }
            if !is_target_name(key) {
                bail!("{at}: target:{name} 的配置项 {key} 含有不支持的字符");
            }
            match config.kind.as_str() {
                "string" | "list" => {}
                other => bail!(
                    "{at}: target:{name} 的配置项 {key} 的 type={other} 不合法（只支持 string / list）"
                ),
            }
            if config.flags.is_empty() {
                bail!("{at}: target:{name} 的配置项 {key} 缺少 flags");
            }
            if !config.flags.contains("{value}") {
                bail!(
                    "{at}: target:{name} 的配置项 {key} 的 flags 必须包含 {{value}}：{}",
                    config.flags
                );
            }
        }
        Ok(())
    }
}

/// target / 配置项名字只允许字母、数字、`-`、`_`。
pub(crate) fn is_target_name(name: &str) -> bool {
    !name.is_empty()
        && name
            .chars()
            .all(|c| c.is_ascii_alphanumeric() || c == '-' || c == '_')
}

/// 产品节点上的一个 `--runtime-lib`：根库的依赖槽和值上的属性。进构建输入指纹，
/// 改属性按「构建参数有变化」增量重建。
#[derive(Debug, Clone, Default, PartialEq, Eq, Serialize, Deserialize)]
pub struct RuntimeLib {
    pub slot: String,
    /// 根库 feature 表达式（值上的 `feature:[...]`）。
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub features: Vec<String>,
    /// runtime-lib 独有依赖的形态（值上的 `deps-variant:`）；None 是 shared。
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub deps_variant: Option<crate::variant::Variant>,
}

/// 一个 target 配置项的声明。
#[derive(Debug, Clone, Default, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct TargetConfig {
    /// `string` 或 `list`。
    #[serde(default, rename = "type")]
    pub kind: String,
    /// 含 `{value}` 的构建参数模板。
    #[serde(default)]
    pub flags: String,
}

/// target 配置值：字符串或字符串列表。
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(untagged)]
pub enum TargetValue {
    One(String),
    Many(Vec<String>),
}

/// 规范化后的 target 选择：target 名/配置名按 BTreeMap 排序，列表保留元素顺序。
pub type TargetSelection = BTreeMap<String, BTreeMap<String, TargetValue>>;

/// 组件声明的一条约束：`when` 成立时，`fact` 描述的组合不允许出现。
///
/// 只做校验：命中就报错，不改请求、不换变体、不进构建身份。
#[derive(Debug, Clone, Default, PartialEq, Eq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct ConstraintDecl {
    /// 规则标识；进报错首行和 plan，测试按它断言。
    pub id: String,
    /// 规则何时生效。
    #[serde(default)]
    pub when: ConstraintWhen,
    /// 不允许成立的事实。
    #[serde(default)]
    pub fact: ConstraintFact,
    /// 可选原因；只解释，不覆盖报错的首行、上下文和出路。
    #[serde(default)]
    pub reason: String,
}

/// 约束的生效条件。
///
/// - 组件：`mode`（组件以某个 mode 挂载）；
/// - dep：`variant`（这一份 dep 的变体）和 / 或 `feature`（这一份 dep 开了的 feature），
///   都写时同时成立才生效，至少写一个。
#[derive(Debug, Clone, Default, PartialEq, Eq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct ConstraintWhen {
    #[serde(default, skip_serializing_if = "String::is_empty")]
    pub mode: String,
    #[serde(default, skip_serializing_if = "String::is_empty")]
    pub variant: String,
    #[serde(default, skip_serializing_if = "String::is_empty")]
    pub feature: String,
}

/// 约束描述的事实。
///
/// 组件（`unit = "parent"`，父产品主 unit）两种写法互斥：
/// - 链接事实：`dep` + `variant`；
/// - 线程模型事实：`thread_safety`。
///
/// dep（`unit = "self"`，这一份 dep 自己）两种写法互斥：
/// - 链接事实：`dep` + `variant`，它链接到的依赖槽是这种变体；
/// - feature 事实：`feature` + `enabled`，它自己的某个 feature 开 / 没开。
#[derive(Debug, Clone, Default, PartialEq, Eq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct ConstraintFact {
    /// 方向：组件写 `parent`，dep 写 `self`。
    pub unit: String,
    /// 依赖槽名；链接事实必填。
    #[serde(default, skip_serializing_if = "String::is_empty")]
    pub dep: String,
    /// 链接方式：`shared` / `static`；链接事实必填。
    #[serde(default, skip_serializing_if = "String::is_empty")]
    pub variant: String,
    /// 不允许的线程模型值，例如 PHP 的 `nts`；线程模型事实必填。
    #[serde(default, skip_serializing_if = "String::is_empty")]
    pub thread_safety: String,
    /// 本 dep 自己的 feature 名；feature 事实必填（只用于 dep）。
    #[serde(default, skip_serializing_if = "String::is_empty")]
    pub feature: String,
    /// feature 事实里不允许的状态：`false` 表示「没开」不允许。
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub enabled: Option<bool>,
}

/// Recipe 的五种角色：由 Package Index 的入口位置和 Package 类型决定，
/// 不能由 Recipe 自己声明或修改。
#[derive(Debug, Clone, Copy, Default, PartialEq, Eq, PartialOrd, Ord, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum RecipeRole {
    #[default]
    Product,
    BuiltinComponent,
    ExternalComponent,
    Dep,
    Tool,
}

impl RecipeRole {
    pub fn as_str(self) -> &'static str {
        match self {
            RecipeRole::Product => "product",
            RecipeRole::BuiltinComponent => "builtin_component",
            RecipeRole::ExternalComponent => "external_component",
            RecipeRole::Dep => "dep",
            RecipeRole::Tool => "tool",
        }
    }

    pub fn is_component(self) -> bool {
        matches!(
            self,
            RecipeRole::BuiltinComponent | RecipeRole::ExternalComponent
        )
    }
}

/// Recipe 在声明阶段返回的完整不可变构建定义。
///
/// 只包含构建能力、需求、行为模板和描述/审计信息；Package 身份、源码记录、
/// 用户选择、解析结果和最终执行路径都不属于这里。角色由 Rust 根据 Package
/// Index 入口位置传入，校验字段权限。
#[derive(Debug, Clone, Default, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct BuildDefinition {
    #[serde(default)]
    pub needs: Vec<Need>,
    /// PHP 组件目标（`component("名字")`），与 dep 槽 `needs` 分开。
    #[serde(default)]
    pub component_needs: Vec<String>,
    #[serde(default)]
    pub tools: Vec<ToolSpec>,
    #[serde(default)]
    pub toolchain: Option<Toolchain>,
    /// 与编译器族的冲突声明（product / dep / component）。
    #[serde(default)]
    pub compiler_conflicts: Vec<CompilerConflict>,
    #[serde(default)]
    pub bundled: Vec<String>,
    #[serde(default)]
    pub bundled_disable: BTreeMap<String, String>,
    /// 产品：转给依赖库的 feature。
    #[serde(default)]
    pub deps: BTreeMap<String, Vec<String>>,
    #[serde(default)]
    pub profile: Profile,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub domain: Option<serde_json::Value>,
    #[serde(default)]
    pub modes: Vec<String>,
    #[serde(default)]
    pub source_path: String,
    #[serde(default)]
    pub modules: Vec<String>,
    #[serde(default)]
    pub ini: String,
    #[serde(default)]
    pub ini_lines: Vec<String>,
    #[serde(default)]
    pub env: BTreeMap<String, String>,
    #[serde(default)]
    pub constraints: Vec<ConstraintDecl>,
    #[serde(default)]
    pub dep_configure: BTreeMap<String, Vec<String>>,
    /// 组件依赖集成：组件名 -> 选中 `component:NAME` 时额外加给组件的 configure 参数。
    #[serde(default)]
    pub component_configure: BTreeMap<String, Vec<String>>,
    #[serde(default)]
    pub prepare: Vec<String>,
    #[serde(default)]
    pub feature_checks: BTreeMap<String, FeatureCheck>,
    #[serde(default)]
    pub features: BTreeMap<String, Feature>,
    #[serde(default)]
    pub ignored: BTreeMap<String, String>,
    /// 运行时审计白名单：允许出现在 `DT_NEEDED` 里、但不在本节点声明闭包中的
    /// SONAME -> 理由；只有 component 使用。只跳过“声明闭包没有它”的告警，
    /// 复制仍按声明闭包，`ldd` 解析和 RPATH 检查不受影响。
    #[serde(default)]
    pub runtime_ignore: BTreeMap<String, String>,
    #[serde(default)]
    pub configure: Vec<String>,
    #[serde(default)]
    pub configure_options: BTreeMap<String, Vec<String>>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub build: Option<crate::flow::BuildFlow>,
    #[serde(default)]
    pub artifacts: Vec<String>,
    /// dep 前缀下要部署到产品树的运行时数据目录（相对安装前缀）；只用于 dep，
    /// 不进构建命令 / build_id，改它不触发重编。
    #[serde(default)]
    pub runtime_dirs: Vec<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub rebuild: Option<String>,
    /// recipe 顶层 LTO 声明，只用于 Product / Dep Recipe；省略等价于 `"on"`。
    /// `"off"` 让该节点不参与 LTO；`"self"` 由 recipe 按 `ctx["lto"]` 控制上游开关。
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub lto: Option<crate::lto::RecipeLto>,
    /// recipe 顶层编译器 wrapper 约束（`required` / `forbidden`）；不写两种都行。
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub ccwrap: Option<crate::ccwrap::RecipeCcwrap>,
    #[serde(default)]
    pub desc: String,
    #[serde(default)]
    pub prebuilt: bool,
}

impl BuildDefinition {
    /// 按 Recipe 角色验证字段权限。Recipe 返回的身份/源码字段和顶层 `requires`
    /// 在反序列化前就由 [`parse_build_definition`] 拒绝。
    pub fn validate_role(&self, role: RecipeRole, path: &Path) -> Result<()> {
        let at = path.display();
        let role_name = role.as_str();

        // 顶层 modes：只属于 Component，且必须非空。
        if role.is_component() {
            if self.modes.is_empty() {
                bail!("{at}: {role_name} 缺少 modes");
            }
            if self.modes.iter().any(String::is_empty) {
                bail!("{at}: {role_name} 的 modes 里有空名字");
            }
        } else if !self.modes.is_empty() {
            bail!("{at}: {role_name} 不允许 modes（只用于 Component Recipe）");
        }
        // 顶层 domain：Product 专属。
        if role != RecipeRole::Product && self.domain.is_some() {
            bail!("{at}: {role_name} 不允许 domain（只用于 Product Recipe）");
        }
        // 顶层 toolchain：Product 选档；Dep / Tool 只声明版本范围（只做检查）；组件不允许。
        if matches!(
            role,
            RecipeRole::BuiltinComponent | RecipeRole::ExternalComponent
        ) && self.toolchain.is_some()
        {
            bail!("{at}: {role_name} 不允许 toolchain（只用于 Product / Dep / Tool Recipe）");
        }

        // 其余顶层字段按角色归属校验；空值/default 不算声明。
        match role {
            RecipeRole::Product => {
                for (name, present) in [
                    ("source_path", !self.source_path.is_empty()),
                    ("modules", !self.modules.is_empty()),
                    ("ini", !self.ini.is_empty()),
                    ("ini_lines", !self.ini_lines.is_empty()),
                    ("env", !self.env.is_empty()),
                    ("constraints", !self.constraints.is_empty()),
                    ("dep_configure", !self.dep_configure.is_empty()),
                    ("component_configure", !self.component_configure.is_empty()),
                    ("ignored", !self.ignored.is_empty()),
                    ("runtime_ignore", !self.runtime_ignore.is_empty()),
                    ("feature_checks", !self.feature_checks.is_empty()),
                    ("rebuild", self.rebuild.is_some()),
                    ("runtime_dirs", !self.runtime_dirs.is_empty()),
                    ("prebuilt", self.prebuilt),
                ] {
                    if present {
                        bail!("{at}: product 不允许字段 {name}");
                    }
                }
            }
            RecipeRole::BuiltinComponent | RecipeRole::ExternalComponent => {
                for (name, present) in [
                    ("toolchain", self.toolchain.is_some()),
                    ("bundled", !self.bundled.is_empty()),
                    ("bundled_disable", !self.bundled_disable.is_empty()),
                    ("deps", !self.deps.is_empty()),
                    ("profile", !self.profile.is_empty()),
                    ("domain", self.domain.is_some()),
                    ("configure_options", !self.configure_options.is_empty()),
                    ("rebuild", self.rebuild.is_some()),
                    ("prebuilt", self.prebuilt),
                    ("feature_checks", !self.feature_checks.is_empty()),
                    ("lto", self.lto.is_some()),
                    ("build", self.build.is_some()),
                    ("runtime_dirs", !self.runtime_dirs.is_empty()),
                ] {
                    if present {
                        bail!("{at}: {role_name} 不允许字段 {name}");
                    }
                }
            }
            RecipeRole::Dep => {
                for (name, present) in [
                    ("component_needs", !self.component_needs.is_empty()),
                    ("bundled", !self.bundled.is_empty()),
                    ("bundled_disable", !self.bundled_disable.is_empty()),
                    ("deps", !self.deps.is_empty()),
                    ("profile", !self.profile.is_empty()),
                    ("domain", self.domain.is_some()),
                    ("source_path", !self.source_path.is_empty()),
                    ("modules", !self.modules.is_empty()),
                    ("ini", !self.ini.is_empty()),
                    ("ini_lines", !self.ini_lines.is_empty()),
                    ("env", !self.env.is_empty()),
                    ("dep_configure", !self.dep_configure.is_empty()),
                    ("component_configure", !self.component_configure.is_empty()),
                    ("prepare", !self.prepare.is_empty()),
                    ("runtime_ignore", !self.runtime_ignore.is_empty()),
                    ("feature_checks", !self.feature_checks.is_empty()),
                    ("configure", !self.configure.is_empty()),
                    ("configure_options", !self.configure_options.is_empty()),
                    ("prebuilt", self.prebuilt),
                ] {
                    if present {
                        bail!("{at}: dep 不允许字段 {name}");
                    }
                }
            }
            RecipeRole::Tool => {
                for (name, present) in [
                    ("needs", !self.needs.is_empty()),
                    ("component_needs", !self.component_needs.is_empty()),
                    ("bundled", !self.bundled.is_empty()),
                    ("bundled_disable", !self.bundled_disable.is_empty()),
                    ("deps", !self.deps.is_empty()),
                    ("profile", !self.profile.is_empty()),
                    ("domain", self.domain.is_some()),
                    ("source_path", !self.source_path.is_empty()),
                    ("modules", !self.modules.is_empty()),
                    ("ini", !self.ini.is_empty()),
                    ("ini_lines", !self.ini_lines.is_empty()),
                    ("constraints", !self.constraints.is_empty()),
                    ("dep_configure", !self.dep_configure.is_empty()),
                    ("component_configure", !self.component_configure.is_empty()),
                    ("prepare", !self.prepare.is_empty()),
                    ("ignored", !self.ignored.is_empty()),
                    ("runtime_ignore", !self.runtime_ignore.is_empty()),
                    ("configure", !self.configure.is_empty()),
                    ("configure_options", !self.configure_options.is_empty()),
                    ("rebuild", self.rebuild.is_some()),
                    ("lto", self.lto.is_some()),
                    ("ccwrap", self.ccwrap.is_some()),
                    ("runtime_dirs", !self.runtime_dirs.is_empty()),
                ] {
                    if present {
                        bail!("{at}: tool 不允许字段 {name}");
                    }
                }
            }
        }

        if role == RecipeRole::Tool && !self.compiler_conflicts.is_empty() {
            bail!("{at}: tool 不允许字段 compiler_conflicts（工具按宿主工具链构建）");
        }
        validate_compiler_conflicts(&self.compiler_conflicts, &at.to_string())?;
        for dir in &self.runtime_dirs {
            check_relative(dir, &format!("{at}: runtime_dirs"))?;
        }
        validate_needs(&self.needs, &at.to_string())?;
        validate_component_needs(&self.component_needs, &at.to_string())?;
        validate_runtime_ignore(&self.runtime_ignore, &at.to_string(), role_name)?;
        for (name, feature) in &self.features {
            if name.is_empty() {
                bail!("{at}: {role_name} 的 features 里有空名字");
            }
            validate_needs(&feature.needs, &format!("{at}: {role_name} feature {name}"))?;
            validate_component_needs(
                &feature.component_needs,
                &format!("{at}: {role_name} feature {name}"),
            )?;
            if !feature.component_needs.is_empty()
                && !role.is_component()
                && role != RecipeRole::Product
            {
                bail!(
                    "{at}: {role_name} 的 feature {name} 不允许 component_needs\
                     （只用于 Product / Component feature）"
                );
            }
            for (dep, lines) in &feature.requires.dep {
                if !self.needs.iter().any(|need| need.slot() == dep) {
                    bail!(
                        "{at}: {role_name} 的 feature {name} 的 requires.dep 引用 {dep}，\
                         但它不在顶层 needs 里"
                    );
                }
                if lines.is_empty() || lines.iter().any(String::is_empty) {
                    bail!("{at}: {role_name} 的 feature {name} 的 requires.dep[{dep}] 里有空线");
                }
            }
            for command in &feature.requires.commands {
                if command.is_empty() {
                    bail!("{at}: {role_name} 的 feature {name} 的 requires.commands 里有空名字");
                }
            }
            if feature
                .requires
                .platform
                .as_deref()
                .is_some_and(|expr| expr.trim().is_empty())
            {
                bail!("{at}: {role_name} 的 feature {name} 的 requires.platform 不能为空");
            }
            if feature
                .requires
                .thread_safety
                .as_deref()
                .is_some_and(|value| value.trim().is_empty())
            {
                bail!("{at}: {role_name} 的 feature {name} 的 requires.thread_safety 不能为空");
            }
            // Feature 字段权限（方案 4 §3.8）。
            match role {
                RecipeRole::Product => {
                    validate_tools(&feature.tools, &format!("{at}: {role_name} feature {name}"))?;
                    if !feature.make.is_empty() {
                        bail!(
                            "{at}: {role_name} 的 feature {name} 不允许 make（只用于 Dep feature）"
                        );
                    }
                }
                RecipeRole::BuiltinComponent | RecipeRole::ExternalComponent => {
                    if !feature.configure_options.is_empty() {
                        bail!(
                            "{at}: {role_name} 的 feature {name} 不允许 configure_options\
                             （只用于 Product feature）"
                        );
                    }
                    if !feature.artifacts.is_empty() || !feature.verify.is_empty() {
                        bail!(
                            "{at}: {role_name} 的 feature {name} 不允许 artifacts / verify\
                             （只用于 Product feature）"
                        );
                    }
                    if !feature.make.is_empty() {
                        bail!(
                            "{at}: {role_name} 的 feature {name} 不允许 make（只用于 Dep feature）"
                        );
                    }
                    if !feature.tools.is_empty() {
                        bail!(
                            "{at}: {role_name} 的 feature {name} 不允许 tools\
                             （只用于 Product feature）"
                        );
                    }
                }
                RecipeRole::Dep => {
                    if !feature.configure_options.is_empty() {
                        bail!(
                            "{at}: dep 的 feature {name} 不允许 configure_options\
                             （只用于 Product feature）"
                        );
                    }
                    if !feature.artifacts.is_empty() || !feature.verify.is_empty() {
                        bail!(
                            "{at}: dep 的 feature {name} 不允许 artifacts / verify\
                             （只用于 Product feature）"
                        );
                    }
                    if !feature.tools.is_empty() {
                        bail!(
                            "{at}: dep 的 feature {name} 不允许 tools\
                             （只用于 Product feature）"
                        );
                    }
                    for command in &feature.make {
                        if command.trim().is_empty() {
                            bail!("{at}: dep 的 feature {name} 的 make 里有空命令");
                        }
                    }
                    if !feature.requires.product.is_empty()
                        || !feature.requires.dep.is_empty()
                        || feature.requires.thread_safety.is_some()
                    {
                        bail!(
                            "{at}: dep 的 feature {name} 只允许 requires.commands / requires.platform"
                        );
                    }
                }
                // tool feature：只有 make（基础 Flow 之后追加的命令）、requires.commands 和 desc；
                // 由 phprt 推导选中（Build Flow 约束），bundle / CLI 不选。
                RecipeRole::Tool => {
                    if !feature.needs.is_empty()
                        || !feature.component_needs.is_empty()
                        || !feature.configure.is_empty()
                        || !feature.configure_options.is_empty()
                        || !feature.disable.is_empty()
                        || !feature.tools.is_empty()
                        || !feature.artifacts.is_empty()
                        || !feature.verify.is_empty()
                    {
                        bail!(
                            "{at}: tool 的 feature {name} 只允许 make / requires.commands / desc"
                        );
                    }
                    if feature.make.is_empty() {
                        bail!("{at}: tool 的 feature {name} 缺少 make");
                    }
                    for command in &feature.make {
                        if command.trim().is_empty() {
                            bail!("{at}: tool 的 feature {name} 的 make 里有空命令");
                        }
                    }
                    if !feature.requires.product.is_empty()
                        || !feature.requires.dep.is_empty()
                        || feature.requires.thread_safety.is_some()
                        || feature.requires.platform.is_some()
                    {
                        bail!("{at}: tool 的 feature {name} 只允许 requires.commands");
                    }
                }
            }
        }
        Ok(())
    }
}

/// Recipe 声明阶段读取的固定事实上下文；传给 Recipe 的 ctx 不包含依赖绑定、
/// 最终 Feature 选择、最终路径或全量 Package Index。
#[derive(Debug, Clone, PartialEq, Eq, PartialOrd, Ord)]
struct DeclarationKey {
    role: RecipeRole,
    package_id: String,
    target: String,
    product: String,
    product_series: String,
    product_version: String,
    line: String,
    version: String,
    url: String,
    sha256: String,
    /// Product / Dep recipe 的 `ctx["lto"]`；进入缓存键，切换 LTO 策略不复用旧声明。
    lto: Option<bool>,
    /// `ctx["compiler"]`：本次目标节点的编译器族；进入缓存键。
    compiler: String,
}

/// 迁移包 Recipe 声明结果缓存：同一目标固定事实只求值一次。
///
/// `lto_product` / `lto_build_environment` 是声明上下文里 `ctx["lto"]` 的取值；
/// 产品声明看 Product LTO，Dep 声明看 Build Environment LTO。未安装/未解析策略前
/// 创建的缓存两者都为 false，解析后由调用方换用带实际策略的缓存。
#[derive(Debug, Default)]
pub struct DeclarationCache {
    entries: std::cell::RefCell<BTreeMap<DeclarationKey, BuildDefinition>>,
    lto_product: bool,
    lto_build_environment: bool,
    /// `ctx["compiler"]` 的取值；空表示未设置，按 `gcc` 提供。
    compiler: String,
    /// 本次产品的 `--runtime-lib`；加载产品目标时挂到 `runtime_libs` 上。
    product_runtime_libs: Vec<RuntimeLib>,
}

impl DeclarationCache {
    /// 设置本次产品的 `--runtime-lib`（CLI + state）。
    pub fn set_product_runtime_libs(&mut self, libs: Vec<RuntimeLib>) {
        self.product_runtime_libs = libs;
    }

    /// 更新声明上下文里的 LTO 策略；缓存键带 lto，旧策略的声明不会被误复用。
    pub fn set_lto(&mut self, product: bool, build_environment: bool) {
        self.lto_product = product;
        self.lto_build_environment = build_environment;
    }

    /// 设置声明上下文里的编译器族（`ctx["compiler"]`）；缓存键带它，换族不复用旧声明。
    pub fn set_compiler(&mut self, family: &str) {
        self.compiler = family.to_owned();
    }

    fn compiler(&self) -> &str {
        if self.compiler.is_empty() {
            "gcc"
        } else {
            &self.compiler
        }
    }

    fn lto_for(&self, role: RecipeRole) -> Option<bool> {
        match role {
            RecipeRole::Product => Some(self.lto_product),
            RecipeRole::Dep => Some(self.lto_build_environment),
            RecipeRole::BuiltinComponent | RecipeRole::ExternalComponent | RecipeRole::Tool => None,
        }
    }

    fn get(&self, key: &DeclarationKey) -> Option<BuildDefinition> {
        self.entries.borrow().get(key).cloned()
    }

    fn insert(&self, key: DeclarationKey, definition: BuildDefinition) {
        self.entries.borrow_mut().insert(key, definition);
    }
}

/// Rust 组合出的解析视图：包含 Package 身份、源码记录、解析/选择结果和
/// 声明阶段得到的 BuildDefinition。
///
/// 当前批次为兼容现有 plan/render/flow/build，声明字段也保留为扁平视图字段；
/// 新 Package 路径同时在 `definition` 中持有完整不可变 BuildDefinition。
#[derive(Debug, Clone, Default, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct ResolvedTarget {
    pub kind: Kind,
    pub name: String,
    #[serde(default)]
    pub version: String,
    #[serde(default)]
    pub url: String,
    #[serde(default)]
    pub sha256: String,
    #[serde(default)]
    pub needs: Vec<Need>,
    /// 组件目标（`component("名字")`）：只表示 PHP 组件依赖，不进入 dep 槽。
    #[serde(default)]
    pub component_needs: Vec<String>,
    /// 构建期工具要求（dep / component / tool）；参与构建顺序和 PATH，不参与链接。
    #[serde(default)]
    pub tools: Vec<ToolSpec>,
    /// 产品：编译器版本档位；只做探测、选档和参数合并。
    #[serde(default)]
    pub toolchain: Option<Toolchain>,
    /// 与编译器族的冲突声明；只参与校验。
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub compiler_conflicts: Vec<CompilerConflict>,
    /// 产品：源码包内自带的组件名。
    #[serde(default)]
    pub bundled: Vec<String>,
    /// 产品：组件未选中时使用的关闭参数。
    #[serde(default)]
    pub bundled_disable: BTreeMap<String, String>,
    /// 产品：本次方案选中的组件名（由 state 或 CLI 注入）。
    #[serde(default)]
    pub components: Vec<String>,
    /// 产品：转给依赖库的 feature，如 `{ openssl = ["..."] }`。
    #[serde(default)]
    pub deps: BTreeMap<String, Vec<String>>,
    /// 产品 profile。
    #[serde(default)]
    pub profile: Profile,
    /// 产品专属声明，按能力分段（`sapi` / `thread_safety`）；通用层只读键（段名）。
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub domain: Option<serde_json::Value>,
    /// 产品：本次按段注入的选择（段名 -> 条目名 -> 配置）；由工具注入，recipe 不写。
    #[serde(skip)]
    pub selected_sections: BTreeMap<String, TargetSelection>,
    /// 产品：本次启用的 feature 名；由加载器注入，recipe 不写。
    #[serde(skip)]
    pub selected_features: Vec<String>,
    /// 产品：选中 feature 贡献的安装后验证命令；由加载器注入，recipe 不写。
    #[serde(skip)]
    pub feature_verify: Vec<String>,
    /// 产品：本次选中的线程模型；由工具注入，recipe 不写。
    #[serde(skip)]
    pub selected_thread_safety: String,
    /// 产品：bundle `[段名] entry` 覆盖的入口名模板；由工具注入，recipe 不写。
    #[serde(skip)]
    pub entry_override: String,
    /// 产品：本次追加到 configure 末尾的参数；由工具注入，recipe 不写。
    #[serde(skip)]
    pub extra_configure: Vec<String>,
    /// 产品：本次解析出的输入值（输入名 -> 绝对路径）；由工具注入，recipe 不写。
    /// 进构建签名，换路径会重编。
    #[serde(default, skip_serializing_if = "BTreeMap::is_empty")]
    pub inputs: BTreeMap<String, String>,
    /// 组件：所属产品。
    #[serde(default)]
    pub product: String,
    /// 组件来源：`bundled` 或 `external`。
    #[serde(default)]
    pub source: String,
    /// 组件支持的挂载方式；默认值来自 recipe 的 `default_mode`，没写时由产品
    /// profile 的 defaults 注入，最后才回退到第一个。
    #[serde(default)]
    pub modes: Vec<String>,
    /// 组件默认挂载方式；recipe 写了 `default_mode` 就用它，否则由 profile 的
    /// defaults 注入。
    #[serde(default)]
    pub default_mode: String,
    /// bundled 组件的源码在产品源码树里的相对路径，如 `ext/openssl`。
    #[serde(default)]
    pub source_path: String,
    /// 产品启动后应看到的模块名；由产品 profile 的验证步骤使用。
    #[serde(default)]
    pub modules: Vec<String>,
    /// 组件安装后的登记文件；由产品 profile 的 register 动作使用。
    #[serde(default)]
    pub ini: String,
    #[serde(default)]
    pub ini_lines: Vec<String>,
    /// 组件自己的环境变量；fold 时合并进产品节点。
    #[serde(default)]
    pub env: BTreeMap<String, String>,
    /// 组件声明对父产品的约束；只有 component 可以写。
    ///
    /// `when` 成立（组件按该 mode 挂载）且 `fact` 成立（父产品主 unit 以
    /// `fact.variant` 构建 `fact.dep`，或父产品线程模型等于 `fact.thread_safety`）
    /// 时报错，不改写请求、不自动换变体或线程模型。
    #[serde(default)]
    pub constraints: Vec<ConstraintDecl>,
    /// 依赖集成：依赖名 -> 选中该依赖时额外加给组件的 configure 参数。
    /// 出现即表示允许 dep:NAME；key 必须在 needs 或某个 feature 的 needs 里。
    #[serde(default)]
    pub dep_configure: BTreeMap<String, Vec<String>>,
    /// 组件依赖集成：组件名 -> 选中 `component:NAME` 时额外加给组件的 configure 参数。
    /// 出现即表示允许 `component:NAME`；key 必须在 component_needs 或某个 feature 的
    /// component_needs 里。
    #[serde(default)]
    pub component_configure: BTreeMap<String, Vec<String>>,
    /// 构建前在源码目录执行的命令（如给上游源码打兼容补丁）。
    #[serde(default)]
    pub prepare: Vec<String>,
    /// 具名检查：宿主命令存在且版本满足后再执行，见 `FeatureCheck`。
    #[serde(default)]
    pub feature_checks: BTreeMap<String, FeatureCheck>,
    #[serde(default)]
    pub features: BTreeMap<String, Feature>,
    /// 看过但决定不暴露的上游选项 -> 理由；只有 dep / component 使用。
    #[serde(default)]
    pub ignored: BTreeMap<String, String>,
    /// 组件：运行时审计白名单（SONAME -> 理由），只跳过未声明依赖告警。
    #[serde(default)]
    pub runtime_ignore: BTreeMap<String, String>,
    /// 产品：`--runtime-lib`，根库固定 shared，不参与编译和链接；只进运行时布局。
    #[serde(default)]
    pub runtime_libs: Vec<RuntimeLib>,
    #[serde(default)]
    pub configure: Vec<String>,
    /// 可组合的 configure 选项：选项名 -> 参数值列表。产品的基础值在前，启用的
    /// 产品 feature 按启用顺序追加；同一选项最终只生成一条参数。只有产品使用。
    #[serde(default)]
    pub configure_options: BTreeMap<String, Vec<String>>,
    /// 构建方式；Dep / Tool（非预编译）/ Product 必须声明。
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub build: Option<crate::flow::BuildFlow>,
    /// dep 本次构建的变体；由构建计划按 link unit 需求注入，recipe 和注册表不写。
    #[serde(skip)]
    pub variant: Option<crate::variant::Variant>,
    #[serde(default)]
    pub artifacts: Vec<String>,
    /// dep：重建时的源码工作区策略。`None` / `incremental` 复用现有目录；
    /// `fresh` 删除源码目录后从下载缓存重新解压。只影响工作区，不进 build_id。
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub rebuild: Option<String>,
    /// dep：前缀下要部署到产品树的运行时数据目录（相对安装前缀）；不进 build_id。
    #[serde(default)]
    pub runtime_dirs: Vec<String>,
    /// recipe 顶层 LTO 声明（`on` / `off` / `self`），只用于 Product / Dep Recipe；
    /// 省略等价于 `"on"`。
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub lto: Option<crate::lto::RecipeLto>,
    /// 编译器 wrapper 约束（`required` / `forbidden`）；不写两种都行。
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub ccwrap: Option<crate::ccwrap::RecipeCcwrap>,
    #[serde(default)]
    pub desc: String,
    /// 工具：catalog 里是预编译包。只下载解压到安装前缀，不跑 configure / make。
    #[serde(default)]
    pub prebuilt: bool,
    /// 选中的版本线（6.2 / 3.5 / 8.5）。dep 这里是包的 catalog 线；
    /// 组件是它自己的线（provider 填槽时是逻辑线）。
    #[serde(default)]
    pub line: String,
    /// 依赖槽最终绑定的逻辑线（provider 填槽时是 PROVIDES 声明的槽线）；
    /// 只供 Resolver/Feature 求值，不进 state/lock 协议。
    #[serde(skip)]
    pub slot_line: String,
    /// 产品 recipe 的系列（8.5）；其他目标为空。
    #[serde(default)]
    pub series: String,
    /// dep 的具体包（recipe 名）；空表示与 name 相同。
    #[serde(default, skip_serializing_if = "String::is_empty")]
    pub package: String,
    /// dep 的源码段：版本从 source.toml 的这个段取；空表示与包名相同。
    /// 由 loader 从 recipe 的 `CATALOG` 写入，recipe 的 `dep(...)` 不写这个键。
    #[serde(skip)]
    pub catalog: String,
    /// recipe 顶层 `PLATFORM` 的表达式；由 loader 从 `RecipeMeta` 写入。
    #[serde(skip)]
    pub platform: String,
    /// 来源 recipe 文件路径；平台诊断和错误信息用。
    #[serde(skip)]
    pub recipe: String,
    /// 新 Package 路径上 Recipe 求值得到的完整不可变声明；旧路径为 None。
    #[serde(skip)]
    pub definition: Option<Box<BuildDefinition>>,
}

/// 工具 id / 目录名里的 feature 后缀：`+a+b`（排序）；没有 feature 时为空。
pub fn tool_feature_suffix(features: &[String]) -> String {
    let mut sorted: Vec<&String> = features.iter().collect();
    sorted.sort();
    sorted.iter().map(|f| format!("+{f}")).collect()
}

/// 兼容旧路径/现有消费者对解析视图的称呼；新代码使用 [`ResolvedTarget`]。
pub type Target = ResolvedTarget;

impl ResolvedTarget {
    pub fn id(&self) -> String {
        match self.kind {
            Kind::Product => format!("product:{}@{}", self.name, self.version),
            Kind::Tool => format!(
                "tool:{}@{}{}",
                self.name,
                self.version,
                tool_feature_suffix(&self.selected_features)
            ),
            _ => format!("{}:{}", self.kind.as_str(), self.name),
        }
    }

    /// recipe 声明的 configure 参数：有 Build Flow 时取 Flow 的，否则是组件自己的。
    pub fn declared_configure(&self) -> &[String] {
        match &self.build {
            Some(flow) => flow.configure(),
            None => &self.configure,
        }
    }

    /// 给产品 feature 追加 configure 参数；有 Build Flow 时写进 Flow。
    pub fn declared_configure_mut(&mut self) -> &mut Vec<String> {
        match &mut self.build {
            Some(flow) => flow.configure_mut(),
            None => &mut self.configure,
        }
    }

    /// dep 重建时是否删除源码工作区、从缓存重新解压。
    pub fn rebuild_fresh(&self) -> bool {
        self.rebuild.as_deref() == Some("fresh")
    }

    /// 基础产物 + 本次库形态的产物（去重）。
    pub fn dep_artifacts(&self) -> Vec<String> {
        let mut out = self.artifacts.clone();
        if let Some(flow) = &self.build {
            let variant = self.variant.map(|v| v.as_str()).unwrap_or("");
            out.extend(flow.artifacts_for(variant));
        }
        let mut seen = BTreeSet::new();
        out.retain(|item| seen.insert(item.clone()));
        out
    }

    /// 检查 recipe 顶层 `PLATFORM`；不命中时用统一模板报错。
    pub fn check_platform(&self, ctx: &PlatformContext) -> Result<()> {
        if self.platform.is_empty() {
            return Ok(());
        }
        let decl = PlatformDecl::new(self.recipe.clone(), "PLATFORM", self.platform.as_str());
        if !ctx.eval(&decl, Scope::Recipe)? {
            bail!("{}", platform_false(&self.id(), &decl, ctx));
        }
        Ok(())
    }

    /// 构建目录 / 安装前缀 / 签名使用的名字：具体包优先，否则是逻辑名。
    pub fn build_key(&self) -> &str {
        if self.package.is_empty() {
            &self.name
        } else {
            &self.package
        }
    }

    /// catalog 段名：版本、补丁和下载地址的来源；没写 `CATALOG` 时等于包名。
    pub fn catalog_key(&self) -> &str {
        if self.catalog.is_empty() {
            self.build_key()
        } else {
            &self.catalog
        }
    }

    /// 下载缓存使用的名字：缓存按源码段分目录，同一份源码只存一份。
    pub fn cache_key(&self) -> &str {
        self.catalog_key()
    }

    /// 产品 `--runtime-lib` 的依赖槽展开成 Need，供求解和来源校验使用。
    pub fn runtime_lib_needs(&self) -> Vec<Need> {
        if self.kind != Kind::Product {
            return Vec::new();
        }
        self.runtime_libs
            .iter()
            .map(|lib| Need::from(lib.slot.as_str()))
            .collect()
    }

    fn validate(&self, path: &Path) -> Result<()> {
        let at = path.display();
        if self.name.is_empty() {
            bail!("{at}: name 不能为空");
        }
        if self.prebuilt && self.kind != Kind::Tool {
            bail!("{at}: 只有 tool 能声明 prebuilt");
        }
        if self.lto.is_some() && !matches!(self.kind, Kind::Dep | Kind::Product) {
            bail!(
                "{at}: {}:{} 不允许 lto；只用于 product / dep recipe",
                self.kind.as_str(),
                self.name
            );
        }
        validate_needs(&self.needs, &at.to_string())?;
        validate_component_needs(&self.component_needs, &at.to_string())?;
        for (name, flags) in &self.component_configure {
            if name.trim().is_empty() {
                bail!("{at}: 的 component_configure 里有空名字");
            }
            if flags.iter().any(String::is_empty) {
                bail!("{at}: 的 component_configure[{name}] 里有空参数");
            }
        }
        if let Some(policy) = &self.rebuild {
            if !matches!(policy.as_str(), "incremental" | "fresh") {
                bail!(
                    "{at}: {}:{} 的 rebuild={policy} 不合法（只支持 incremental / fresh）",
                    self.kind.as_str(),
                    self.name
                );
            }
            if self.kind != Kind::Dep {
                bail!(
                    "{at}: {}:{} 不允许 rebuild；只用于 dep",
                    self.kind.as_str(),
                    self.name
                );
            }
        }
        match self.kind {
            Kind::Dep => {
                if self.version.is_empty() {
                    bail!("{at}: dep:{} 缺少 version", self.name);
                }
                if self.url.is_empty() {
                    bail!("{at}: dep:{} 缺少 url", self.name);
                }
                self.require_build(&at)?;
                if !self.configure.is_empty() {
                    bail!(
                        "{at}: dep:{} 的 configure 写进 build = autoconf(configure = [...])，不再用 configure 字段",
                        self.name
                    );
                }
                self.reject_product_fields(&at)?;
                self.validate_dep_constraints(&at)?;
                validate_tools(&self.tools, &at.to_string())?;
                if !self.dep_configure.is_empty() {
                    bail!("{at}: dep:{} 不允许 dep_configure", self.name);
                }
                if !self.prepare.is_empty() {
                    bail!("{at}: dep:{} 不允许 prepare", self.name);
                }
                for (name, f) in &self.features {
                    validate_needs(&f.needs, &format!("{at}: dep:{} feature {name}", self.name))?;
                    if !f.requires.product.is_empty()
                        || !f.requires.dep.is_empty()
                        || f.requires.thread_safety.is_some()
                    {
                        bail!(
                            "{at}: dep:{} 的 feature {name} 只允许 requires.commands / requires.platform",
                            self.name
                        );
                    }
                    if !f.configure_options.is_empty() {
                        bail!(
                            "{at}: dep:{} 的 feature {name} 不支持 configure_options\
                             （只用于产品 feature）",
                            self.name
                        );
                    }
                    if !f.artifacts.is_empty() || !f.verify.is_empty() {
                        bail!(
                            "{at}: dep:{} 的 feature {name} 不支持 \
                             artifacts / verify（只用于产品 feature）",
                            self.name
                        );
                    }
                    for command in &f.make {
                        if command.trim().is_empty() {
                            bail!(
                                "{at}: dep:{} 的 feature {name} 的 make 里有空命令",
                                self.name
                            );
                        }
                    }
                    for command in &f.requires.commands {
                        if command.is_empty() {
                            bail!(
                                "{at}: dep:{} 的 feature {name} 的 requires.commands 里有空名字",
                                self.name
                            );
                        }
                    }
                }
                self.check_ignored(&at)?;
            }
            Kind::Component => {
                if self.build.is_some() {
                    bail!(
                        "{at}: component:{} 不允许 build；构建方式由产品 profile 的 steps 声明",
                        self.name
                    );
                }
                if self.product.is_empty() {
                    bail!("{at}: component:{} 缺少 product", self.name);
                }
                if self.source != "bundled" && self.source != "external" {
                    bail!(
                        "{at}: component:{} 的 source={} 不合法，只能是 bundled 或 external",
                        self.name,
                        self.source
                    );
                }
                if self.source == "external" && (self.url.is_empty() || self.version.is_empty()) {
                    bail!(
                        "{at}: component:{} 是 external，但缺少 url 或 version",
                        self.name
                    );
                }
                if self.modes.is_empty() {
                    bail!("{at}: component:{} 缺少 modes", self.name);
                }
                for mode in &self.modes {
                    if mode.is_empty() {
                        bail!("{at}: component:{} 的 modes 里有空名字", self.name);
                    }
                }
                if !self.modes.iter().any(|m| m == &self.default_mode) {
                    bail!(
                        "{at}: component:{} 的默认挂载方式 {} 不在 modes 里（{}）",
                        self.name,
                        self.default_mode,
                        self.modes.join(", ")
                    );
                }
                for rule in &self.constraints {
                    if rule.id.is_empty() {
                        bail!("{at}: component:{} 的 constraints 里有空 id", self.name);
                    }
                    if !rule.when.variant.is_empty()
                        || !rule.when.feature.is_empty()
                        || !rule.fact.feature.is_empty()
                        || rule.fact.enabled.is_some()
                    {
                        bail!(
                            "{at}: component:{} 的约束 {} 写了 dep 专用的 when.variant / when.feature / fact.feature / fact.enabled",
                            self.name,
                            rule.id
                        );
                    }
                    if rule.when.mode.is_empty() {
                        bail!(
                            "{at}: component:{} 的约束 {} 缺少 when.mode",
                            self.name,
                            rule.id
                        );
                    }
                    if !self.modes.iter().any(|m| m == &rule.when.mode) {
                        bail!(
                            "{at}: component:{} 的约束 {} 里的 mode {} 不在 modes 里（{}）",
                            self.name,
                            rule.id,
                            rule.when.mode,
                            self.modes.join(", ")
                        );
                    }
                    if rule.fact.unit.is_empty() {
                        bail!(
                            "{at}: component:{} 的约束 {} 缺少 fact.unit（目前只支持 parent）",
                            self.name,
                            rule.id
                        );
                    }
                    if rule.fact.unit != "parent" {
                        bail!(
                            "{at}: component:{} 的约束 {} 的 fact.unit={} 暂不支持，目前只支持 parent",
                            self.name,
                            rule.id,
                            rule.fact.unit
                        );
                    }
                    if !rule.fact.thread_safety.is_empty() {
                        if !rule.fact.dep.is_empty() || !rule.fact.variant.is_empty() {
                            bail!(
                                "{at}: component:{} 的约束 {} 的 fact 不能同时写 thread_safety 和 dep/variant",
                                self.name,
                                rule.id
                            );
                        }
                    } else {
                        if rule.fact.dep.is_empty() {
                            bail!(
                                "{at}: component:{} 的约束 {} 的 fact.dep 不能为空",
                                self.name,
                                rule.id
                            );
                        }
                        if !matches!(rule.fact.variant.as_str(), "shared" | "static") {
                            bail!(
                                "{at}: component:{} 的约束 {} 的 fact.variant={} 不合法，只能是 shared 或 static",
                                self.name,
                                rule.id,
                                rule.fact.variant
                            );
                        }
                    }
                }
                if !self.bundled.is_empty()
                    || !self.bundled_disable.is_empty()
                    || !self.profile.is_empty()
                    || !self.components.is_empty()
                    || !self.series.is_empty()
                {
                    bail!("{at}: component:{} 不允许产品字段", self.name);
                }
                validate_tools(&self.tools, &at.to_string())?;
                for (dep, flags) in &self.dep_configure {
                    if dep.is_empty() {
                        bail!("{at}: component:{} 的 dep_configure 里有空名字", self.name);
                    }
                    let in_feature = self
                        .features
                        .values()
                        .any(|f| f.needs.iter().any(|n| n == dep));
                    if !self.needs.iter().any(|n| n == dep) && !in_feature {
                        bail!(
                            "{at}: component:{} 的 dep_configure 里有 dep:{dep}，\
                             但它不在 needs 或任何 feature 的 needs 里",
                            self.name
                        );
                    }
                    for flag in flags {
                        if flag.is_empty() {
                            bail!(
                                "{at}: component:{} 的 dep_configure[{dep}] 里有空参数",
                                self.name
                            );
                        }
                    }
                }
                for (name, flags) in &self.component_configure {
                    if name.is_empty() {
                        bail!(
                            "{at}: component:{} 的 component_configure 里有空名字",
                            self.name
                        );
                    }
                    let in_base = self.component_needs.iter().any(|item| item == name);
                    let in_feature = self
                        .features
                        .values()
                        .any(|f| f.component_needs.iter().any(|item| item == name));
                    if !in_base && !in_feature {
                        bail!(
                            "{at}: component:{} 的 component_configure 里有 component:{name}，\
                             但它不在 component_needs 或任何 feature 的 component_needs 里",
                            self.name
                        );
                    }
                    for flag in flags {
                        if flag.is_empty() {
                            bail!(
                                "{at}: component:{} 的 component_configure[{name}] 里有空参数",
                                self.name
                            );
                        }
                    }
                }
                for (name, f) in &self.features {
                    if name.is_empty() {
                        bail!("{at}: component:{} 的 features 里有空名字", self.name);
                    }
                    if !f.configure_options.is_empty() {
                        bail!(
                            "{at}: component:{} 的 feature {name} 不支持 configure_options\
                             （只用于产品 feature）",
                            self.name
                        );
                    }
                    if !f.artifacts.is_empty() || !f.verify.is_empty() {
                        bail!(
                            "{at}: component:{} 的 feature {name} 不支持 \
                             artifacts / verify（只用于产品 feature）",
                            self.name
                        );
                    }
                    if !f.make.is_empty() {
                        bail!(
                            "{at}: component:{} 的 feature {name} 不允许 make\
                             （只用于 Dep feature）",
                            self.name
                        );
                    }
                    validate_needs(
                        &f.needs,
                        &format!("{at}: component:{} feature {name}", self.name),
                    )?;
                    validate_component_needs(
                        &f.component_needs,
                        &format!("{at}: component:{} feature {name}", self.name),
                    )?;
                    for flag in f.configure.iter().chain(&f.disable) {
                        if flag.trim().is_empty() {
                            bail!("{at}: component:{} 的 feature {name} 里有空参数", self.name);
                        }
                    }
                    for series in &f.requires.product {
                        if series.is_empty() {
                            bail!(
                                "{at}: component:{} 的 feature {name} 的 requires.product 里有空名字",
                                self.name
                            );
                        }
                    }
                    for (dep, lines) in &f.requires.dep {
                        if !self.needs.iter().any(|n| n.slot() == dep) {
                            bail!(
                                "{at}: component:{} 的 feature {name} 的 requires.dep 里有 {dep}，\
                                 但它不在顶层 needs 里",
                                self.name
                            );
                        }
                        if lines.is_empty() {
                            bail!(
                                "{at}: component:{} 的 feature {name} 的 requires.dep[{dep}] 是空的",
                                self.name
                            );
                        }
                        for line in lines {
                            if line.is_empty() {
                                bail!(
                                    "{at}: component:{} 的 feature {name} 的 requires.dep[{dep}] 里有空线",
                                    self.name
                                );
                            }
                        }
                    }
                    for command in &f.requires.commands {
                        if command.is_empty() {
                            bail!(
                                "{at}: component:{} 的 feature {name} 的 requires.commands 里有空名字",
                                self.name
                            );
                        }
                    }
                }
                for key in self.env.keys() {
                    if key.is_empty() {
                        bail!("{at}: component:{} 的 env 里有空名字", self.name);
                    }
                }
            }
            Kind::Tool => {
                if is_compiler_name(&self.name) {
                    bail!(
                        "{at}: 不允许 tool:{}；编译器属于 toolchain，不能从 Tool catalog 构建",
                        self.name
                    );
                }
                if self.version.is_empty() {
                    bail!("{at}: tool:{} 缺少 version", self.name);
                }
                if self.prebuilt {
                    if self.url.is_empty() {
                        bail!("{at}: tool:{} 是预编译包，必须写 url", self.name);
                    }
                    if self.build.is_some() || !self.configure.is_empty() {
                        bail!(
                            "{at}: tool:{} 是预编译包，不写 build / configure（只解压到 {{prefix}}）",
                            self.name
                        );
                    }
                } else {
                    self.require_build(&at)?;
                    if !self.configure.is_empty() {
                        bail!(
                            "{at}: tool:{} 的 configure 写进 build = autoconf(configure = [...])，不再用 configure 字段",
                            self.name
                        );
                    }
                }
                self.reject_product_fields(&at)?;
                if !self.needs.is_empty() {
                    bail!(
                        "{at}: tool:{} 不允许 needs（工具不能依赖库，只能依赖工具）",
                        self.name
                    );
                }
                if !self.deps.is_empty()
                    || !self.components.is_empty()
                    || !self.modes.is_empty()
                    || !self.source.is_empty()
                    || !self.series.is_empty()
                {
                    bail!("{at}: tool:{} 不允许产品 / 组件字段", self.name);
                }
                if !self.prepare.is_empty()
                    || !self.dep_configure.is_empty()
                    || !self.ignored.is_empty()
                {
                    bail!(
                        "{at}: tool:{} 只允许 tools / build / artifacts / env / prebuilt / features 这些构建字段",
                        self.name
                    );
                }
                validate_tools(&self.tools, &at.to_string())?;
            }
            Kind::Product => {
                self.require_build(&at)?;
                if !self.configure.is_empty() {
                    bail!(
                        "{at}: product:{} 的 configure 写进 build = autoconf(configure = [...])，不再用 configure 字段",
                        self.name
                    );
                }
                if self.series.is_empty() {
                    bail!("{at}: product:{} 缺少 series", self.name);
                }
                if !self.dep_configure.is_empty() || !self.ignored.is_empty() {
                    bail!("{at}: product:{} 不允许 dep_configure/ignored", self.name);
                }
                validate_configure_options(
                    &at.to_string(),
                    &format!("product:{}", self.name),
                    self.declared_configure(),
                    &self.configure_options,
                )?;
                for (dep, feats) in &self.deps {
                    if dep.is_empty() || feats.iter().any(|f| f.is_empty()) {
                        bail!("{at}: product:{} 的 deps 里有空名字", self.name);
                    }
                }
                // 产品 feature 可以合并 needs / configure / configure_options，并在
                // 未选中时应用 disable；选中后还能贡献产物和安装后验证。
                for (name, feature) in &self.features {
                    if name.is_empty() {
                        bail!("{at}: product:{} 的 features 里有空名字", self.name);
                    }
                    if !feature.make.is_empty() {
                        bail!(
                            "{at}: product:{} 的 feature {name} 不允许 make\
                             （只用于 Dep feature）",
                            self.name
                        );
                    }
                    validate_needs(
                        &feature.needs,
                        &format!("{at}: product:{} feature {name}", self.name),
                    )?;
                    for arg in feature.configure.iter().chain(&feature.disable) {
                        if arg.trim().is_empty() {
                            bail!(
                                "{at}: product:{} 的 feature {name} 的 configure/disable 里有空参数",
                                self.name
                            );
                        }
                        let key = configure_option_key(arg);
                        if configure_has_option(self.declared_configure(), key) {
                            bail!(
                                "{at}: product:{} 的 feature {name} 的 {key} 与产品的 \
                                 configure 参数冲突；同一个选项只能写在基础 configure \
                                 或 feature 里",
                                self.name
                            );
                        }
                        if self.configure_options.contains_key(key) {
                            bail!(
                                "{at}: product:{} 的 feature {name} 的 {key} 与产品的 \
                                 configure_options[{key}] 冲突；同一个选项只能选一种写法",
                                self.name
                            );
                        }
                    }
                    for key in feature.configure_options.keys() {
                        if configure_has_option(self.declared_configure(), key) {
                            bail!(
                                "{at}: product:{} 的 feature {name} 的 configure_options[{key}] \
                                 与产品的 configure 参数冲突；同一个选项只能选一种写法",
                                self.name
                            );
                        }
                    }
                    for artifact in &feature.artifacts {
                        if artifact.contains("{tree}") || artifact.contains("{dep:") {
                            bail!(
                                "{at}: product:{} 的 feature {name} 的 artifacts 只支持 \
                                 {{name}} 占位符：{artifact}",
                                self.name
                            );
                        }
                        check_relative(
                            artifact,
                            &format!("product:{} 的 feature {name} 的 artifacts", self.name),
                        )?;
                    }
                    for command in &feature.verify {
                        if command.trim().is_empty() {
                            bail!(
                                "{at}: product:{} 的 feature {name} 的 verify 里有空命令",
                                self.name
                            );
                        }
                    }
                    for series in &feature.requires.product {
                        if series.is_empty() {
                            bail!(
                                "{at}: product:{} 的 feature {name} 的 requires.product 里有空名字",
                                self.name
                            );
                        }
                    }
                    for (dep, lines) in &feature.requires.dep {
                        if !self.needs.iter().any(|need| need.slot() == dep) {
                            bail!(
                                "{at}: product:{} 的 feature {name} 的 requires.dep 里有 {dep}，\
                                 但它不在顶层 needs 里",
                                self.name
                            );
                        }
                        if lines.is_empty() || lines.iter().any(|line| line.is_empty()) {
                            bail!(
                                "{at}: product:{} 的 feature {name} 的 requires.dep[{dep}] \
                                 里有空线",
                                self.name
                            );
                        }
                    }
                    for command in &feature.requires.commands {
                        if command.is_empty() {
                            bail!(
                                "{at}: product:{} 的 feature {name} 的 requires.commands \
                                 里有空名字",
                                self.name
                            );
                        }
                    }
                    if feature
                        .requires
                        .platform
                        .as_deref()
                        .is_some_and(|expr| expr.trim().is_empty())
                    {
                        bail!(
                            "{at}: product:{} 的 feature {name} 的 requires.platform 不能为空",
                            self.name
                        );
                    }
                    if feature
                        .requires
                        .thread_safety
                        .as_deref()
                        .is_some_and(|value| value.trim().is_empty())
                    {
                        bail!(
                            "{at}: product:{} 的 feature {name} 的 requires.thread_safety 不能为空",
                            self.name
                        );
                    }
                    validate_configure_options(
                        &at.to_string(),
                        &format!("product:{} 的 feature {name}", self.name),
                        &feature.configure,
                        &feature.configure_options,
                    )?;
                }
                if self.version.is_empty() {
                    bail!("{at}: product:{} 缺少 version", self.name);
                }
                // 没有源码包的产品（如 FrankenPHP）由上游工具自己取源码，url 为空。
                // 没有 bundled 组件、也没有声明挂载方式时，profile.modes 可以为空。
                if let Some(toolchain) = &self.toolchain {
                    toolchain.validate(&at.to_string())?;
                }
                self.profile.validate(&at.to_string())?;
                if self.profile.modes.is_empty() && !self.bundled.is_empty() {
                    bail!("{at}: product:{} 的 profile.modes 不能为空", self.name);
                }
                for mode in self.profile.modes.keys() {
                    if mode.is_empty() {
                        bail!("{at}: product:{} 的 profile.modes 里有空名字", self.name);
                    }
                }
                for (source, mode) in &self.profile.defaults {
                    if source != "bundled" && source != "external" {
                        bail!(
                            "{at}: product:{} 的 profile.defaults 键 {source} 不合法，\
                             只能是 bundled 或 external",
                            self.name
                        );
                    }
                    if !self.profile.modes.contains_key(mode) {
                        bail!(
                            "{at}: product:{} 的 profile.defaults.{source}={mode} 不在 profile.modes 里",
                            self.name
                        );
                    }
                }
                if let Some(backup) = &self.profile.backup {
                    backup.validate(&at.to_string())?;
                }
                for mode in self.profile.register.keys() {
                    if !self.profile.modes.contains_key(mode) {
                        bail!(
                            "{at}: product:{} 的 profile.register.{mode} 不在 profile.modes 里",
                            self.name
                        );
                    }
                }
                match self.profile.audit.as_str() {
                    "" | "none" | "php-config-m4" | "configure-help" => {}
                    other => bail!(
                        "{at}: product:{} 的 profile.audit={other} 不合法\
                         （只支持 php-config-m4 / configure-help / none）",
                        self.name
                    ),
                }
                let mut seen = BTreeSet::new();
                for name in &self.bundled {
                    if name.is_empty() {
                        bail!("{at}: product:{} 的 bundled 里有空名字", self.name);
                    }
                    if !seen.insert(name.clone()) {
                        bail!("{at}: product:{} 的 bundled 重复: {name}", self.name);
                    }
                }
                for (name, flag) in &self.bundled_disable {
                    if !seen.contains(name) {
                        bail!(
                            "{at}: product:{} 的 bundled_disable 里有非内置组件 {name}",
                            self.name
                        );
                    }
                    if flag.contains(char::is_whitespace)
                        || !(flag.starts_with("--without-") || flag.starts_with("--disable-"))
                    {
                        bail!(
                            "{at}: product:{} 的 bundled_disable[{name}] 必须是单个 \
                             --without-* 或 --disable-* 参数",
                            self.name
                        );
                    }
                }
                for (key, value) in &self.profile.env {
                    if key.is_empty() {
                        bail!("{at}: product:{} 的 profile.env 里有空名字", self.name);
                    }
                    if value.is_empty() {
                        bail!("{at}: product:{} 的 profile.env[{key}] 是空的", self.name);
                    }
                }
            }
        }
        self.check_ignored(&at)?;
        validate_runtime_ignore(&self.runtime_ignore, &at.to_string(), self.kind.as_str())?;
        Ok(())
    }

    /// Dep / 非预编译 Tool / Product 必须有 Build Flow，并按 Flow 校验声明。
    fn require_build(&self, at: &std::path::Display<'_>) -> Result<()> {
        let Some(flow) = &self.build else {
            bail!(
                "{at}: {}:{} 缺少 build；用 autoconf(...) / cmake(...) / meson(...) / script(...) 声明构建方式",
                self.kind.as_str(),
                self.name
            );
        };
        match flow {
            crate::flow::BuildFlow::Autoconf(flow) => {
                if flow.script.trim().is_empty() {
                    bail!(
                        "{at}: {}:{} 的 build.autoconf.script 不能为空",
                        self.kind.as_str(),
                        self.name
                    );
                }
            }
            crate::flow::BuildFlow::Cmake(flow) => {
                if flow.build_dir.trim().is_empty() {
                    bail!(
                        "{at}: {}:{} 的 build.cmake.build_dir 不能为空",
                        self.kind.as_str(),
                        self.name
                    );
                }
                if !flow.build_dir.starts_with("{build}/") {
                    bail!(
                        "{at}: {}:{} 的 build.cmake.build_dir={} 必须位于 {{build}} 下，且不能是源码目录本身",
                        self.kind.as_str(),
                        self.name,
                        flow.build_dir
                    );
                }
                if !self.tools.iter().any(|tool| tool.name == "cmake")
                    && !self.profile.tools.iter().any(|tool| tool.name == "cmake")
                {
                    bail!(
                        "{at}: {}:{} 使用 cmake flow，tools 里必须声明 \"cmake\"",
                        self.kind.as_str(),
                        self.name
                    );
                }
            }
            crate::flow::BuildFlow::Meson(flow) => {
                if !flow.build_dir.starts_with("{build}/") {
                    bail!(
                        "{at}: {}:{} 的 build.meson.build_dir={} 必须位于 {{build}} 下，且不能是源码目录本身",
                        self.kind.as_str(),
                        self.name,
                        flow.build_dir
                    );
                }
                for tool in ["meson", "ninja"] {
                    if !self.tools.iter().any(|item| item.name == tool)
                        && !self.profile.tools.iter().any(|item| item.name == tool)
                    {
                        bail!(
                            "{at}: {}:{} 使用 meson flow，tools 里必须声明 \"{tool}\"",
                            self.kind.as_str(),
                            self.name
                        );
                    }
                }
                for (field, items) in [
                    ("prepare", &flow.prepare),
                    ("targets", &flow.targets),
                    ("install_tags", &flow.install_tags),
                ] {
                    if items.iter().any(|item| item.trim().is_empty()) {
                        bail!(
                            "{at}: {}:{} 的 build.meson.{field} 里有空项",
                            self.kind.as_str(),
                            self.name
                        );
                    }
                }
            }
            crate::flow::BuildFlow::Script(_) => {}
        }
        self.validate_build_types(flow, at)?;
        Ok(())
    }

    /// shared / static 声明只用于 dep；参数和产物不能为空。
    fn validate_build_types(
        &self,
        flow: &crate::flow::BuildFlow,
        at: &std::path::Display<'_>,
    ) -> Result<()> {
        for name in ["shared", "static"] {
            let Some(kind) = flow.build_type(name) else {
                continue;
            };
            if self.kind != Kind::Dep {
                bail!(
                    "{at}: {}:{} 不允许声明 build.{name}；库形态只用于 dep",
                    self.kind.as_str(),
                    self.name
                );
            }
            if kind.artifacts.is_empty() {
                bail!("{at}: dep:{} 的 build.{name} 没有声明 artifacts", self.name);
            }
            for (field, args) in [("on", &kind.on), ("off", &kind.off)] {
                for arg in args {
                    if arg.trim().is_empty() {
                        bail!("{at}: dep:{} 的 build.{name}.{field} 里有空参数", self.name);
                    }
                }
            }
        }
        Ok(())
    }

    /// dep 的 `constraints`：`when` 只能写自己的 variant / feature，`fact.unit` 固定 `self`。
    fn validate_dep_constraints(&self, at: &std::path::Display<'_>) -> Result<()> {
        let name = &self.name;
        let mut ids = BTreeSet::new();
        for rule in &self.constraints {
            let id = &rule.id;
            if id.is_empty() {
                bail!("{at}: dep:{name} 的 constraints 里有空 id");
            }
            if !ids.insert(id.clone()) {
                bail!("{at}: dep:{name} 的约束 id 重复：{id}");
            }
            if !rule.when.mode.is_empty() {
                bail!(
                    "{at}: dep:{name} 的约束 {id} 不能写 when.mode（只有组件有 mode）；dep 写 when.variant / when.feature"
                );
            }
            if rule.when.variant.is_empty() && rule.when.feature.is_empty() {
                bail!("{at}: dep:{name} 的约束 {id} 缺少 when.variant 或 when.feature");
            }
            if !rule.when.variant.is_empty()
                && !matches!(rule.when.variant.as_str(), "shared" | "static")
            {
                bail!(
                    "{at}: dep:{name} 的约束 {id} 的 when.variant={} 不合法，只能是 shared 或 static",
                    rule.when.variant
                );
            }
            if !rule.when.feature.is_empty() && !self.features.contains_key(&rule.when.feature) {
                bail!(
                    "{at}: dep:{name} 的约束 {id} 的 when.feature={} 不是它声明的 feature",
                    rule.when.feature
                );
            }
            if rule.fact.unit != "self" {
                bail!(
                    "{at}: dep:{name} 的约束 {id} 的 fact.unit 必须是 self（当前是 {:?}）",
                    rule.fact.unit
                );
            }
            if !rule.fact.thread_safety.is_empty() {
                bail!(
                    "{at}: dep:{name} 的约束 {id} 不能写 fact.thread_safety（只有组件能约束父产品线程模型）"
                );
            }
            let link = !rule.fact.dep.is_empty() || !rule.fact.variant.is_empty();
            let feature = !rule.fact.feature.is_empty() || rule.fact.enabled.is_some();
            match (link, feature) {
                (true, true) => bail!(
                    "{at}: dep:{name} 的约束 {id} 的 fact 不能同时写 dep/variant 和 feature/enabled"
                ),
                (false, false) => bail!(
                    "{at}: dep:{name} 的约束 {id} 的 fact 要写 dep + variant 或 feature + enabled"
                ),
                (true, false) => {
                    if rule.fact.dep.is_empty()
                        || !matches!(rule.fact.variant.as_str(), "shared" | "static")
                    {
                        bail!(
                            "{at}: dep:{name} 的约束 {id} 的 fact 要同时写 dep 和 variant（shared / static）"
                        );
                    }
                    let in_needs = self.needs.iter().any(|need| need.slot() == rule.fact.dep)
                        || self
                            .features
                            .values()
                            .any(|f| f.needs.iter().any(|need| need.slot() == rule.fact.dep));
                    if !in_needs {
                        bail!(
                            "{at}: dep:{name} 的约束 {id} 的 fact.dep={} 不在它的 needs 或 feature needs 里",
                            rule.fact.dep
                        );
                    }
                }
                (false, true) => {
                    if rule.fact.feature.is_empty() || rule.fact.enabled.is_none() {
                        bail!("{at}: dep:{name} 的约束 {id} 的 fact 要同时写 feature 和 enabled");
                    }
                    if !self.features.contains_key(&rule.fact.feature) {
                        bail!(
                            "{at}: dep:{name} 的约束 {id} 的 fact.feature={} 不是它声明的 feature",
                            rule.fact.feature
                        );
                    }
                }
            }
        }
        Ok(())
    }

    fn reject_product_fields(&self, at: &std::path::Display<'_>) -> Result<()> {
        let kind = self.kind.as_str();
        if !self.bundled.is_empty() || !self.bundled_disable.is_empty() {
            bail!("{at}: {kind}:{} 不允许 bundled/bundled_disable", self.name);
        }
        if !self.components.is_empty() || !self.profile.is_empty() {
            bail!("{at}: {kind}:{} 不允许产品字段", self.name);
        }
        if !self.modes.is_empty() || !self.source.is_empty() || !self.product.is_empty() {
            bail!("{at}: {kind}:{} 不允许组件字段", self.name);
        }
        if self.kind != Kind::Dep && !self.constraints.is_empty() {
            bail!("{at}: {kind}:{} 不允许 constraints", self.name);
        }
        if !self.configure_options.is_empty() {
            bail!(
                "{at}: {kind}:{} 不允许 configure_options（只写在产品 recipe）",
                self.name
            );
        }
        if let Some(toolchain) = &self.toolchain {
            toolchain.validate_check_only(&at.to_string(), &format!("{kind}:{}", self.name))?;
        }
        Ok(())
    }

    fn check_ignored(&self, at: &std::path::Display<'_>) -> Result<()> {
        for (option, reason) in &self.ignored {
            if !option.starts_with("--") {
                bail!(
                    "{at}: {}:{} 的 ignored key {option} 必须是 --enable-* / --with-* 形式的选项",
                    self.kind.as_str(),
                    self.name
                );
            }
            if reason.trim().is_empty() {
                bail!(
                    "{at}: {}:{} 的 ignored[{option}] 需要写理由",
                    self.kind.as_str(),
                    self.name
                );
            }
        }
        Ok(())
    }
}

/// recipe 声明的一条版本线：支持哪些产品系列，以及依赖哪些线。
#[derive(Debug, Clone, Default)]
pub struct LineMeta {
    pub product: Vec<String>,
    /// 这条版本线的原生平台条件；空表示不限制。
    pub platform: Option<String>,
    pub deps: BTreeMap<String, Vec<String>>,
}

/// 第一阶段加载出来的 recipe 元数据，不需要构建上下文。
#[derive(Debug, Clone, Default)]
pub struct RecipeMeta {
    pub kind: Kind,
    pub name: String,
    /// recipe 文件路径；平台诊断的来源字段。
    pub source: PathBuf,
    /// 顶层 `PLATFORM` 的表达式；空表示不限制。
    pub platform: Option<String>,
    /// 产品的系列；组件为空。
    pub series: Option<String>,
    /// 产品的补丁号；只有 catalog 里没有该产品段时由 recipe 声明，其他为空。
    pub version: String,
    /// 组件所属的产品；产品 / 依赖库为空。
    pub product: Option<String>,
    /// 定义这个目标的 Package id；旧 recipes/ 路径为空。
    pub package_id: String,
    /// 是否为 Product Package 内置登记并带独立 Recipe 的组件；外部组件为 false。
    pub builtin: bool,
    pub lines: BTreeMap<String, LineMeta>,
    /// 产品系列 -> 该组件允许的依赖线（内置组件用，如 component:openssl）。
    pub product_lines: BTreeMap<String, Vec<String>>,
    /// 产品系列 -> 依赖名 -> 允许的依赖线；用于没有同名依赖的内置组件（如 gd）。
    pub product_dep_lines: BTreeMap<String, BTreeMap<String, Vec<String>>>,
    /// 产品 recipe 的 bundled 组件事实；其他 recipe 为空。
    pub bundled: Vec<String>,
    /// provider 声明：包线 -> 依赖槽 -> 能填的逻辑线；空表示不是 provider。
    pub provides: BTreeMap<String, BTreeMap<String, Vec<String>>>,
    /// 版本的来源段（source.toml 的段名）；默认等于包名。
    pub catalog: String,
    /// TARGET 声明的 Feature：名称 -> 需要绑定的依赖槽（feature 的 `needs`）。
    /// 产品、组件、依赖各按自己的 `features` 填；给跨系列校验当声明索引用。
    pub features: BTreeMap<String, Vec<String>>,
    /// 组件 TARGET 的 `dep_configure` 键：这个组件可集成的依赖名。
    pub dep_configure: Vec<String>,
    /// TARGET `needs` 里 `need()` 声明的来源集合：槽 -> 允许来源。
    /// 裸字符串不在这里（它们是 managed-only 简写，不进入来源维度）。
    pub need_sources: BTreeMap<String, Vec<String>>,
    /// 产品 TARGET 的 `domain` 段名；其他 recipe 为空。
    pub domain_sections: Vec<String>,
}

impl RecipeMeta {
    /// 平台诊断里的目标名：`component:swoole`、`product:php@8.5`。
    pub fn id(&self) -> String {
        match self.kind {
            Kind::Product => format!(
                "product:{}@{}",
                self.name,
                self.series.as_deref().unwrap_or_default()
            ),
            Kind::Tool => format!("tool:{}@{}", self.name, self.version),
            _ => format!("{}:{}", self.kind.as_str(), self.name),
        }
    }

    /// 带 `PROVIDES` 的 dep recipe。
    pub fn is_provider(&self) -> bool {
        self.kind == Kind::Dep && !self.provides.is_empty()
    }

    /// provider 只填一个依赖槽；返回这个名字。
    pub fn provider_slot(&self) -> Option<&str> {
        self.provides
            .values()
            .flat_map(|slots| slots.keys())
            .next()
            .map(String::as_str)
    }
}

/// 检查 Recipe 顶层 `PLATFORM`；不命中时用第 13 节模板报错。
pub fn check_recipe_platform(meta: &RecipeMeta, ctx: &PlatformContext) -> Result<()> {
    let Some(expr) = meta.platform.as_deref() else {
        return Ok(());
    };
    let decl = PlatformDecl::new(meta.source.display().to_string(), "PLATFORM", expr);
    if !ctx.eval(&decl, Scope::Recipe)? {
        bail!("{}", platform_false(&meta.id(), &decl, ctx));
    }
    Ok(())
}

/// 一条版本线的 `platform` 声明；没有声明时返回 `None`。
pub fn line_platform_decl(meta: &RecipeMeta, line: &str) -> Option<PlatformDecl> {
    let expr = meta.lines.get(line)?.platform.as_deref()?;
    Some(PlatformDecl::new(
        meta.source.display().to_string(),
        format!("LINES.{line}.platform"),
        expr,
    ))
}

/// 当前平台是否支持这条版本线。
pub fn line_supported(meta: &RecipeMeta, line: &str, ctx: &PlatformContext) -> Result<bool> {
    let Some(decl) = line_platform_decl(meta, line) else {
        return Ok(true);
    };
    ctx.eval(&decl, Scope::Recipe)
}

/// 版本线不支持当前平台时的统一报错。
pub fn line_unsupported(meta: &RecipeMeta, line: &str, ctx: &PlatformContext) -> anyhow::Error {
    match line_platform_decl(meta, line) {
        Some(decl) => anyhow::anyhow!(platform_false(&meta.id(), &decl, ctx)),
        None => anyhow::anyhow!("{} 的版本线 {line} 不支持当前平台", meta.id()),
    }
}

/// Feature 的 `requires.platform` 声明。
pub fn feature_platform_decl(target: &Target, name: &str, expr: &str) -> PlatformDecl {
    PlatformDecl::new(
        target.recipe.clone(),
        format!("features.{name}.requires.platform"),
        expr,
    )
}

#[derive(Debug, Clone, Default, PartialEq, Eq, Serialize)]
pub struct ComponentSpec {
    pub mode: Option<String>,
    /// 依赖名 -> 转给该依赖的 feature 列表；`-名字` 表示显式关闭。
    pub deps: BTreeMap<String, Vec<String>>,
    /// PHP 组件依赖名 -> 转给该组件的 feature 列表；与 `deps` 分命名空间。
    pub component_deps: BTreeMap<String, Vec<String>>,
    /// `feature:[...]` 选中的组件自己的 feature；None 表示没写，
    /// Some(空) 表示显式关闭（用于关掉 bundle 默认值）。这里是求值后的集合，
    /// 供构建和 plan 使用；state / scheme 保存 `feature_expr`。
    pub features: Option<BTreeSet<String>>,
    /// 组件 feature 的表达式；在 bundle preset / state 上加减，`-*` 替换。
    #[serde(skip)]
    pub feature_expr: Option<crate::spec::FeatureExpr>,
    /// `version:6.2` 指定的版本线；只在这里记录，绑定在加载 recipe 前完成。
    pub version: Option<String>,
    /// 用户显式（State / CLI）的 mode，不含 Bundle 默认值；同步 State 用。
    #[serde(skip)]
    pub explicit_mode: Option<String>,
    /// 用户显式（State / CLI）的依赖转发，不含 Bundle 默认值；同步 State 用。
    #[serde(skip)]
    pub explicit_deps: BTreeMap<String, Vec<String>>,
    /// 用户显式（State / CLI）的组件转发，不含 Bundle 默认值；同步 State 用。
    #[serde(skip)]
    pub explicit_component_deps: BTreeMap<String, Vec<String>>,
    /// CLI 本次是否显式写了该组件的 Options。
    #[serde(skip)]
    pub explicit_dirty: bool,
}

/// 命令行 `--component` 里与版本线有关的最小信息，用于加载 recipe 之前解析绑定。
#[derive(Debug, Clone, Default)]
pub struct RawComponent {
    pub name: String,
    pub version: Option<String>,
}

/// 只解析组件 spec 的名字和 `version:`，不依赖 recipe。
///
/// 一个参数值里可以写多个组件（`;` 分隔），和重复传参等价。
pub fn preparse(specs: &[String]) -> Result<Vec<RawComponent>> {
    preparse_with(specs, true)
}

/// 一次只允许一个组件；`add` 用这个。
pub fn preparse_single(specs: &[String]) -> Result<Vec<RawComponent>> {
    preparse_with(specs, false)
}

/// 方案列表的预解析：一个 spec 里允许多个组件。
pub fn preparse_scheme(list: &str) -> Result<Vec<RawComponent>> {
    preparse_with(&[list.to_owned()], true)
}

fn preparse_with(specs: &[String], multiple: bool) -> Result<Vec<RawComponent>> {
    let mut out: Vec<RawComponent> = Vec::new();
    let mut seen: BTreeMap<String, ()> = BTreeMap::new();

    for text in specs {
        let chunks = component_spec_chunks(text)?;
        if !multiple && chunks.len() > 1 {
            bail!(
                "一次只能指定一个组件：{text} 里的 {} 是第二个组件名；\
                 多个组件请分多条命令",
                chunks[1]
            );
        }
        for chunk in chunks {
            let spec = spec::parse_spec(&chunk)?;
            if seen.insert(spec.name.clone(), ()).is_some() {
                bail!("组件 spec 里重复指定了组件 {}", spec.name);
            }
            let version = match spec.scalar("version") {
                Some(version) if !version.is_empty() => Some(version.to_owned()),
                Some(_) => bail!("组件 {} 的 version: 后面缺少版本线", spec.name),
                None => None,
            };
            out.push(RawComponent {
                name: spec.name,
                version,
            });
        }
    }
    Ok(out)
}

/// 一个命令行值里的组件 spec 文本。
///
/// `;` 是统一语法里的 Spec 分隔符；逗号仍按旧规则区分「新组件」和「上一个组件的
/// 选项」，保证 `install ... 'curl=...,gd=...'` 这类方案列表继续可读。
fn component_spec_chunks(text: &str) -> Result<Vec<String>> {
    let mut out: Vec<String> = Vec::new();
    for segment in split_top(text, ';')? {
        let segment = segment.trim();
        if segment.is_empty() {
            bail!("组件 spec {text} 里有空的片段");
        }
        let mut chunks: Vec<String> = Vec::new();
        for raw in split_top(segment, ',')? {
            let part = raw.trim();
            if part.is_empty() {
                bail!("组件 spec {text} 里有空的片段");
            }
            if is_component_option(part) {
                let Some(last) = chunks.last_mut() else {
                    bail!("组件 spec {text} 的第一个片段不能是 {part}");
                };
                last.push(',');
                last.push_str(part);
            } else {
                chunks.push(part.to_owned());
            }
        }
        out.extend(chunks);
    }
    Ok(out)
}

fn is_component_option(part: &str) -> bool {
    ["mode:", "dep:", "component:", "feature:", "version:"]
        .iter()
        .any(|prefix| part.starts_with(prefix))
}

/// 一条依赖的显式意图；和具体的版本绑定分开保存，互不覆盖。
#[derive(Debug, Clone, Default, PartialEq, Eq, Serialize)]
pub struct DepIntent {
    /// 依赖来源：managed / bundled / system。
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub source: Option<String>,
    /// 显式库形态：shared / static；None 表示按 link unit 自动推导。
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub variant: Option<String>,
    /// `[f1,-f2]`：依赖自己的开关。
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub features: Vec<String>,
    /// CLI 本次是否显式写了该依赖的 Options（用于清除 migrated 快照来源）。
    #[serde(skip)]
    pub explicit_dirty: bool,
}

impl DepIntent {
    pub fn is_empty(&self) -> bool {
        self.source.is_none() && self.variant.is_none() && self.features.is_empty()
    }
}

/// 命令行 `--component` 的选择结果。
#[derive(Debug, Clone, Default, Serialize)]
pub struct Selection {
    pub per_component: BTreeMap<String, ComponentSpec>,
    /// `--dep` 的依赖级意图，按依赖槽名索引。
    #[serde(default, skip_serializing_if = "BTreeMap::is_empty")]
    pub dep_intents: BTreeMap<String, DepIntent>,
}

/// 解析一份完整方案列表：`;` 分隔组件，逗号方案列表仍兼容。
pub fn parse_scheme(reg: &Registry, list: &str) -> Result<Selection> {
    if list.trim().is_empty() {
        return Ok(Selection::default());
    }
    Selection::parse(reg, &[list.to_owned()])
}

/// Package 路径第一遍解析：依赖目标可能要等 Feature needs 展开后才进入
/// Registry，因此 `dep:` 只检查组件契约和表达式语法，完整校验放到第二遍。
pub fn parse_scheme_lenient(reg: &Registry, list: &str) -> Result<Selection> {
    if list.trim().is_empty() {
        return Ok(Selection::default());
    }
    Selection::parse_lenient(reg, &[list.to_owned()])
}

impl Selection {
    /// 解析一组组件 spec；一个参数值里可以写多个组件（`;` 分隔），
    /// 和重复传参等价。
    pub fn parse(reg: &Registry, specs: &[String]) -> Result<Self> {
        let mut sel = Selection::default();
        for text in specs {
            for chunk in component_spec_chunks(text)? {
                sel.add_component(reg, &chunk, false)?;
            }
        }
        Ok(sel)
    }

    /// 供 Package 路径第一遍使用：`dep:` 引用的依赖可能尚未绑定，先跳过
    /// 依赖目标上的 feature / requires 校验。
    pub fn parse_lenient(reg: &Registry, specs: &[String]) -> Result<Self> {
        let mut sel = Selection::default();
        for text in specs {
            for chunk in component_spec_chunks(text)? {
                sel.add_component(reg, &chunk, true)?;
            }
        }
        Ok(sel)
    }

    fn add_component(&mut self, reg: &Registry, text: &str, lenient: bool) -> Result<()> {
        let parsed = spec::parse_spec(text)?;
        let name = parsed.name.clone();
        if self.per_component.contains_key(&name) {
            bail!("组件 spec 里重复指定了组件 {name}");
        }
        let component = reg.component(&name)?;
        if let Some(bare) = &parsed.bare {
            if bare.is_empty() {
                bail!("组件 {name} 的选项是空的");
            }
            bail!(
                "组件 {name} 里未知选项 {bare}\
                 （只支持 mode: / dep: / component: / feature: / version:）"
            );
        }

        let mut component_spec = ComponentSpec::default();
        for attr in &parsed.attributes {
            match attr.key.as_str() {
                "mode" => {
                    let SpecValue::Scalar(m) = &attr.value else {
                        bail!("组件 {name} 的 mode: 只接受一个值");
                    };
                    if !component.modes.iter().any(|mode| mode == m) {
                        bail!(
                            "component:{name} 契约不支持 mode:{m}（支持：{}）",
                            component.modes.join(",")
                        );
                    }
                    reg.product_mode(component, m)?;
                    component_spec.mode = Some(m.clone());
                }
                "dep" => {
                    let SpecValue::DepFeatures {
                        name: dep_name,
                        features,
                    } = &attr.value
                    else {
                        bail!("component:{name} 的 dep: 写法不完整：{}", attr.render());
                    };
                    let (dep, features) = if lenient {
                        parse_dep_spec(component, dep_name, features)?
                    } else {
                        parse_dep(reg, component, dep_name, features)?
                    };
                    if component_spec.deps.insert(dep.clone(), features).is_some() {
                        bail!("组件 {name} 里重复指定了 dep:{dep}");
                    }
                }
                "component" => {
                    let SpecValue::ComponentFeatures {
                        name: dep_name,
                        features,
                    } = &attr.value
                    else {
                        bail!(
                            "component:{name} 的 component: 写法不完整：{}",
                            attr.render()
                        );
                    };
                    let (dep, features) = if lenient {
                        parse_component_dep_spec(component, dep_name, features)?
                    } else {
                        parse_component_dep(reg, component, dep_name, features)?
                    };
                    if component_spec
                        .component_deps
                        .insert(dep.clone(), features)
                        .is_some()
                    {
                        bail!("组件 {name} 里重复指定了 component:{dep}");
                    }
                }
                "feature" => {
                    let SpecValue::List(items) = &attr.value else {
                        bail!(
                            "component:{name} 的 feature: 后面必须写方括号，例如 feature:[argon2]"
                        );
                    };
                    let expr = crate::spec::FeatureExpr::from_list(items).map_err(|err| {
                        anyhow!("component:{name} 的 feature 表达式不合法：{err}")
                    })?;
                    for feature in &expr.on {
                        if !component.features.contains_key(feature) {
                            let available: Vec<&str> =
                                component.features.keys().map(String::as_str).collect();
                            let hint = if available.is_empty() {
                                "无".to_owned()
                            } else {
                                available.join(", ")
                            };
                            bail!("component:{name} 没有 feature {feature}（可用：{hint}）");
                        }
                        require_feature_available(reg, component, feature)?;
                    }
                    for feature in &expr.off {
                        if !component.features.contains_key(feature) {
                            let available: Vec<&str> =
                                component.features.keys().map(String::as_str).collect();
                            let hint = if available.is_empty() {
                                "无".to_owned()
                            } else {
                                available.join(", ")
                            };
                            bail!("component:{name} 没有 feature {feature}（可用：{hint}）");
                        }
                    }
                    component_spec.features = Some(expr.on.clone());
                    component_spec.feature_expr = Some(expr);
                }
                "version" => {
                    let SpecValue::Scalar(version) = &attr.value else {
                        bail!("组件 {name} 的 version: 只接受一个版本线");
                    };
                    if version.is_empty() {
                        bail!("组件 {name} 的 version: 后面缺少版本线");
                    }
                    component_spec.version = Some(version.clone());
                }
                other => bail!(
                    "组件 {name} 里未知选项 {other}\
                     （只支持 mode: / dep: / component: / feature: / version:）"
                ),
            }
        }

        self.per_component.insert(name, component_spec);
        Ok(())
    }

    /// 把 `--dep` 的依赖级意图并进本次选择；在 recipe 加载后调用。
    pub fn apply_dep_specs(
        &mut self,
        reg: &Registry,
        specs: &[crate::lock::DepSpec],
    ) -> Result<()> {
        for spec in specs {
            let source = reg.dep_source(&spec.name);
            if source != DepSource::Managed {
                if !spec.features.is_empty() {
                    bail!(
                        "--dep {} 指定了 feature，但来源是 {source}；\
                         feature 只对 phprt 构建的依赖有意义",
                        spec.name
                    );
                }
                if spec.variant.is_some() {
                    bail!(
                        "--dep {} 指定了 variant，但来源是 {source}；\
                         变体只对 phprt 构建的依赖有意义",
                        spec.name
                    );
                }
            }
            if let Some(dep) = reg.get(&format!("dep:{}", spec.name)) {
                let expr = crate::spec::FeatureExpr::parse(&spec.features)
                    .map_err(|err| anyhow!("--dep {} 的 feature 表达式不合法：{err}", spec.name))?;
                for feature in &expr.on {
                    if !dep.features.contains_key(feature) {
                        bail!("dep:{} 契约没有 feature {feature}", spec.name);
                    }
                    require_feature_available(reg, dep, feature)?;
                }
                for feature in &expr.off {
                    if !dep.features.contains_key(feature) {
                        bail!("dep:{} 契约没有 feature {feature}", spec.name);
                    }
                }
            }
            let intent = self.dep_intents.entry(spec.name.clone()).or_default();
            let dirty =
                spec.source.is_some() || !spec.features.is_empty() || spec.variant.is_some();
            if spec.source.is_some() {
                intent.source = spec.source.clone();
            }
            if !spec.features.is_empty() {
                intent.features = spec.features.clone();
            }
            if spec.variant.is_some() {
                intent.variant = spec.variant.clone();
            }
            if dirty {
                intent.explicit_dirty = true;
            }
        }
        Ok(())
    }

    pub fn mode_of(&self, component: &Target) -> String {
        self.per_component
            .get(&component.name)
            .and_then(|s| s.mode.clone())
            .unwrap_or_else(|| component.default_mode.clone())
    }

    pub fn deps_of<'a>(
        &'a self,
        component: &Target,
    ) -> impl Iterator<Item = (&'a String, &'a Vec<String>)> + 'a {
        self.per_component
            .get(&component.name)
            .map(|s| s.deps.iter())
            .into_iter()
            .flatten()
    }

    pub fn component_deps_of<'a>(
        &'a self,
        component: &Target,
    ) -> impl Iterator<Item = (&'a String, &'a Vec<String>)> + 'a {
        self.per_component
            .get(&component.name)
            .map(|s| s.component_deps.iter())
            .into_iter()
            .flatten()
    }

    /// 选中的组件 feature；None 表示没写，Some(空) 表示显式关闭。
    pub fn features_of(&self, component: &Target) -> Option<&BTreeSet<String>> {
        self.per_component
            .get(&component.name)
            .and_then(|s| s.features.as_ref())
    }

    /// 本次选择给各 dep 带来的 feature 表达式 token。
    ///
    /// 组件的 `dep:NAME[...]` 和产品 `deps` 是请求：只在 base 上加减；`--dep` /
    /// state 是依赖自己的表达式，`-*` 时替换。这里先把所有组件的请求合成
    /// 一个 delta，再让 state / CLI 表达式最后合成，保证显式选择优先。
    pub fn features(&self, reg: &Registry) -> BTreeMap<String, Vec<String>> {
        let mut deltas: BTreeMap<String, crate::spec::FeatureExpr> = BTreeMap::new();
        let mut components: Vec<&Target> = reg.of_kind(Kind::Component).collect();
        components.sort_by(|left, right| left.name.cmp(&right.name));
        for component in components {
            for (dep, feats) in self.deps_of(component) {
                if !component.dep_configure.contains_key(dep) {
                    continue;
                }
                let delta = crate::spec::FeatureExpr::parse(feats).unwrap_or_default();
                deltas.entry(dep.clone()).or_default().merge_request(&delta);
            }
        }

        let mut names: BTreeSet<String> = deltas.keys().cloned().collect();
        names.extend(self.dep_intents.keys().cloned());
        let mut out = BTreeMap::new();
        for dep in names {
            let mut expr = deltas.get(&dep).cloned().unwrap_or_default();
            if let Some(intent) = self.dep_intents.get(&dep) {
                let user = crate::spec::FeatureExpr::parse(&intent.features).unwrap_or_default();
                expr = expr.compose(&user);
            }
            if expr.is_unset() {
                continue;
            }
            out.insert(dep, expr.to_tokens());
        }
        out
    }
}

/// 把各组件 `component:NAME[...]` 的请求应用到目标组件的 feature 集合。
///
/// 转发请求是 delta：作用于目标组件的 Bundle 默认值；目标组件自己的 State / CLI
/// feature 表达式按现有优先级在其后合成（`-*` 时替换转发请求）。
pub fn apply_component_forwarding(
    reg: &Registry,
    preset: &Selection,
    names: &[String],
    sel: &mut Selection,
) -> Result<()> {
    let mut requests: BTreeMap<String, crate::spec::FeatureExpr> = BTreeMap::new();
    for name in names {
        let component = reg.component(name)?;
        let Some(spec) = sel.per_component.get(name) else {
            continue;
        };
        for (target, feats) in &spec.component_deps {
            if !component.component_configure.contains_key(target) {
                continue;
            }
            let delta = crate::spec::FeatureExpr::parse(feats).map_err(|err| {
                anyhow!("component:{name} 的 component:{target} 的 feature 表达式不合法：{err}")
            })?;
            requests
                .entry(target.clone())
                .or_default()
                .merge_request(&delta);
        }
    }
    for (target, request) in requests {
        if !names.iter().any(|name| name == &target) {
            continue;
        }
        let component = reg.component(&target)?;
        for f in &request.on {
            if !component.features.contains_key(f) {
                bail!("组件 component:{target} 没有 feature {f}");
            }
            require_feature_available(reg, component, f)?;
        }
        for f in &request.off {
            if !component.features.contains_key(f) {
                bail!("组件 component:{target} 没有 feature {f}");
            }
        }
        let Some(spec) = sel.per_component.get_mut(&target) else {
            continue;
        };
        let mut base: Vec<String> = preset
            .per_component
            .get(&target)
            .and_then(|preset| preset.features.as_ref())
            .map(|set| set.iter().cloned().collect())
            .unwrap_or_default();
        base.sort();
        base.dedup();
        let user = spec.feature_expr.clone().unwrap_or_default();
        let combined = request.compose(&user);
        let evaluated = combined.eval(&base);
        spec.features = Some(evaluated.into_iter().collect());
    }
    Ok(())
}

/// 选中的组件如果声明了组件转发，目标组件必须已由 needs 带入本次方案。
///
/// 显式（State / CLI）转发目标未进入方案时报错；Bundle 默认转发目标未进入
/// 方案时告警并丢弃，不把可选的组件依赖变成硬依赖。
pub fn validate_component_forwarding(
    reg: &Registry,
    names: &[String],
    sel: &mut Selection,
) -> Result<()> {
    for name in names {
        let component = reg.component(name)?;
        let Some(spec) = sel.per_component.get_mut(name) else {
            continue;
        };
        let mut dropped = Vec::new();
        for target in spec.component_deps.keys() {
            if !component.component_configure.contains_key(target)
                || names.iter().any(|item| item == target)
            {
                continue;
            }
            if spec.explicit_component_deps.contains_key(target) {
                bail!(
                    "component:{name} 的 component:{target} 需要依赖组件 component:{target} 进入方案；\
                     请同时选中对应 feature 或去掉该转发"
                );
            }
            eprintln!(
                "注意: component:{name} 的默认 component:{target} 转发已丢弃：依赖组件未进入方案"
            );
            dropped.push(target.clone());
        }
        for target in dropped {
            spec.component_deps.remove(&target);
        }
    }
    Ok(())
}

/// `dep:NAME` 或 `dep:NAME[f1,-f2]`；名字是依赖名，方括号里的 feature 转给该依赖，
/// 前缀 `-` 表示把这个 feature 关掉（包括 bundle 默认值）。
fn parse_dep_spec(
    component: &Target,
    name: &str,
    list: &[String],
) -> Result<(String, Vec<String>)> {
    if name.is_empty() {
        bail!("component:{} 的 dep: 后面缺少依赖名", component.name);
    }
    if !component.dep_configure.contains_key(name) {
        let available: Vec<&str> = component.dep_configure.keys().map(String::as_str).collect();
        let hint = if available.is_empty() {
            "无".to_owned()
        } else {
            available.join(", ")
        };
        bail!(
            "component:{} 没有依赖集成 {name}（可写：{hint}）；\
             需要在 recipe 的 dep_configure 里声明",
            component.name
        );
    }
    let expr = crate::spec::FeatureExpr::parse(list).map_err(|err| {
        anyhow!(
            "component:{} 的 dep:{name} 的 feature 表达式不合法：{err}",
            component.name
        )
    })?;
    Ok((name.to_owned(), expr.to_tokens()))
}

fn parse_dep(
    reg: &Registry,
    component: &Target,
    name: &str,
    list: &[String],
) -> Result<(String, Vec<String>)> {
    let (name, tokens) = parse_dep_spec(component, name, list)?;
    let dep = reg
        .get(&format!("dep:{name}"))
        .ok_or_else(|| match reg.dep_line_hint(&name) {
            Some(hint) => anyhow!(
                "component:{} 的 dep:{name} 没有绑定版本线；{hint}",
                component.name
            ),
            None => anyhow!(
                "component:{} 的 dep:{name} 指向不存在的依赖",
                component.name
            ),
        })?;
    let expr = crate::spec::FeatureExpr::parse(&tokens).map_err(|err| {
        anyhow!(
            "component:{} 的 dep:{name} 的 feature 表达式不合法：{err}",
            component.name
        )
    })?;
    for f in &expr.on {
        if !dep.features.contains_key(f) {
            bail!("dep:{} 契约没有 feature {f}", dep.name);
        }
        // 关闭一个本来就不选的 feature 不需要它的宿主命令；
        // 只有真正启用时才检查 requires.commands。
        require_feature_available(reg, dep, f)?;
    }
    for f in &expr.off {
        if !dep.features.contains_key(f) {
            bail!("dep:{} 契约没有 feature {f}", dep.name);
        }
    }
    Ok((name, tokens))
}

/// `component:NAME` 或 `component:NAME[f1,-f2]`：把 feature 表达式转给 PHP 组件依赖。
fn parse_component_dep_spec(
    component: &Target,
    name: &str,
    list: &[String],
) -> Result<(String, Vec<String>)> {
    if name.is_empty() {
        bail!("component:{} 的 component: 后面缺少组件名", component.name);
    }
    if !component.component_configure.contains_key(name) {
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
            "component:{} 没有组件依赖集成 component:{name}（可写：{hint}）；\
             需要在 recipe 的 component_configure 里声明",
            component.name
        );
    }
    let expr = crate::spec::FeatureExpr::parse(list).map_err(|err| {
        anyhow!(
            "component:{} 的 component:{name} 的 feature 表达式不合法：{err}",
            component.name
        )
    })?;
    Ok((name.to_owned(), expr.to_tokens()))
}

fn parse_component_dep(
    reg: &Registry,
    component: &Target,
    name: &str,
    list: &[String],
) -> Result<(String, Vec<String>)> {
    let (name, tokens) = parse_component_dep_spec(component, name, list)?;
    let target = reg.component(&name).map_err(|_| {
        anyhow!(
            "component:{} 的 component:{name} 指向不存在的组件",
            component.name
        )
    })?;
    let product = reg.product_any()?;
    if target.product != product.name {
        bail!(
            "component:{} 的 component:{name} 属于产品 {}，不能在 {} 的方案里引用",
            component.name,
            target.product,
            product.name
        );
    }
    let expr = crate::spec::FeatureExpr::parse(&tokens).map_err(|err| {
        anyhow!(
            "component:{} 的 component:{name} 的 feature 表达式不合法：{err}",
            component.name
        )
    })?;
    for f in &expr.on {
        if !target.features.contains_key(f) {
            bail!("组件 component:{name} 没有 feature {f}");
        }
        require_feature_available(reg, target, f)?;
    }
    for f in &expr.off {
        if !target.features.contains_key(f) {
            bail!("组件 component:{name} 没有 feature {f}");
        }
    }
    Ok((name, tokens))
}

/// Feature 在当前环境的可用性。
///
/// 配置错误（recipe 引用了不存在的依赖、非法条件）走 `Err`；环境不满足走
/// `Unavailable` 并带上原因，由调用方按来源决定报错还是跳过。
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum FeatureAvailability {
    Available,
    Unavailable { reason: String },
}

/// `feature_available` 需要读取的求解环境；正常路径由 `Registry` 提供，
/// 多阶段求解在尚未组装完整 Registry 时用当前已知目标提供同一视图。
pub(crate) trait FeatureLookup {
    fn lookup_product(&self) -> Result<&Target>;
    fn lookup_platform(&self) -> &PlatformContext;
    fn lookup_host(&self) -> &crate::host_commands::Env;
    fn lookup_dep_source(&self, slot: &str) -> DepSource;
    fn lookup_dep(&self, slot: &str) -> Option<&Target>;
}

impl FeatureLookup for Registry {
    fn lookup_product(&self) -> Result<&Target> {
        self.product_any()
    }

    fn lookup_platform(&self) -> &PlatformContext {
        &self.platform
    }

    fn lookup_host(&self) -> &crate::host_commands::Env {
        &self.host
    }

    fn lookup_dep_source(&self, slot: &str) -> DepSource {
        self.dep_source(slot)
    }

    fn lookup_dep(&self, slot: &str) -> Option<&Target> {
        self.get(&format!("dep:{slot}"))
    }
}

/// 用户显式选择（CLI / state）时的可用性检查：不可用直接报错。
pub(crate) fn require_feature_available(reg: &Registry, target: &Target, name: &str) -> Result<()> {
    match feature_available(reg, target, name)? {
        FeatureAvailability::Available => Ok(()),
        FeatureAvailability::Unavailable { reason } => bail!("{reason}"),
    }
}

/// 检查一个 feature 在当前产品系列和依赖线下是否可用。
pub(crate) fn feature_available(
    reg: &impl FeatureLookup,
    target: &Target,
    name: &str,
) -> Result<FeatureAvailability> {
    let Some(def) = target.features.get(name) else {
        return Ok(FeatureAvailability::Available);
    };
    let req = &def.requires;
    if req.product.is_empty()
        && req.dep.is_empty()
        && req.commands.is_empty()
        && req.platform.is_none()
        && req.thread_safety.is_none()
    {
        return Ok(FeatureAvailability::Available);
    }

    if let Some(required) = req.thread_safety.as_deref() {
        let product = reg.lookup_product()?;
        let current = product.selected_thread_safety.as_str();
        if current != required {
            let current = if current.is_empty() {
                "未选择"
            } else {
                current
            };
            return Ok(FeatureAvailability::Unavailable {
                reason: format!(
                    "{} 的 feature {name} 需要 thread_safety={required}，当前 {} 是 {current}（用 --thread-safety {required}）",
                    target.id(),
                    product.id()
                ),
            });
        }
    }

    if let Some(expr) = req.platform.as_deref() {
        let decl = feature_platform_decl(target, name, expr);
        let platform = reg.lookup_platform();
        if !platform.eval(&decl, Scope::Recipe)? {
            return Ok(FeatureAvailability::Unavailable {
                reason: platform_false(&target.id(), &decl, platform),
            });
        }
    }

    if !req.product.is_empty() {
        let product = reg.lookup_product()?;
        if !req.product.iter().any(|s| s == &product.series) {
            return Ok(FeatureAvailability::Unavailable {
                reason: format!(
                    "{} 的 feature {name} 需要产品系列 {}，当前 {}",
                    target.id(),
                    req.product.join(", "),
                    product.series
                ),
            });
        }
    }
    for (dep_name, lines) in &req.dep {
        let source = reg.lookup_dep_source(dep_name);
        if source != crate::recipe::DepSource::Managed {
            return Ok(FeatureAvailability::Unavailable {
                reason: format!(
                    "{} 的 feature {name} 需要 dep:{dep_name} 的 managed 绑定 {}，当前来源是 {source}",
                    target.id(),
                    lines.join(", ")
                ),
            });
        }
        let dep = reg.lookup_dep(dep_name).ok_or_else(|| {
            anyhow!(
                "{} 的 feature {name} 需要不存在的 dep:{dep_name}",
                target.id()
            )
        })?;
        let matched = lines
            .iter()
            .any(|l| l == &dep.line || (!dep.slot_line.is_empty() && l == &dep.slot_line));
        if !matched {
            let current = if dep.line.is_empty() {
                "未绑定".to_owned()
            } else if !dep.slot_line.is_empty() && dep.slot_line != dep.line {
                format!("{}（槽线 {}）", dep.line, dep.slot_line)
            } else {
                dep.line.clone()
            };
            return Ok(FeatureAvailability::Unavailable {
                reason: format!(
                    "{} 的 feature {name} 需要 dep:{dep_name} {}，当前 {current}",
                    target.id(),
                    lines.join(", ")
                ),
            });
        }
    }
    for command in &req.commands {
        if !crate::tools::on_path(command) {
            return Ok(FeatureAvailability::Unavailable {
                reason: crate::host_commands::feature_hint(
                    reg.lookup_host(),
                    &target.id(),
                    name,
                    command,
                ),
            });
        }
    }
    Ok(FeatureAvailability::Available)
}

pub(crate) fn split_top(s: &str, sep: char) -> Result<Vec<&str>> {
    let mut parts = Vec::new();
    let mut depth = 0usize;
    let mut start = 0usize;
    for (i, c) in s.char_indices() {
        match c {
            '[' => depth += 1,
            ']' => {
                if depth == 0 {
                    bail!("{s} 里有多余的 ]");
                }
                depth -= 1;
            }
            _ if c == sep && depth == 0 => {
                parts.push(&s[start..i]);
                start = i + c.len_utf8();
            }
            _ => {}
        }
    }
    if depth != 0 {
        bail!("{s} 里缺少 ]");
    }
    parts.push(&s[start..]);
    Ok(parts)
}

#[derive(Debug, Default)]
pub struct Registry {
    pub targets: BTreeMap<String, Target>,
    /// 宿主环境：feature 的 `requires.commands` 用它生成安装提示。
    pub host: crate::host_commands::Env,
    /// 当前平台的 Target + 发行版事实：recipe / feature 的平台条件都用它匹配。
    pub platform: crate::platform::PlatformContext,
    /// 工具名 -> 具名检查；来自 `packages/tools/<名字>/` 的 Recipe，含只能由系统提供的工具。
    pub host_tools: BTreeMap<String, BTreeMap<String, FeatureCheck>>,
    /// catalog 里每个依赖可用的版本线。只用于激活组件引用了未绑定依赖时的
    /// `--dep` 提示，不参与求解。
    pub dep_lines: BTreeMap<String, BTreeSet<String>>,
    /// 依赖槽 -> 本次生效的来源；只在 recipe 加载时从 ctx 注入。
    pub dep_sources: BTreeMap<String, DepSource>,
    /// 目标 id -> 本次生效的 Need 参数贡献（保留 base / feature 归属）。
    pub need_contributions: BTreeMap<String, Vec<NeedContribution>>,
}

impl Registry {
    pub fn from_targets(targets: impl IntoIterator<Item = Target>) -> Result<Self> {
        let mut map = BTreeMap::new();
        for t in targets {
            let id = t.id();
            if map.insert(id.clone(), t).is_some() {
                bail!("重复的目标 {id}");
            }
        }
        let reg = Self {
            targets: map,
            host: crate::host_commands::Env::default(),
            platform: PlatformContext::default(),
            host_tools: BTreeMap::new(),
            dep_lines: BTreeMap::new(),
            dep_sources: BTreeMap::new(),
            need_contributions: BTreeMap::new(),
        };
        reg.validate_refs()?;
        Ok(reg)
    }

    pub fn get(&self, id: &str) -> Option<&Target> {
        self.targets.get(id)
    }

    /// 依赖槽的生效来源；没注入时按 managed。
    pub fn dep_source(&self, slot: &str) -> DepSource {
        self.dep_sources
            .get(slot)
            .copied()
            .unwrap_or(DepSource::Managed)
    }

    /// 激活节点引用了没有绑定的依赖时，给 `--dep` 提示。
    ///
    /// 返回 `None` 表示 catalog 里没有这个名字，按拼写错误处理。
    pub fn dep_line_hint(&self, dep: &str) -> Option<String> {
        let lines = self.dep_lines.get(dep)?;
        if lines.is_empty() {
            return None;
        }
        Some(format!(
            "用 --dep {dep}=<线> 指定（可用：{}）",
            lines.iter().cloned().collect::<Vec<_>>().join(", ")
        ))
    }

    pub fn of_kind(&self, kind: Kind) -> impl Iterator<Item = &Target> {
        self.targets.values().filter(move |t| t.kind == kind)
    }

    /// 本次加载的产品；每次只允许一个。
    pub fn product_any(&self) -> Result<&Target> {
        let mut it = self.of_kind(Kind::Product);
        let first = it
            .next()
            .ok_or_else(|| anyhow!("recipes 里没有 product recipe"))?;
        if it.next().is_some() {
            bail!("当前一次只能加载一个产品");
        }
        Ok(first)
    }

    pub fn product(&self, name: &str) -> Result<&Target> {
        let product = self.product_any()?;
        if product.name != name {
            bail!("当前加载的产品是 {}，不是 {name}", product.name);
        }
        Ok(product)
    }

    pub fn component(&self, name: &str) -> Result<&Target> {
        self.get(&format!("component:{name}"))
            .ok_or_else(|| anyhow!("未知组件 component:{name}"))
    }

    /// 组件默认挂载方式：recipe 写了 `default_mode` 就用它，否则来自产品 profile 的
    /// defaults。
    pub fn default_mode(&self, component: &Target) -> Result<String> {
        if !component.default_mode.is_empty() {
            return Ok(component.default_mode.clone());
        }
        let product = self.product(&component.product)?;
        let mode = product
            .profile
            .defaults
            .get(&component.source)
            .ok_or_else(|| {
                anyhow!(
                    "产品 {} 的 profile.defaults 没有声明 {} 组件的默认挂载方式",
                    product.name,
                    component.source
                )
            })?;
        Ok(mode.clone())
    }

    /// 校验并返回产品 profile 里的挂载方式定义。
    pub fn product_mode<'a>(&'a self, component: &Target, mode: &str) -> Result<&'a ProfileMode> {
        let product = self.product(&component.product)?;
        product
            .profile
            .modes
            .get(mode)
            .ok_or_else(|| anyhow!("产品 {} 的 profile 没有挂载方式 {mode}", product.name))
    }

    pub fn resolve_name(&self, name: &str) -> Result<String> {
        if self.targets.contains_key(name) {
            return Ok(name.to_owned());
        }
        let matches: Vec<&String> = self
            .targets
            .keys()
            .filter(|id| {
                let Some((_, suffix)) = id.split_once(':') else {
                    return false;
                };
                suffix == name || suffix.split('@').next() == Some(name)
            })
            .collect();
        match matches.as_slice() {
            [] => bail!("未知目标 {name}"),
            [one] => Ok((*one).clone()),
            many => bail!(
                "目标名 {name} 有歧义，请写成 {}",
                many.iter()
                    .map(|s| s.as_str())
                    .collect::<Vec<_>>()
                    .join(" 或 ")
            ),
        }
    }

    /// 产品的依赖槽：产品自己的 needs、deps 的 key、产品 feature 的 needs。
    ///
    /// 组件约束的 `fact.unit = "parent"` 只允许指向这里；「registry 里恰好有同名
    /// dep」不算，只被别的组件带进来的依赖也不算。
    pub fn product_dep_slots(&self, product: &Target) -> BTreeSet<String> {
        let mut out: BTreeSet<String> = product
            .needs
            .iter()
            .map(|need| need.name().to_owned())
            .collect();
        out.extend(product.deps.keys().cloned());
        for feature in product.features.values() {
            out.extend(feature.needs.iter().map(|need| need.slot().to_owned()));
        }
        out
    }

    /// 只检查与依赖是否已绑定无关的声明结构。
    ///
    /// `needs` / `feature.needs` / `dep_configure` 指向的依赖是否已加载、已绑定，
    /// 由闭包解析（`src/plan.rs`）只对激活节点检查；未选中组件的声明不做运行时解析。
    fn validate_refs(&self) -> Result<()> {
        let mut rule_ids: BTreeMap<String, String> = BTreeMap::new();
        for t in self.targets.values() {
            for tool in &t.tools {
                if tool.name.is_empty() {
                    bail!("{} 的 tools 里有空名字", t.id());
                }
            }
            match t.kind {
                Kind::Product => {
                    for name in &t.components {
                        let id = format!("component:{name}");
                        let Some(component) = self.targets.get(&id) else {
                            bail!("{} 的 components 指向不存在的组件 {id}", t.id());
                        };
                        if component.product != t.name {
                            bail!("{id} 不属于产品 {}", t.name);
                        }
                    }
                    for name in &t.bundled {
                        let id = format!("component:{name}");
                        if let Some(component) = self.targets.get(&id)
                            && component.source != "bundled"
                        {
                            bail!("{} 的 bundled 里 {name} 不是 bundled 组件", t.id());
                        }
                    }
                    for mode in t.profile.modes.keys() {
                        t.profile.strategy(mode)?;
                    }
                }
                Kind::Component => {
                    let product = self.product(&t.product)?;
                    for mode in &t.modes {
                        self.product_mode(t, mode)?;
                    }
                    if !t.default_mode.is_empty() {
                        self.product_mode(t, &t.default_mode)?;
                        if !t.modes.iter().any(|m| m == &t.default_mode) {
                            bail!("{} 的默认挂载方式 {} 不在 modes 里", t.id(), t.default_mode);
                        }
                    }
                    if t.source == "bundled" && !product.bundled.contains(&t.name) {
                        bail!(
                            "{} 是 bundled，但产品 {} 的 bundled 列表里没有它",
                            t.id(),
                            product.name
                        );
                    }
                    let slots = self.product_dep_slots(product);
                    for rule in &t.constraints {
                        if let Some(prev) = rule_ids.insert(rule.id.clone(), t.name.clone()) {
                            bail!(
                                "component:{prev} 和 component:{} 的约束 id 重复：{}",
                                t.name,
                                rule.id
                            );
                        }
                        if !rule.fact.thread_safety.is_empty() {
                            let layer = crate::domain::for_product(product)?;
                            let Some(thread_safety) = layer.thread_safety() else {
                                bail!(
                                    "{} 的约束 {} 使用 fact.thread_safety={}，但产品 {} 没有 thread_safety 段",
                                    t.id(),
                                    rule.id,
                                    rule.fact.thread_safety,
                                    product.name
                                );
                            };
                            if !thread_safety
                                .support
                                .iter()
                                .any(|value| value == &rule.fact.thread_safety)
                            {
                                bail!(
                                    "{} 的约束 {} 的 fact.thread_safety={} 不在产品 {} 的 thread_safety.support 里（{}）",
                                    t.id(),
                                    rule.id,
                                    rule.fact.thread_safety,
                                    product.name,
                                    thread_safety.support.join(", ")
                                );
                            }
                        } else if !slots.contains(&rule.fact.dep) {
                            bail!(
                                "{} 的约束 {} 指向 dep:{}，但它不在产品 {} 的依赖槽里",
                                t.id(),
                                rule.id,
                                rule.fact.dep,
                                product.name
                            );
                        }
                    }
                }
                Kind::Dep => {}
                Kind::Tool => {
                    if t.needs.iter().any(|need| !need.is_empty()) {
                        bail!("{} 不允许 needs", t.id());
                    }
                }
            }
        }
        Ok(())
    }
}

fn source_record_json(line: &str, version: &str, url: &str, sha256: &str) -> serde_json::Value {
    serde_json::json!({
        "line": line,
        "version": version,
        "url": url,
        "sha256": sha256,
    })
}

#[allow(clippy::too_many_arguments)]
fn declaration_ctx(
    role: RecipeRole,
    package: &crate::package::Package,
    target_name: &str,
    product: Option<&str>,
    product_series: Option<&str>,
    product_version: Option<&str>,
    self_record: Option<&serde_json::Value>,
    host: &serde_json::Value,
    platform: &PlatformContext,
    lto: Option<bool>,
    compiler: &str,
) -> serde_json::Value {
    let mut map = serde_json::Map::new();
    map.insert("role".into(), serde_json::json!(role.as_str()));
    map.insert(
        "package".into(),
        serde_json::json!({
            "kind": package.kind.as_str(),
            "name": package.name,
            "id": package.id,
            "product": package.product,
        }),
    );
    map.insert("name".into(), serde_json::json!(target_name));
    if let Some(product) = product {
        map.insert("product".into(), serde_json::json!(product));
    }
    if let Some(series) = product_series {
        map.insert("product_series".into(), serde_json::json!(series));
    }
    if let Some(version) = product_version {
        map.insert("product_version".into(), serde_json::json!(version));
    }
    map.insert(
        "self".into(),
        self_record.cloned().unwrap_or(serde_json::Value::Null),
    );
    map.insert("host".into(), host.clone());
    map.insert(
        "platform".into(),
        serde_json::json!({
            "triple": platform.target.triple,
            "os": platform.os.id,
            "os_version": platform.os.version_id,
            "os_like": platform.os.id_like,
        }),
    );
    if let Some(lto) = lto {
        map.insert("lto".into(), serde_json::json!(lto));
    }
    map.insert("compiler".into(), serde_json::json!(compiler));
    serde_json::Value::Object(map)
}

const IDENTITY_SOURCE_FIELDS: &[&str] = &[
    "kind",
    "name",
    "product",
    "source",
    "version",
    "url",
    "sha256",
    "line",
    "series",
    "package",
    "catalog",
    "default_mode",
    "is_bundled",
];
const RESOLVED_FIELDS: &[&str] = &[
    "components",
    "selected_sections",
    "selected_features",
    "feature_verify",
    "selected_thread_safety",
    "extra_configure",
    "inputs",
    "variant",
];

/// 把 `needs` 列表里的组件目标拆到 `component_needs`。
///
/// Recipe 写作 `component("curl")`（defs.star 返回 `{"component": "curl"}`）。
/// `needs` 本身继续只承载 dep 槽：组件目标不参与 dep 绑定、来源分支和
/// `dep_configure`，两套依赖分开存储、在 plan 里再合并成构建顺序。
fn split_component_needs(at: &str, raw: &mut serde_json::Value) -> Result<()> {
    let Some(obj) = raw.as_object_mut() else {
        return Ok(());
    };
    split_needs_list(at, obj)?;
    if let Some(features) = obj.get_mut("features").and_then(|v| v.as_object_mut()) {
        for (name, feature) in features.iter_mut() {
            if let Some(feature) = feature.as_object_mut() {
                split_needs_list(&format!("{at}: feature {name}"), feature)?;
            }
        }
    }
    Ok(())
}

fn split_needs_list(at: &str, obj: &mut serde_json::Map<String, serde_json::Value>) -> Result<()> {
    if obj.contains_key("component_needs") {
        bail!("{at}: component_needs 是内部字段；组件目标请写在 needs 里的 component(\"名字\")");
    }
    let Some(items) = obj.get_mut("needs").and_then(|value| value.as_array_mut()) else {
        return Ok(());
    };
    let mut component_needs: Vec<String> = Vec::new();
    let mut dep_needs: Vec<serde_json::Value> = Vec::new();
    for item in std::mem::take(items) {
        let Some(map) = item.as_object() else {
            dep_needs.push(item);
            continue;
        };
        if !map.contains_key("component") {
            dep_needs.push(item);
            continue;
        }
        if map.len() != 1 {
            bail!("{at}: component(...) 只接受组件名，不能同时写其它字段");
        }
        let name = map
            .get("component")
            .and_then(|value| value.as_str())
            .unwrap_or_default()
            .trim();
        if name.is_empty() {
            bail!("{at}: component(...) 里的组件名不能为空");
        }
        if component_needs.iter().any(|item| item == name) {
            bail!("{at}: component_needs 重复声明了 {name}");
        }
        component_needs.push(name.to_owned());
    }
    *items = dep_needs;
    if !component_needs.is_empty() {
        obj.insert(
            "component_needs".to_owned(),
            serde_json::to_value(component_needs)?,
        );
    }
    Ok(())
}

fn parse_build_definition(
    path: &Path,
    role: RecipeRole,
    mut raw: serde_json::Value,
) -> Result<BuildDefinition> {
    let at = path.display();
    split_component_needs(&at.to_string(), &mut raw)?;
    let obj = raw
        .as_object()
        .ok_or_else(|| anyhow!("{at}: TARGET 必须返回 dict（BuildDefinition）"))?;
    for key in IDENTITY_SOURCE_FIELDS {
        if obj.contains_key(*key) {
            bail!(
                "{at}: Recipe 不能声明身份/源码字段 {key}；身份与源码由 Package/Source Index 提供"
            );
        }
    }
    for key in RESOLVED_FIELDS {
        if obj.contains_key(*key) {
            bail!("{at}: Recipe 不能声明选择/解析/执行字段 {key}");
        }
    }
    if obj.contains_key("requires") {
        bail!("{at}: 不允许顶层 requires；可用条件写到 feature.requires 或 domain 条目");
    }
    let definition: BuildDefinition = serde_json::from_value(raw)
        .with_context(|| format!("{at}: TARGET 不符合 BuildDefinition 声明结构"))?;
    definition.validate_role(role, path)?;
    Ok(definition)
}

#[allow(clippy::too_many_arguments)]
fn package_declaration(
    declarations: &DeclarationCache,
    defs: &str,
    role: RecipeRole,
    package: &crate::package::Package,
    recipe: &Path,
    target_name: &str,
    product: Option<&str>,
    product_series: Option<&str>,
    product_version: Option<&str>,
    self_record: Option<&serde_json::Value>,
    host: &serde_json::Value,
    platform: &PlatformContext,
) -> Result<BuildDefinition> {
    let record_str = |key: &str| {
        self_record
            .and_then(|value| value.get(key))
            .and_then(|value| value.as_str())
            .unwrap_or_default()
            .to_owned()
    };
    let lto = declarations.lto_for(role);
    let key = DeclarationKey {
        role,
        package_id: package.id.clone(),
        target: target_name.to_owned(),
        product: product.unwrap_or_default().to_owned(),
        product_series: product_series.unwrap_or_default().to_owned(),
        product_version: product_version.unwrap_or_default().to_owned(),
        line: record_str("line"),
        version: record_str("version"),
        url: record_str("url"),
        sha256: record_str("sha256"),
        lto,
        compiler: declarations.compiler().to_owned(),
    };
    if let Some(definition) = declarations.get(&key) {
        return Ok(definition);
    }
    let path = recipe;
    let src = fs::read_to_string(path).with_context(|| format!("读不到 {}", path.display()))?;
    let prelude = read_prelude(path)?;
    let ctx = declaration_ctx(
        role,
        package,
        target_name,
        product,
        product_series,
        product_version,
        self_record,
        host,
        platform,
        lto,
        declarations.compiler(),
    );
    let globals = Globals::standard();
    let dialect = Dialect::Standard;
    let raw = eval_target(
        path,
        defs,
        prelude.as_deref(),
        &src,
        &globals,
        &dialect,
        &ctx,
    )?;
    let definition = parse_build_definition(path, role, raw)?;
    declarations.insert(key, definition.clone());
    Ok(definition)
}

struct ResolvedMetadata {
    kind: Kind,
    name: String,
    version: String,
    url: String,
    sha256: String,
    product: String,
    source: String,
    line: String,
    series: String,
    package: String,
    catalog: String,
    platform: String,
    recipe: String,
}

fn resolved_from_definition(definition: BuildDefinition, meta: ResolvedMetadata) -> ResolvedTarget {
    let mut target = ResolvedTarget {
        kind: meta.kind,
        name: meta.name,
        version: meta.version,
        url: meta.url,
        sha256: meta.sha256,
        product: meta.product,
        source: meta.source,
        line: meta.line,
        series: meta.series,
        package: meta.package,
        catalog: meta.catalog,
        platform: meta.platform,
        recipe: meta.recipe,
        ..ResolvedTarget::default()
    };
    target.needs = definition.needs.clone();
    target.component_needs = definition.component_needs.clone();
    target.tools = definition.tools.clone();
    target.toolchain = definition.toolchain.clone();
    target.compiler_conflicts = definition.compiler_conflicts.clone();
    target.bundled = definition.bundled.clone();
    target.bundled_disable = definition.bundled_disable.clone();
    target.deps = definition.deps.clone();
    target.profile = definition.profile.clone();
    target.domain = definition.domain.clone();
    target.modes = definition.modes.clone();
    target.source_path = definition.source_path.clone();
    target.modules = definition.modules.clone();
    target.ini = definition.ini.clone();
    target.ini_lines = definition.ini_lines.clone();
    target.env = definition.env.clone();
    target.constraints = definition.constraints.clone();
    target.dep_configure = definition.dep_configure.clone();
    target.component_configure = definition.component_configure.clone();
    target.prepare = definition.prepare.clone();
    target.feature_checks = definition.feature_checks.clone();
    target.features = definition.features.clone();
    target.ignored = definition.ignored.clone();
    target.runtime_ignore = definition.runtime_ignore.clone();
    target.configure = definition.configure.clone();
    target.configure_options = definition.configure_options.clone();
    target.build = definition.build.clone();
    target.artifacts = definition.artifacts.clone();
    target.runtime_dirs = definition.runtime_dirs.clone();
    target.rebuild = definition.rebuild.clone();
    target.lto = definition.lto;
    target.ccwrap = definition.ccwrap;
    target.desc = definition.desc.clone();
    target.prebuilt = definition.prebuilt;
    target.definition = Some(Box::new(definition));
    target
}

fn validate_package_product_definition(
    package: &crate::package::Package,
    definition: &BuildDefinition,
    path: &Path,
) -> Result<()> {
    let at = path.display();
    if !definition.bundled.is_empty() {
        bail!(
            "{at}: Package 产品 Recipe 不能声明 bundled；内置组件清单来自 {} 的 [components]",
            package.manifest.display()
        );
    }
    for (name, flag) in &definition.bundled_disable {
        if !package.components.contains_key(name) {
            bail!(
                "{at}: product:{} 的 bundled_disable 里有非内置组件 {name}（{} 的 [components] 未登记）",
                package.name,
                package.manifest.display()
            );
        }
        if flag.contains(char::is_whitespace)
            || !(flag.starts_with("--without-") || flag.starts_with("--disable-"))
        {
            bail!(
                "{at}: product:{} 的 bundled_disable[{name}] 必须是单个 \
                 --without-* 或 --disable-* 参数",
                package.name
            );
        }
    }
    Ok(())
}

fn declaration_meta_platform(metas: &[RecipeMeta], path: &Path) -> String {
    metas
        .iter()
        .find(|meta| meta.source.as_path() == path)
        .and_then(|meta| meta.platform.clone())
        .unwrap_or_default()
}

/// 按 Package / Source 索引建立声明元数据。
///
/// 迁移包不再执行旧的 `eval_meta` 空 ctx 路径：产品 Recipe 按每个系列的声明
/// ctx 只求值一次并进入声明缓存，`load_package_targets` 直接复用同一份
/// `BuildDefinition`，不会再求值第二次。兼容、依赖线和 provides 从
/// `package.toml` 读取，版本线从 `source.toml` 经 Catalog 提供。
pub fn load_package_metas(
    package_root: &Path,
    packages: &crate::package::PackageIndex,
    catalog: &Catalog,
    declarations: &DeclarationCache,
    platform: &PlatformContext,
) -> Result<Vec<RecipeMeta>> {
    let defs = read_defs(package_root)?;
    let host = crate::host_commands::Env::load(package_root, &platform.os)?;
    let host_ctx = host.recipe_ctx();
    let mut metas = Vec::new();

    for package in &packages.packages {
        match package.kind {
            Kind::Product => {
                let logical_product = package.product.as_deref().unwrap_or(package.name.as_str());
                for series in &package.series {
                    let artifact = catalog.get(&package.catalog, series);
                    let (version, url, sha256) = match artifact {
                        Some(artifact) => (
                            artifact.version.clone(),
                            artifact.url.clone(),
                            artifact.sha256.clone(),
                        ),
                        None => (
                            package.version.clone().unwrap_or_default(),
                            String::new(),
                            String::new(),
                        ),
                    };
                    let self_record = source_record_json(series, &version, &url, &sha256);
                    let definition = package_declaration(
                        declarations,
                        &defs,
                        RecipeRole::Product,
                        package,
                        package.recipe_path(),
                        logical_product,
                        Some(logical_product),
                        Some(series),
                        Some(&version),
                        Some(&self_record),
                        &host_ctx,
                        platform,
                    )?;
                    validate_package_product_definition(
                        package,
                        &definition,
                        package.recipe_path(),
                    )?;
                    let features = definition
                        .features
                        .iter()
                        .map(|(name, feature)| {
                            (
                                name.clone(),
                                feature
                                    .needs
                                    .iter()
                                    .map(|need| need.slot().to_owned())
                                    .collect(),
                            )
                        })
                        .collect();
                    let need_sources = definition
                        .needs
                        .iter()
                        .filter_map(|need| {
                            need.spec()
                                .map(|spec| (spec.slot.clone(), spec.sources.clone()))
                        })
                        .collect();
                    let dep_configure = definition.dep_configure.keys().cloned().collect();
                    let domain_sections = definition
                        .domain
                        .as_ref()
                        .and_then(serde_json::Value::as_object)
                        .map(|object| object.keys().cloned().collect())
                        .unwrap_or_default();
                    let mut lines = BTreeMap::new();
                    lines.insert(
                        series.clone(),
                        LineMeta {
                            product: vec![series.clone()],
                            platform: None,
                            deps: package.deps.get(series).cloned().unwrap_or_default(),
                        },
                    );
                    metas.push(RecipeMeta {
                        kind: Kind::Product,
                        name: logical_product.to_owned(),
                        source: package.recipe_path().to_path_buf(),
                        platform: None,
                        series: Some(series.clone()),
                        version: version.clone(),
                        product: Some(logical_product.to_owned()),
                        package_id: package.id.clone(),
                        builtin: false,
                        lines,
                        product_lines: BTreeMap::new(),
                        product_dep_lines: BTreeMap::new(),
                        bundled: package.components.keys().cloned().collect(),
                        provides: BTreeMap::new(),
                        catalog: package.catalog.clone(),
                        features,
                        dep_configure,
                        need_sources,
                        domain_sections,
                    });
                }
                // 有独立 Recipe 的内置组件也进入元数据索引；没有 Recipe 的组件
                // 只保留在 package.toml [components] 中作为产品资源登记。
                for (component, entry) in &package.components {
                    let Some(recipe) = &entry.recipe else {
                        continue;
                    };
                    metas.push(RecipeMeta {
                        kind: Kind::Component,
                        name: component.clone(),
                        source: recipe.clone(),
                        platform: None,
                        series: None,
                        version: String::new(),
                        product: Some(logical_product.to_owned()),
                        package_id: package.id.clone(),
                        builtin: true,
                        lines: BTreeMap::new(),
                        product_lines: BTreeMap::new(),
                        product_dep_lines: entry.deps.clone(),
                        bundled: Vec::new(),
                        provides: BTreeMap::new(),
                        catalog: package.catalog.clone(),
                        features: BTreeMap::new(),
                        dep_configure: Vec::new(),
                        need_sources: BTreeMap::new(),
                        domain_sections: Vec::new(),
                    });
                }
            }
            Kind::Component => {
                let mut lines = BTreeMap::new();
                for (line, compat) in &package.compat {
                    lines.insert(
                        line.clone(),
                        LineMeta {
                            product: compat.series.clone(),
                            platform: compat.platform.clone(),
                            deps: compat.deps.clone(),
                        },
                    );
                }
                metas.push(RecipeMeta {
                    kind: Kind::Component,
                    name: package.name.clone(),
                    source: package.recipe_path().to_path_buf(),
                    platform: None,
                    series: None,
                    version: String::new(),
                    product: package.product.clone(),
                    package_id: package.id.clone(),
                    builtin: false,
                    lines,
                    product_lines: BTreeMap::new(),
                    product_dep_lines: BTreeMap::new(),
                    bundled: Vec::new(),
                    provides: BTreeMap::new(),
                    catalog: package.catalog.clone(),
                    features: BTreeMap::new(),
                    dep_configure: Vec::new(),
                    need_sources: BTreeMap::new(),
                    domain_sections: Vec::new(),
                });
            }
            Kind::Dep => {
                metas.push(RecipeMeta {
                    kind: Kind::Dep,
                    name: package.name.clone(),
                    source: package.recipe_path().to_path_buf(),
                    platform: None,
                    series: None,
                    version: String::new(),
                    product: None,
                    package_id: package.id.clone(),
                    builtin: false,
                    lines: BTreeMap::new(),
                    product_lines: BTreeMap::new(),
                    product_dep_lines: BTreeMap::new(),
                    bundled: Vec::new(),
                    provides: package.provides.clone(),
                    catalog: package.catalog.clone(),
                    features: BTreeMap::new(),
                    dep_configure: Vec::new(),
                    need_sources: BTreeMap::new(),
                    domain_sections: Vec::new(),
                });
            }
            Kind::Tool => {
                metas.push(RecipeMeta {
                    kind: Kind::Tool,
                    name: package.name.clone(),
                    source: package.recipe_path().to_path_buf(),
                    platform: None,
                    series: None,
                    version: package.version.clone().unwrap_or_default(),
                    product: None,
                    package_id: package.id.clone(),
                    builtin: false,
                    lines: BTreeMap::new(),
                    product_lines: BTreeMap::new(),
                    product_dep_lines: BTreeMap::new(),
                    bundled: Vec::new(),
                    provides: BTreeMap::new(),
                    catalog: package.catalog.clone(),
                    features: BTreeMap::new(),
                    dep_configure: Vec::new(),
                    need_sources: BTreeMap::new(),
                    domain_sections: Vec::new(),
                });
            }
        }
    }
    Ok(metas)
}

#[allow(dead_code)]
pub fn all_product_series(metas: &[RecipeMeta], product: &str) -> Result<Vec<String>> {
    let mut series: BTreeSet<String> = BTreeSet::new();
    for meta in metas
        .iter()
        .filter(|m| m.kind == Kind::Product && m.name == product)
    {
        let name = meta
            .series
            .clone()
            .filter(|s| !s.is_empty())
            .ok_or_else(|| anyhow!("产品 {product} 的 recipe 没有 series：{}", meta.name))?;
        series.insert(name);
    }
    if series.is_empty() {
        bail!("没有找到产品 {product} 的 recipe");
    }
    Ok(series.into_iter().collect())
}

/// 产品补丁：catalog 有产品段时按 catalog；没有时取 recipe 的 version。
pub fn product_version(
    metas: &[RecipeMeta],
    catalog: &Catalog,
    product: &str,
    series: &str,
    requested: &str,
) -> Result<String> {
    if catalog.lines(product).is_some() {
        return catalog.product_version_for(product, series, requested);
    }
    let meta = metas
        .iter()
        .find(|meta| {
            meta.kind == Kind::Product
                && meta.name == product
                && meta.series.as_deref() == Some(series)
        })
        .ok_or_else(|| anyhow!("没有找到产品 {product}@{series} 的 recipe 元数据"))?;
    let spec = requested
        .strip_prefix(&format!("{product}@"))
        .unwrap_or(requested);
    if spec == series || spec == meta.version {
        return Ok(meta.version.clone());
    }
    bail!(
        "{product} {series} 只有 {}（版本写在 recipe 里，不在 catalog）",
        meta.version
    )
}

/// 第二阶段：按 ctx 构造具体 Target。
#[allow(clippy::too_many_arguments)]
fn selected_product_package<'a>(
    packages: &'a crate::package::PackageIndex,
    package_id: &str,
    product_name: &str,
    series: &str,
) -> Result<&'a crate::package::Package> {
    let package = packages.product_by_id(package_id).ok_or_else(|| {
        anyhow!("Package Index 里没有 Product Package 内部键 {package_id}（产品 {product_name}）")
    })?;
    let logical_product = package.product.as_deref().unwrap_or(package.name.as_str());
    if logical_product != product_name {
        bail!(
            "Product Package {:?} 的 product={} 与产品 {product_name} 不一致",
            package.name,
            logical_product
        );
    }
    if !package.series.iter().any(|item| item == series) {
        bail!(
            "Product Package {package_id} 不包含系列 {series}（{}）",
            package.series.join(", ")
        );
    }
    Ok(package)
}

/// 分阶段解析用的单个包目标加载入口：产品。
///
/// 与 `load_package_targets` 共用同一声明缓存，Recipe 不会因阶段重复执行。
#[allow(clippy::too_many_arguments)]
pub fn load_package_product_target(
    package_root: &Path,
    packages: &crate::package::PackageIndex,
    catalog: &Catalog,
    declarations: &DeclarationCache,
    package_id: &str,
    product_name: &str,
    series: &str,
    product_version: &str,
    metas: &[RecipeMeta],
    platform: &PlatformContext,
) -> Result<(ResolvedTarget, serde_json::Value)> {
    let defs = read_defs(package_root)?;
    let host = crate::host_commands::Env::load(package_root, &platform.os)?;
    let host_ctx = host.recipe_ctx();
    let product_package = selected_product_package(packages, package_id, product_name, series)?;
    let product_section = product_package.catalog.as_str();
    let (version, url, sha256) =
        match catalog.artifact_for(product_section, series, product_version) {
            Some(artifact) => (
                artifact.version.clone(),
                artifact.url.clone(),
                artifact.sha256.clone(),
            ),
            None if catalog.lines(product_section).is_none() => {
                (product_version.to_owned(), String::new(), String::new())
            }
            None => bail!("catalog 里没有 {product_name} {product_version}"),
        };
    let product_record = source_record_json(series, &version, &url, &sha256);
    let product_definition = package_declaration(
        declarations,
        &defs,
        RecipeRole::Product,
        product_package,
        product_package.recipe_path(),
        product_name,
        Some(product_name),
        Some(series),
        Some(product_version),
        Some(&product_record),
        &host_ctx,
        platform,
    )?;
    validate_package_product_definition(
        product_package,
        &product_definition,
        product_package.recipe_path(),
    )?;
    let mut product_target = resolved_from_definition(
        product_definition,
        ResolvedMetadata {
            kind: Kind::Product,
            name: product_name.to_owned(),
            version,
            url,
            sha256,
            product: product_name.to_owned(),
            source: String::new(),
            line: series.to_owned(),
            series: series.to_owned(),
            package: String::new(),
            catalog: product_package.catalog.clone(),
            platform: declaration_meta_platform(metas, product_package.recipe_path()),
            recipe: product_package.recipe_path().display().to_string(),
        },
    );
    product_target.bundled = product_package.components.keys().cloned().collect();
    product_target.runtime_libs = declarations.product_runtime_libs.clone();
    product_target.validate(product_package.recipe_path())?;
    let domain = crate::domain::for_product(&product_target).with_context(|| {
        format!(
            "{}: TARGET.domain 不合法",
            product_package.recipe_path().display()
        )
    })?;
    domain.validate().with_context(|| {
        format!(
            "{}: TARGET.domain 不合法",
            product_package.recipe_path().display()
        )
    })?;
    Ok((product_target, product_record))
}

/// 分阶段解析用的单个包目标加载入口：已绑定版本线的 Dep。
#[allow(clippy::too_many_arguments)]
pub fn load_package_dep_target(
    package_root: &Path,
    packages: &crate::package::PackageIndex,
    catalog: &Catalog,
    declarations: &DeclarationCache,
    package: &crate::package::Package,
    slot: &str,
    line: &str,
    slot_line: &str,
    artifact: &crate::catalog::Artifact,
    metas: &[RecipeMeta],
    platform: &PlatformContext,
) -> Result<ResolvedTarget> {
    let _ = (packages, catalog);
    let defs = read_defs(package_root)?;
    let host = crate::host_commands::Env::load(package_root, &platform.os)?;
    let host_ctx = host.recipe_ctx();
    let record = source_record_json(line, &artifact.version, &artifact.url, &artifact.sha256);
    let definition = package_declaration(
        declarations,
        &defs,
        RecipeRole::Dep,
        package,
        package.recipe_for_line(line)?,
        &package.name,
        None,
        None,
        None,
        Some(&record),
        &host_ctx,
        platform,
    )?;
    let mut target = resolved_from_definition(
        definition,
        ResolvedMetadata {
            kind: Kind::Dep,
            name: slot.to_owned(),
            version: artifact.version.clone(),
            url: artifact.url.clone(),
            sha256: artifact.sha256.clone(),
            product: String::new(),
            source: String::new(),
            line: line.to_owned(),
            series: String::new(),
            package: package.name.clone(),
            catalog: package.catalog.clone(),
            platform: declaration_meta_platform(metas, package.recipe_for_line(line)?),
            recipe: package.recipe_for_line(line)?.display().to_string(),
        },
    );
    target.slot_line = slot_line.to_owned();
    target.validate(package.recipe_for_line(line)?)?;
    Ok(target)
}

/// 分阶段解析用的单个包目标加载入口：选中的外部组件或产品内置组件。
#[allow(clippy::too_many_arguments)]
pub fn load_package_component_target(
    package_root: &Path,
    packages: &crate::package::PackageIndex,
    catalog: &Catalog,
    declarations: &DeclarationCache,
    product_target: &ResolvedTarget,
    package_id: &str,
    product_name: &str,
    series: &str,
    product_version: &str,
    component_name: &str,
    bindings: &Bindings,
    metas: &[RecipeMeta],
    platform: &PlatformContext,
) -> Result<Option<ResolvedTarget>> {
    load_package_component_target_inner(
        package_root,
        packages,
        catalog,
        declarations,
        product_target,
        package_id,
        product_name,
        series,
        product_version,
        component_name,
        bindings,
        None,
        metas,
        platform,
    )
}

/// 按包声明加载一个组件，用于 `remove` 等需要读取未进入当前闭包组件的场景。
///
/// 只用于取得声明行为（mode / ini 等）；不参与依赖解析或构建顺序。
#[allow(clippy::too_many_arguments)]
pub fn load_package_component_target_for_remove(
    package_root: &Path,
    packages: &crate::package::PackageIndex,
    catalog: &Catalog,
    declarations: &DeclarationCache,
    product_target: &ResolvedTarget,
    package_id: &str,
    product_name: &str,
    series: &str,
    product_version: &str,
    component_name: &str,
    line_hint: &str,
    version_hint: &str,
    metas: &[RecipeMeta],
    platform: &PlatformContext,
) -> Result<Option<ResolvedTarget>> {
    let empty = Bindings::default();
    load_package_component_target_inner(
        package_root,
        packages,
        catalog,
        declarations,
        product_target,
        package_id,
        product_name,
        series,
        product_version,
        component_name,
        &empty,
        Some((line_hint, version_hint)),
        metas,
        platform,
    )
}

#[allow(clippy::too_many_arguments)]
fn load_package_component_target_inner(
    package_root: &Path,
    packages: &crate::package::PackageIndex,
    catalog: &Catalog,
    declarations: &DeclarationCache,
    product_target: &ResolvedTarget,
    package_id: &str,
    product_name: &str,
    series: &str,
    product_version: &str,
    component_name: &str,
    bindings: &Bindings,
    fallback: Option<(&str, &str)>,
    metas: &[RecipeMeta],
    platform: &PlatformContext,
) -> Result<Option<ResolvedTarget>> {
    let defs = read_defs(package_root)?;
    let host = crate::host_commands::Env::load(package_root, &platform.os)?;
    let host_ctx = host.recipe_ctx();
    let product_package = selected_product_package(packages, package_id, product_name, series)?;
    if let Some(package) = packages.packages.iter().find(|package| {
        package.kind == Kind::Component
            && package.product.as_deref() == Some(product_name)
            && package.name == component_name
    }) {
        let (line, virtual_line, artifact) =
            if let Some((bound, artifact)) = bindings.component_bound(&package.name) {
                (
                    bound.line.clone(),
                    bound.virtual_line.clone(),
                    artifact.clone(),
                )
            } else if let Some((line_hint, version_hint)) = fallback {
                let line = if !line_hint.is_empty() {
                    line_hint.to_owned()
                } else {
                    catalog
                        .lines(&package.catalog)
                        .and_then(|lines| lines.keys().next().cloned())
                        .unwrap_or_default()
                };
                let artifact = catalog
                    .artifact_for(&package.catalog, &line, version_hint)
                    .or_else(|| catalog.get(&package.catalog, &line).cloned())
                    .unwrap_or_else(|| crate::catalog::Artifact {
                        version: version_hint.to_owned(),
                        ..Default::default()
                    });
                (line.clone(), line, artifact)
            } else {
                return Ok(None);
            };
        let record = source_record_json(&line, &artifact.version, &artifact.url, &artifact.sha256);
        let recipe = package.recipe_for_line(&line)?;
        let definition = package_declaration(
            declarations,
            &defs,
            RecipeRole::ExternalComponent,
            package,
            recipe,
            &package.name,
            Some(product_name),
            Some(series),
            Some(product_version),
            Some(&record),
            &host_ctx,
            platform,
        )?;
        let mut target = resolved_from_definition(
            definition,
            ResolvedMetadata {
                kind: Kind::Component,
                name: package.name.clone(),
                version: artifact.version.clone(),
                url: artifact.url.clone(),
                sha256: artifact.sha256.clone(),
                product: product_name.to_owned(),
                source: "external".to_owned(),
                line: virtual_line,
                series: String::new(),
                package: String::new(),
                catalog: package.catalog.clone(),
                platform: declaration_meta_platform(metas, recipe),
                recipe: recipe.display().to_string(),
            },
        );
        if target.default_mode.is_empty() {
            target.default_mode = default_mode_of(product_target, &target, recipe)?;
        }
        target.validate(recipe)?;
        return Ok(Some(target));
    }
    let Some(entry) = product_package.components.get(component_name) else {
        return Ok(None);
    };
    let Some(recipe) = &entry.recipe else {
        bail!(
            "component:{component_name} 是产品内置组件，没有独立 Component Recipe，\
             由产品主 Recipe 统一配置构建，不能单独选择或移除"
        );
    };
    let product_record = source_record_json(
        series,
        &product_target.version,
        &product_target.url,
        &product_target.sha256,
    );
    let definition = package_declaration(
        declarations,
        &defs,
        RecipeRole::BuiltinComponent,
        product_package,
        recipe,
        component_name,
        Some(product_name),
        Some(series),
        Some(product_version),
        Some(&product_record),
        &host_ctx,
        platform,
    )?;
    let mut target = resolved_from_definition(
        definition,
        ResolvedMetadata {
            kind: Kind::Component,
            name: component_name.to_owned(),
            version: product_target.version.clone(),
            url: product_target.url.clone(),
            sha256: product_target.sha256.clone(),
            product: product_name.to_owned(),
            source: "bundled".to_owned(),
            line: bindings
                .lines
                .get(component_name)
                .map(|bound| bound.virtual_line.clone())
                .unwrap_or_default(),
            series: String::new(),
            package: String::new(),
            catalog: String::new(),
            platform: declaration_meta_platform(metas, recipe),
            recipe: recipe.display().to_string(),
        },
    );
    if target.default_mode.is_empty() {
        target.default_mode = default_mode_of(product_target, &target, recipe)?;
    }
    target.validate(recipe)?;
    Ok(Some(target))
}

/// 按 Package Index 入口加载迁移包的声明并组合 ResolvedTarget。
///
/// 每个目标只按声明 ctx 求值一次；结果缓存在 `declarations` 中，第二遍 pins
/// 解析对同一目标复用 BuildDefinition，不重新执行 Recipe。Recipe 不接触依赖
/// 绑定、最终 Feature 集合或最终构建路径，这些结果只由 Rust 组合进
/// `ResolvedTarget`。
#[allow(clippy::too_many_arguments)]
pub fn load_package_targets(
    package_root: &Path,
    packages: &crate::package::PackageIndex,
    catalog: &Catalog,
    declarations: &DeclarationCache,
    package_id: &str,
    product_name: &str,
    series: &str,
    product_version: &str,
    metas: &[RecipeMeta],
    bindings: &Bindings,
    features: &[String],
    explicit_features: &[String],
    base_ctx: &serde_json::Value,
    component_lines: &BTreeMap<String, String>,
    platform: &PlatformContext,
) -> Result<Registry> {
    let defs = read_defs(package_root)?;
    let host = crate::host_commands::Env::load(package_root, &platform.os)?;
    let host_ctx = host.recipe_ctx();
    let mut targets = Vec::new();
    let mut host_tools: BTreeMap<String, BTreeMap<String, FeatureCheck>> = BTreeMap::new();

    let product_package = selected_product_package(packages, package_id, product_name, series)?;
    let product_section = product_package.catalog.as_str();
    let (version, url, sha256) =
        match catalog.artifact_for(product_section, series, product_version) {
            Some(artifact) => (
                artifact.version.clone(),
                artifact.url.clone(),
                artifact.sha256.clone(),
            ),
            None if catalog.lines(product_section).is_none() => {
                (product_version.to_owned(), String::new(), String::new())
            }
            None => bail!("catalog 里没有 {product_name} {product_version}"),
        };
    let product_record = source_record_json(series, &version, &url, &sha256);
    let product_definition = package_declaration(
        declarations,
        &defs,
        RecipeRole::Product,
        product_package,
        product_package.recipe_path(),
        product_name,
        Some(product_name),
        Some(series),
        Some(product_version),
        Some(&product_record),
        &host_ctx,
        platform,
    )?;
    validate_package_product_definition(
        product_package,
        &product_definition,
        product_package.recipe_path(),
    )?;
    let mut product_target = resolved_from_definition(
        product_definition,
        ResolvedMetadata {
            kind: Kind::Product,
            name: product_name.to_owned(),
            version,
            url,
            sha256,
            product: product_name.to_owned(),
            source: String::new(),
            line: series.to_owned(),
            series: series.to_owned(),
            package: String::new(),
            catalog: product_package.catalog.clone(),
            platform: declaration_meta_platform(metas, product_package.recipe_path()),
            recipe: product_package.recipe_path().display().to_string(),
        },
    );
    product_target.bundled = product_package.components.keys().cloned().collect();
    product_target.runtime_libs = declarations.product_runtime_libs.clone();
    product_target.validate(product_package.recipe_path())?;
    let domain = crate::domain::for_product(&product_target).with_context(|| {
        format!(
            "{}: TARGET.domain 不合法",
            product_package.recipe_path().display()
        )
    })?;
    domain.validate().with_context(|| {
        format!(
            "{}: TARGET.domain 不合法",
            product_package.recipe_path().display()
        )
    })?;
    let product = product_target.clone();
    targets.push(product_target);

    // 依赖包：只加载被绑定且在本次闭包中的目标；自身版本线确定后求值一次。
    for package in packages
        .packages
        .iter()
        .filter(|package| package.kind == Kind::Dep)
    {
        let Some((slot, bound)) = bindings
            .lines
            .iter()
            .find(|(_, bound)| bound.package == package.name)
        else {
            continue;
        };
        let Some(artifact) = bindings.artifacts.get(slot) else {
            continue;
        };
        let line = bound.line.clone();
        let record = source_record_json(&line, &artifact.version, &artifact.url, &artifact.sha256);
        let definition = package_declaration(
            declarations,
            &defs,
            RecipeRole::Dep,
            package,
            package.recipe_for_line(&line)?,
            &package.name,
            None,
            None,
            None,
            Some(&record),
            &host_ctx,
            platform,
        )?;
        let mut target = resolved_from_definition(
            definition,
            ResolvedMetadata {
                kind: Kind::Dep,
                name: slot.clone(),
                version: artifact.version.clone(),
                url: artifact.url.clone(),
                sha256: artifact.sha256.clone(),
                product: String::new(),
                source: String::new(),
                line,
                series: String::new(),
                package: package.name.clone(),
                catalog: package.catalog.clone(),
                platform: declaration_meta_platform(metas, package.recipe_for_line(&bound.line)?),
                recipe: package.recipe_for_line(&bound.line)?.display().to_string(),
            },
        );
        target.slot_line = bound.virtual_line.clone();
        target.validate(package.recipe_for_line(&bound.line)?)?;
        targets.push(target);
    }

    // 工具包：有来源的按每条线每个补丁成为节点；没有来源的只声明宿主检查。
    load_tool_targets(
        packages,
        catalog,
        declarations,
        &defs,
        &host_ctx,
        metas,
        platform,
        &mut targets,
        &mut host_tools,
    )?;

    // 外部组件：按绑定源码记录求值一次；当前系列可选但未被选中的外部组件
    // 也按兼容矩阵中的一条可用线加载进 Registry，让 list 能显示 available。
    for package in packages.packages.iter().filter(|package| {
        package.kind == Kind::Component && package.product.as_deref() == Some(product_name)
    }) {
        let (line, virtual_line, artifact) =
            if let Some((bound, artifact)) = bindings.component_bound(&package.name) {
                (
                    bound.line.clone(),
                    bound.virtual_line.clone(),
                    artifact.clone(),
                )
            } else {
                let catalog_lines = catalog.lines(&package.catalog);
                let usable = |line: &str| {
                    package
                        .compat
                        .get(line)
                        .is_some_and(|compat| compat.series.iter().any(|item| item == series))
                        && catalog_lines.is_some_and(|lines| lines.contains_key(line))
                };
                // 未选中的外部组件优先显示 Product Bundle 的默认线；没有默认线时
                // 再按兼容矩阵取一条可用线，保持 list 的 available 展示。
                let line = component_lines
                    .get(&package.name)
                    .filter(|line| usable(line))
                    .cloned()
                    .or_else(|| package.compat.keys().rfind(|line| usable(line)).cloned());
                let Some(line) = line else {
                    continue;
                };
                let Some(artifact) = catalog.get(&package.catalog, &line).cloned() else {
                    continue;
                };
                (line.clone(), line, artifact)
            };
        let record = source_record_json(&line, &artifact.version, &artifact.url, &artifact.sha256);
        let recipe = package.recipe_for_line(&line)?;
        let definition = package_declaration(
            declarations,
            &defs,
            RecipeRole::ExternalComponent,
            package,
            recipe,
            &package.name,
            Some(product_name),
            Some(series),
            Some(product_version),
            Some(&record),
            &host_ctx,
            platform,
        )?;
        let mut target = resolved_from_definition(
            definition,
            ResolvedMetadata {
                kind: Kind::Component,
                name: package.name.clone(),
                version: artifact.version.clone(),
                url: artifact.url.clone(),
                sha256: artifact.sha256.clone(),
                product: product_name.to_owned(),
                source: "external".to_owned(),
                line: virtual_line,
                series: String::new(),
                package: String::new(),
                catalog: package.catalog.clone(),
                platform: declaration_meta_platform(metas, recipe),
                recipe: recipe.display().to_string(),
            },
        );
        if target.default_mode.is_empty() {
            target.default_mode = default_mode_of(&product, &target, recipe)?;
        }
        target.validate(recipe)?;
        targets.push(target);
    }

    // 产品包内置组件：继承产品当前源码记录，由 Package 归属确定为 Builtin。
    for (component, entry) in &product_package.components {
        let Some(recipe) = &entry.recipe else {
            continue;
        };
        let definition = package_declaration(
            declarations,
            &defs,
            RecipeRole::BuiltinComponent,
            product_package,
            recipe,
            component,
            Some(product_name),
            Some(series),
            Some(product_version),
            Some(&product_record),
            &host_ctx,
            platform,
        )?;
        let mut target = resolved_from_definition(
            definition,
            ResolvedMetadata {
                kind: Kind::Component,
                name: component.clone(),
                version: product.version.clone(),
                url: product.url.clone(),
                sha256: product.sha256.clone(),
                product: product_name.to_owned(),
                source: "bundled".to_owned(),
                line: bindings
                    .lines
                    .get(component)
                    .map(|bound| bound.virtual_line.clone())
                    .unwrap_or_default(),
                series: String::new(),
                package: String::new(),
                catalog: String::new(),
                platform: declaration_meta_platform(metas, recipe),
                recipe: recipe.display().to_string(),
            },
        );
        if target.default_mode.is_empty() {
            target.default_mode = default_mode_of(&product, &target, recipe)?;
        }
        target.validate(recipe)?;
        targets.push(target);
    }

    if !targets.iter().any(|target| target.kind == Kind::Product) {
        bail!("没有找到产品 {product_name}@{series} 的 recipe");
    }
    let mut reg = Registry::from_targets(targets)?;
    reg.host = host;
    reg.platform = platform.clone();
    reg.host_tools = host_tools;
    reg.dep_lines = metas
        .iter()
        .filter(|meta| meta.kind == Kind::Dep)
        .filter_map(|meta| {
            catalog
                .lines(&meta.catalog)
                .map(|lines| (meta.name.clone(), lines.keys().cloned().collect()))
        })
        .collect();
    for meta in metas.iter().filter(|meta| meta.kind == Kind::Dep) {
        for slots in meta.provides.values() {
            for (slot, lines) in slots {
                reg.dep_lines
                    .entry(slot.clone())
                    .or_default()
                    .extend(lines.iter().cloned());
            }
        }
    }
    if let Some(sources) = base_ctx
        .get("dep_sources")
        .and_then(|value| value.as_object())
    {
        for (slot, value) in sources {
            let Some(source) = value.as_str().and_then(DepSource::parse) else {
                continue;
            };
            reg.dep_sources.insert(slot.clone(), source);
        }
    }
    apply_product_features(&mut reg, product_name, series, features, explicit_features)?;
    Ok(reg)
}

/// `lib:` 单独构建依赖用的 Registry：只有已加载的 dep 目标和全部工具包，没有产品。
#[allow(clippy::too_many_arguments)]
pub fn load_lib_registry(
    package_root: &Path,
    packages: &crate::package::PackageIndex,
    catalog: &Catalog,
    declarations: &DeclarationCache,
    metas: &[RecipeMeta],
    platform: &PlatformContext,
    deps: Vec<Target>,
    dep_sources: &BTreeMap<String, DepSource>,
) -> Result<Registry> {
    let defs = read_defs(package_root)?;
    let host = crate::host_commands::Env::load(package_root, &platform.os)?;
    let host_ctx = host.recipe_ctx();
    let mut targets = deps;
    let mut host_tools: BTreeMap<String, BTreeMap<String, FeatureCheck>> = BTreeMap::new();
    load_tool_targets(
        packages,
        catalog,
        declarations,
        &defs,
        &host_ctx,
        metas,
        platform,
        &mut targets,
        &mut host_tools,
    )?;
    let mut reg = Registry::from_targets(targets)?;
    reg.host = host;
    reg.platform = platform.clone();
    reg.host_tools = host_tools;
    reg.dep_sources = dep_sources.clone();
    Ok(reg)
}

/// 工具包：有来源的按每条线每个补丁成为节点；没有来源的只声明宿主检查。
#[allow(clippy::too_many_arguments)]
fn load_tool_targets(
    packages: &crate::package::PackageIndex,
    catalog: &Catalog,
    declarations: &DeclarationCache,
    defs: &str,
    host_ctx: &serde_json::Value,
    metas: &[RecipeMeta],
    platform: &PlatformContext,
    targets: &mut Vec<Target>,
    host_tools: &mut BTreeMap<String, BTreeMap<String, FeatureCheck>>,
) -> Result<()> {
    for package in packages
        .packages
        .iter()
        .filter(|package| package.kind == Kind::Tool)
    {
        let Some(lines) = catalog.lines(&package.catalog) else {
            if let Some(version) = package.version.clone() {
                let record = source_record_json("", &version, "", "");
                let definition = package_declaration(
                    declarations,
                    defs,
                    RecipeRole::Tool,
                    package,
                    package.recipe_path(),
                    &package.name,
                    None,
                    None,
                    None,
                    Some(&record),
                    host_ctx,
                    platform,
                )?;
                validate_feature_checks(&definition.feature_checks, package.recipe_path())?;
                if !definition.feature_checks.is_empty() {
                    host_tools.insert(package.name.clone(), definition.feature_checks.clone());
                }
                let target = resolved_from_definition(
                    definition,
                    ResolvedMetadata {
                        kind: Kind::Tool,
                        name: package.name.clone(),
                        version,
                        url: String::new(),
                        sha256: String::new(),
                        product: String::new(),
                        source: String::new(),
                        line: String::new(),
                        series: String::new(),
                        package: String::new(),
                        catalog: String::new(),
                        platform: declaration_meta_platform(metas, package.recipe_path()),
                        recipe: package.recipe_path().display().to_string(),
                    },
                );
                target.validate(package.recipe_path())?;
                targets.push(target);
                continue;
            }
            let definition = package_declaration(
                declarations,
                defs,
                RecipeRole::Tool,
                package,
                package.recipe_path(),
                &package.name,
                None,
                None,
                None,
                None,
                host_ctx,
                platform,
            )?;
            validate_feature_checks(&definition.feature_checks, package.recipe_path())?;
            if !definition.feature_checks.is_empty() {
                host_tools.insert(package.name.clone(), definition.feature_checks);
            }
            continue;
        };
        for (line, artifacts) in lines {
            for artifact in artifacts {
                let record =
                    source_record_json(line, &artifact.version, &artifact.url, &artifact.sha256);
                let definition = package_declaration(
                    declarations,
                    defs,
                    RecipeRole::Tool,
                    package,
                    package.recipe_path(),
                    &package.name,
                    None,
                    None,
                    None,
                    Some(&record),
                    host_ctx,
                    platform,
                )?;
                let target = resolved_from_definition(
                    definition,
                    ResolvedMetadata {
                        kind: Kind::Tool,
                        name: package.name.clone(),
                        version: artifact.version.clone(),
                        url: artifact.url.clone(),
                        sha256: artifact.sha256.clone(),
                        product: String::new(),
                        source: String::new(),
                        line: line.clone(),
                        series: String::new(),
                        package: String::new(),
                        catalog: String::new(),
                        platform: declaration_meta_platform(metas, package.recipe_path()),
                        recipe: package.recipe_path().display().to_string(),
                    },
                );
                target.validate(package.recipe_path())?;
                if !target.feature_checks.is_empty() {
                    host_tools.insert(target.name.clone(), target.feature_checks.clone());
                }
                // 每个 tool feature 多一个节点（id 带 `+feature`）：和原版并存，按需选用。
                for name in target.features.keys() {
                    let mut variant = target.clone();
                    variant.selected_features = vec![name.clone()];
                    targets.push(variant);
                }
                targets.push(target);
            }
        }
    }
    Ok(())
}

/// 应用本次有效的产品 feature：选中项并入 needs / configure / configure_options /
/// artifacts / verify；未选中且可用的项追加 disable。
///
/// 有效集合来自 bundle 默认值 + state / CLI；产品 recipe 只声明 feature 本身，
/// 不决定默认值。不可用的默认项提示后跳过，不可用的显式项直接报错。
pub(crate) fn apply_product_features(
    reg: &mut Registry,
    product_name: &str,
    series: &str,
    enabled: &[String],
    explicit: &[String],
) -> Result<()> {
    let product = reg.product(product_name)?.clone();
    let id = product.id();
    let mut availability: BTreeMap<String, FeatureAvailability> = BTreeMap::new();
    for name in product.features.keys() {
        let explicit = explicit.iter().any(|item| item == name);
        match feature_available(reg, &product, name) {
            Ok(state) => {
                availability.insert(name.clone(), state);
            }
            Err(err) if explicit => return Err(err),
            Err(err) => {
                // 未选中的默认项坏了条件时不在加载期失败；真正被选中时再按不可用处理。
                availability.insert(
                    name.clone(),
                    FeatureAvailability::Unavailable {
                        reason: err.to_string(),
                    },
                );
            }
        }
    }

    let mut selected: Vec<String> = Vec::new();
    let mut configure: Vec<String> = Vec::new();
    let mut options: BTreeMap<String, Vec<String>> = BTreeMap::new();
    let mut needs: Vec<Need> = Vec::new();
    let mut artifacts: Vec<String> = Vec::new();
    let mut verify: Vec<String> = Vec::new();
    for name in enabled {
        let Some(def) = product.features.get(name) else {
            let known: Vec<&str> = product.features.keys().map(String::as_str).collect();
            if known.is_empty() {
                bail!(
                    "产品 {product_name}@{series} 没有 feature {name}，\
                     产品 recipe 没有声明任何 feature"
                );
            }
            bail!(
                "产品 {product_name}@{series} 没有 feature {name}，\
                 产品 recipe 只有：{}",
                known.join(", ")
            );
        };
        match availability.get(name) {
            Some(FeatureAvailability::Available) => {}
            Some(FeatureAvailability::Unavailable { reason }) => {
                if explicit.iter().any(|item| item == name) {
                    bail!("{reason}；显式选择的 feature 必须满足这些条件");
                }
                eprintln!(
                    "注意: 产品 {product_name}@{series} 的默认 feature {name} 不可用，\
                     已跳过：{reason}"
                );
                continue;
            }
            None => continue,
        }
        for need in &def.needs {
            let dep_id = format!("dep:{}", need.slot());
            if product.definition.is_none() && reg.get(&dep_id).is_none() {
                bail!(
                    "产品 {product_name}@{series} 的 feature {name} 需要 dep:{}，\
                     但 bundle [deps] 里没有绑定它；补一行 {} = \"<线>\"",
                    need.slot(),
                    need.slot()
                );
            }
            if !product.needs.iter().any(|decl| decl.slot() == need.slot())
                && !needs.iter().any(|decl| decl.slot() == need.slot())
            {
                needs.push(need.clone());
            }
        }
        for arg in &def.configure {
            if !configure.contains(arg) {
                configure.push(arg.clone());
            }
        }
        for (key, values) in &def.configure_options {
            options
                .entry(key.clone())
                .or_default()
                .extend(values.iter().cloned());
        }
        for artifact in &def.artifacts {
            if !artifacts.contains(artifact) {
                artifacts.push(artifact.clone());
            }
        }
        verify.extend(def.verify.iter().cloned());
        selected.push(name.clone());
    }
    // 未选中的 feature 也要应用关闭参数，避免上游默认 ON 的选项被悄悄编进来。
    for (name, def) in &product.features {
        if selected.iter().any(|item| item == name) {
            continue;
        }
        if !matches!(availability.get(name), Some(FeatureAvailability::Available)) {
            continue;
        }
        for arg in &def.disable {
            if !configure.contains(arg) {
                configure.push(arg.clone());
            }
        }
    }

    let new_path = product.definition.is_some();
    let target = reg
        .targets
        .get_mut(&id)
        .ok_or_else(|| anyhow::anyhow!("没有找到产品 {product_name}@{series} 的 recipe"))?;
    target.selected_features = selected;
    // 迁移包：Feature 选择属于 ResolvedTarget 的解析结果；configure / options /
    // needs / artifacts / verify 在行为求值时从 BuildDefinition 计算，不改写声明字段。
    if new_path {
        return Ok(());
    }
    target.declared_configure_mut().extend(configure);
    for (key, values) in options {
        target
            .configure_options
            .entry(key)
            .or_default()
            .extend(values);
    }
    target.needs.extend(needs);
    target.artifacts.extend(artifacts);
    target.feature_verify.extend(verify);
    Ok(())
}

fn validate_feature_checks(checks: &BTreeMap<String, FeatureCheck>, path: &Path) -> Result<()> {
    let at = path.display();
    for (name, check) in checks {
        if name.is_empty() {
            bail!("{at}: feature_checks 里有空名字");
        }
        match &check.on_fail {
            CheckFail::NeedPackages { names, .. } => {
                if names.is_empty() {
                    bail!("{at}: feature_check {name} 的 on_fail.need_packages 不能为空");
                }
                if names.iter().any(|item| item.is_empty()) {
                    bail!("{at}: feature_check {name} 的 on_fail.need_packages 里有空名字");
                }
            }
            CheckFail::ErrorMsg { text } => {
                if text.trim().is_empty() {
                    bail!("{at}: feature_check {name} 的 on_fail.error_msg 不能为空");
                }
            }
        }
    }
    Ok(())
}

fn default_mode_of(product: &Target, component: &Target, path: &Path) -> Result<String> {
    if let Some(mode) = product.profile.defaults.get(&component.source)
        && component.modes.iter().any(|m| m == mode)
    {
        return Ok(mode.clone());
    }
    component.modes.first().cloned().ok_or_else(|| {
        anyhow!(
            "{}: component:{} 没有 modes，产品 {} 的 profile.defaults 也没有 {} 的默认方式",
            path.display(),
            component.name,
            product.name,
            component.source
        )
    })
}

fn read_defs(dir: &Path) -> Result<String> {
    let path = dir.join("defs.star");
    fs::read_to_string(&path).with_context(|| format!("读不到 {}", path.display()))
}

fn prelude_name(path: &Path) -> String {
    path.parent()
        .map(|dir| dir.join("_profile.star").display().to_string())
        .unwrap_or_else(|| "_profile.star".to_owned())
}

fn read_prelude(path: &Path) -> Result<Option<String>> {
    let Some(parent) = path.parent() else {
        return Ok(None);
    };
    let prelude = parent.join("_profile.star");
    if !prelude.is_file() {
        return Ok(None);
    }
    let text =
        fs::read_to_string(&prelude).with_context(|| format!("读不到 {}", prelude.display()))?;
    Ok(Some(text))
}

fn parse_prelude(
    path: &Path,
    prelude: Option<&str>,
    dialect: &Dialect,
) -> Result<Option<AstModule>> {
    match prelude {
        Some(text) => Ok(Some(
            AstModule::parse(&prelude_name(path), text.to_owned(), dialect)
                .map_err(|e| anyhow!("{} 解析失败: {e}", prelude_name(path)))?,
        )),
        None => Ok(None),
    }
}

fn eval_target(
    path: &Path,
    defs: &str,
    prelude: Option<&str>,
    src: &str,
    globals: &Globals,
    dialect: &Dialect,
    ctx: &serde_json::Value,
) -> Result<serde_json::Value> {
    let name = path.display().to_string();
    let ast_defs = AstModule::parse("defs.star", defs.to_owned(), dialect)
        .map_err(|e| anyhow!("defs.star 解析失败: {e}"))?;
    let ast_prelude = parse_prelude(path, prelude, dialect)?;
    let ast = AstModule::parse(&name, src.to_owned(), dialect)
        .map_err(|e| anyhow!("{name} 解析失败: {e}"))?;
    let ctx_src = format!("ctx = {}", starlark_literal(ctx));
    let ast_ctx = AstModule::parse("<ctx>", ctx_src, dialect)
        .map_err(|e| anyhow!("{name}: 注入 ctx 失败: {e}"))?;

    Module::with_temp_heap(|module| {
        let mut eval = Evaluator::new(&module);
        eval.eval_module(ast_defs, globals)
            .map_err(|e| anyhow!("defs.star 求值失败: {e}"))?;
        if let Some(ast) = ast_prelude {
            eval.eval_module(ast, globals)
                .map_err(|e| anyhow!("{} 求值失败: {e}", prelude_name(path)))?;
        }
        eval.eval_module(ast_ctx, globals)
            .map_err(|e| anyhow!("{name}: 注入 ctx 失败: {e}"))?;
        eval.eval_module(ast, globals)
            .map_err(|e| anyhow!("{name} 求值失败: {e}"))?;

        let target = module
            .get("TARGET")
            .ok_or_else(|| anyhow!("{name} 没有定义顶层 TARGET"))?;
        let value = if target.get_type() == "function" {
            let ctx_value = module
                .get("ctx")
                .ok_or_else(|| anyhow!("{name}: TARGET 是函数，但 ctx 不存在"))?;
            eval.eval_function(target, &[ctx_value], &[])
                .map_err(|e| anyhow!("{name}: 调用 target(ctx) 失败: {e}"))?
        } else {
            target
        };
        value
            .to_json_value()
            .with_context(|| format!("{name}: TARGET 无法转成 JSON"))
    })
}

fn starlark_literal(value: &serde_json::Value) -> String {
    match value {
        serde_json::Value::Null => "None".to_owned(),
        serde_json::Value::Bool(true) => "True".to_owned(),
        serde_json::Value::Bool(false) => "False".to_owned(),
        serde_json::Value::Number(n) => n.to_string(),
        serde_json::Value::String(s) => starlark_string(s),
        serde_json::Value::Array(items) => format!(
            "[{}]",
            items
                .iter()
                .map(starlark_literal)
                .collect::<Vec<_>>()
                .join(", ")
        ),
        serde_json::Value::Object(map) => format!(
            "{{{}}}",
            map.iter()
                .map(|(k, v)| format!("{}: {}", starlark_string(k), starlark_literal(v)))
                .collect::<Vec<_>>()
                .join(", ")
        ),
    }
}

fn starlark_string(s: &str) -> String {
    let mut out = String::from("\"");
    for c in s.chars() {
        match c {
            '"' => out.push_str("\\\""),
            '\\' => out.push_str("\\\\"),
            '\n' => out.push_str("\\n"),
            '\r' => out.push_str("\\r"),
            '\t' => out.push_str("\\t"),
            c if (c as u32) < 0x20 => out.push_str(&format!("\\u{:04x}", c as u32)),
            c => out.push(c),
        }
    }
    out.push('"');
    out
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::bind;

    fn dir() -> PathBuf {
        PathBuf::from(env!("CARGO_MANIFEST_DIR"))
    }

    #[test]
    fn declaration_ctx_exposes_only_fixed_facts() {
        let resources = crate::package::Resources::discover(&dir()).unwrap();
        let (packages, _sources) = resources.load().unwrap();
        let package = packages.product("nginx").unwrap();
        let platform = crate::platform::PlatformContext::default();
        let record = source_record_json("1.29", "1.29.8", "https://x/a.tgz", "abc");
        let host = serde_json::json!({"id": "fedora", "family": "rpm"});
        let ctx = declaration_ctx(
            RecipeRole::Product,
            package,
            "nginx",
            Some("nginx"),
            Some("1.29"),
            Some("1.29.8"),
            Some(&record),
            &host,
            &platform,
            Some(true),
            "clang",
        );
        let mut keys: Vec<&str> = ctx
            .as_object()
            .unwrap()
            .keys()
            .map(String::as_str)
            .collect();
        keys.sort();
        assert_eq!(
            keys,
            [
                "compiler",
                "host",
                "lto",
                "name",
                "package",
                "platform",
                "product",
                "product_series",
                "product_version",
                "role",
                "self",
            ]
        );
        assert_eq!(ctx["role"], "product");
        assert_eq!(ctx["lto"], true);
        assert_eq!(ctx["package"]["kind"], "product");
        assert_eq!(ctx["package"]["name"], "nginx");
        assert_eq!(ctx["self"]["version"], "1.29.8");
        for forbidden in [
            "bindings",
            "deps",
            "dep_sources",
            "features",
            "variant",
            "prefix",
            "tree",
            "selected_features",
        ] {
            assert!(
                ctx.get(forbidden).is_none(),
                "声明 ctx 不应暴露 {forbidden}"
            );
        }

        let dep_ctx = declaration_ctx(
            RecipeRole::Dep,
            package,
            "nginx",
            None,
            None,
            None,
            Some(&record),
            &host,
            &platform,
            Some(false),
            "gcc",
        );
        assert_eq!(ctx["compiler"], "clang");
        assert_eq!(dep_ctx["compiler"], "gcc");
        assert_eq!(dep_ctx["role"], "dep");
        assert_eq!(dep_ctx["lto"], false);
        assert!(dep_ctx.get("product").is_none());
        assert!(dep_ctx.get("product_series").is_none());
    }

    #[test]
    fn component_needs_and_component_configure_are_parsed_and_validated() {
        let path = Path::new("/tmp/recipe.star");
        let raw = serde_json::json!({
            "modes": ["static"],
            "needs": ["libcurl", {"component": "curl"}],
            "component_configure": {"curl": ["--enable-curl"]},
            "features": {
                "socks": {
                    "needs": [{"component": "sockets"}],
                    "configure": ["--enable-socks"]
                }
            },
        });
        let def = parse_build_definition(path, RecipeRole::ExternalComponent, raw).unwrap();
        assert_eq!(def.needs.len(), 1);
        assert_eq!(def.needs[0].slot(), "libcurl");
        assert_eq!(def.component_needs, vec!["curl".to_owned()]);
        assert_eq!(
            def.features["socks"].component_needs,
            vec!["sockets".to_owned()]
        );
        assert_eq!(def.component_configure["curl"], vec!["--enable-curl"]);

        let bad = serde_json::json!({
            "modes": ["static"],
            "needs": [{"component": "curl"}],
            "component_configure": {"other": ["--x"]},
        });
        let bad_def = parse_build_definition(path, RecipeRole::ExternalComponent, bad).unwrap();
        let mut bad_target = resolved_from_definition(
            bad_def,
            ResolvedMetadata {
                kind: Kind::Component,
                name: "demo".into(),
                version: "1".into(),
                url: "https://example.com/x.tgz".into(),
                sha256: String::new(),
                product: "php".into(),
                source: "external".into(),
                line: String::new(),
                series: String::new(),
                package: String::new(),
                catalog: String::new(),
                platform: String::new(),
                recipe: String::new(),
            },
        );
        bad_target.modes = vec!["static".into()];
        bad_target.default_mode = "static".into();
        bad_target.product = "php".into();
        let err = bad_target.validate(path).unwrap_err().to_string();
        assert!(err.contains("component_configure"), "{err}");

        let bad = serde_json::json!({
            "modes": ["static"],
            "needs": [{"component": "curl"}, {"component": "curl"}],
        });
        let err = parse_build_definition(path, RecipeRole::ExternalComponent, bad)
            .unwrap_err()
            .to_string();
        assert!(err.contains("重复声明了 curl"), "{err}");

        let bad = serde_json::json!({
            "component_configure": {"curl": ["--x"]},
        });
        let err = parse_build_definition(path, RecipeRole::Dep, bad)
            .unwrap_err()
            .to_string();
        assert!(err.contains("component_configure"), "{err}");

        let bad = serde_json::json!({"component_needs": ["curl"]});
        let err = parse_build_definition(path, RecipeRole::ExternalComponent, bad)
            .unwrap_err()
            .to_string();
        assert!(err.contains("内部字段"), "{err}");
    }

    #[test]
    fn build_definition_role_permissions_are_enforced() {
        let path = Path::new("/tmp/recipe.star");
        let parse = |role: RecipeRole, raw: serde_json::Value| {
            parse_build_definition(path, role, raw).map(|_| ())
        };

        // 身份/源码字段与顶层 requires 一律拒绝。
        let err = parse(RecipeRole::Product, serde_json::json!({"name": "nginx"}))
            .unwrap_err()
            .to_string();
        assert!(
            err.contains("身份/源码字段") && err.contains("name"),
            "{err}"
        );
        let err = parse(
            RecipeRole::Product,
            serde_json::json!({"requires": {"product": ["1.29"]}}),
        )
        .unwrap_err()
        .to_string();
        assert!(err.contains("顶层 requires"), "{err}");
        let err = parse(
            RecipeRole::ExternalComponent,
            serde_json::json!({"modes": ["static"], "default_mode": "static"}),
        )
        .unwrap_err()
        .to_string();
        assert!(err.contains("default_mode"), "{err}");

        // 顶层 modes / features / domain / toolchain 权限。
        let err = parse(
            RecipeRole::Product,
            serde_json::json!({"modes": ["static"]}),
        )
        .unwrap_err()
        .to_string();
        assert!(err.contains("不允许 modes"), "{err}");
        let err = parse(RecipeRole::ExternalComponent, serde_json::json!({}))
            .unwrap_err()
            .to_string();
        assert!(err.contains("缺少 modes"), "{err}");
        let err = parse(RecipeRole::Tool, serde_json::json!({"features": {"f": {}}}))
            .unwrap_err()
            .to_string();
        assert!(err.contains("tool 的 feature f 缺少 make"), "{err}");
        let err = parse(
            RecipeRole::Tool,
            serde_json::json!({"features": {"f": {"make": ["x"], "configure": ["--y"]}}}),
        )
        .unwrap_err()
        .to_string();
        assert!(
            err.contains("只允许 make / requires.commands / desc"),
            "{err}"
        );
        parse(
            RecipeRole::Tool,
            serde_json::json!({"features": {"f": {"make": ["x"], "requires": {"commands": ["patch"]}}}}),
        )
        .unwrap();
        let err = parse(
            RecipeRole::ExternalComponent,
            serde_json::json!({"modes": ["static"], "domain": {}}),
        )
        .unwrap_err()
        .to_string();
        assert!(err.contains("不允许 domain"), "{err}");
        let err = parse(
            RecipeRole::ExternalComponent,
            serde_json::json!({"modes": ["static"], "toolchain": {}}),
        )
        .unwrap_err()
        .to_string();
        assert!(err.contains("不允许 toolchain"), "{err}");
        // Dep / Tool 可以声明 toolchain，只写版本范围。
        let gxx =
            serde_json::json!({"gxx": [{"min": "10", "max": "", "cflags": "", "cxxflags": ""}]});
        parse(
            RecipeRole::Dep,
            serde_json::json!({"toolchain": gxx.clone()}),
        )
        .unwrap();
        parse(RecipeRole::Tool, serde_json::json!({"toolchain": gxx})).unwrap();
        let flagged = Toolchain {
            gxx: vec![ToolchainRange {
                min: "10".to_owned(),
                max: String::new(),
                cflags: String::new(),
                cxxflags: "-std=c++20".to_owned(),
            }],
            ..Default::default()
        };
        let err = flagged
            .validate_check_only("x.star", "dep:watcher")
            .unwrap_err()
            .to_string();
        assert!(
            err.contains("dep:watcher 的 toolchain 只能写版本范围"),
            "{err}"
        );

        // Feature 字段权限。
        let err = parse(
            RecipeRole::ExternalComponent,
            serde_json::json!({
                "modes": ["static"],
                "features": {"f": {"configure_options": {"--x": ["1"]}}}
            }),
        )
        .unwrap_err()
        .to_string();
        assert!(err.contains("configure_options"), "{err}");
        let err = parse(
            RecipeRole::Dep,
            serde_json::json!({"features": {"f": {"requires": {"product": ["8.5"]}}}}),
        )
        .unwrap_err()
        .to_string();
        assert!(err.contains("requires.commands"), "{err}");
        let err = parse(
            RecipeRole::ExternalComponent,
            serde_json::json!({
                "modes": ["static"],
                "features": {"f": {"artifacts": ["x"]}}
            }),
        )
        .unwrap_err()
        .to_string();
        assert!(err.contains("artifacts"), "{err}");
        let err = parse(
            RecipeRole::ExternalComponent,
            serde_json::json!({
                "modes": ["static"],
                "features": {"f": {"make": ["make extra"]}}
            }),
        )
        .unwrap_err()
        .to_string();
        assert!(err.contains("不允许 make"), "{err}");
        let err = parse(
            RecipeRole::Product,
            serde_json::json!({"features": {"f": {"make": ["make extra"]}}}),
        )
        .unwrap_err()
        .to_string();
        assert!(err.contains("不允许 make"), "{err}");
        let err = parse(
            RecipeRole::Dep,
            serde_json::json!({"features": {"f": {"make": [""]}}}),
        )
        .unwrap_err()
        .to_string();
        assert!(err.contains("空命令"), "{err}");
        parse(
            RecipeRole::Dep,
            serde_json::json!({"features": {"f": {"make": ["make extra"]}}}),
        )
        .unwrap();

        // desc 在 Component / Dep feature 里允许；Product 的 configure_options 允许。
        parse(
            RecipeRole::ExternalComponent,
            serde_json::json!({
                "modes": ["static"],
                "features": {"f": {"desc": "说明"}}
            }),
        )
        .unwrap();
        parse(
            RecipeRole::Dep,
            serde_json::json!({"features": {"f": {"desc": "说明"}}}),
        )
        .unwrap();
        parse(
            RecipeRole::Product,
            serde_json::json!({
                "features": {"f": {"configure_options": {"--with-x": ["1"]}}}
            }),
        )
        .unwrap();
    }

    #[test]
    fn nginx_package_declarations_load_once_and_keep_definition() {
        let resources = crate::package::Resources::discover(&dir()).unwrap();
        let (packages, sources) = resources.load().unwrap();
        let catalog = sources.to_catalog();
        let declarations = DeclarationCache::default();
        let platform = crate::platform::PlatformContext::default();
        let metas = load_package_metas(
            &resources.packages_root,
            &packages,
            &catalog,
            &declarations,
            &platform,
        )
        .unwrap();
        assert_eq!(
            declarations
                .entries
                .borrow()
                .keys()
                .filter(|key| key.role == RecipeRole::Product && key.product == "nginx")
                .count(),
            3
        );
        assert_eq!(
            metas
                .iter()
                .filter(|meta| meta.kind == Kind::Product && meta.name == "nginx")
                .count(),
            3
        );
        assert_eq!(
            metas
                .iter()
                .find(|meta| meta.kind == Kind::Product && meta.series.as_deref() == Some("1.29"))
                .unwrap()
                .features["xcrypt"],
            ["libxcrypt"]
        );

        let index = crate::bundle::ProductBundleIndex::load(&resources.root, &packages).unwrap();
        let entry = index.resolve("nginx", "1.29").unwrap();
        let layers = crate::bundle::BundleLayers::load_package(
            &resources.root,
            entry,
            &packages,
            &metas,
            &platform,
        )
        .unwrap();
        let bundle = layers.effective(&platform).unwrap();
        let selected = vec!["lua-nginx-module".to_owned()];
        let bindings = bind::resolve(
            &catalog,
            &bundle,
            &metas,
            "nginx",
            "1.29",
            &selected,
            &crate::lock::EffectivePins::default(),
            &platform,
            &BTreeMap::new(),
        )
        .unwrap();
        let version = catalog
            .product_version_for("nginx", "1.29", "1.29")
            .unwrap();
        let ctx = bind::context("nginx", "1.29", &version, &bindings);
        let reg = load_package_targets(
            &resources.packages_root,
            &packages,
            &catalog,
            &declarations,
            "product:nginx:1.29,1.30,1.31",
            "nginx",
            "1.29",
            &version,
            &metas,
            &bindings,
            &["xcrypt".to_owned()],
            &[],
            &ctx,
            &BTreeMap::new(),
            &platform,
        )
        .unwrap();
        let product = reg.product("nginx").unwrap();
        let definition = product
            .definition
            .as_ref()
            .expect("新路径应持有 BuildDefinition");
        assert!(definition.features.contains_key("xcrypt"));
        assert!(definition.domain.is_some());
        assert!(
            reg.targets
                .values()
                .all(|target| target.definition.is_some())
        );
        // 产品声明在 metas 阶段按每个系列求值一次，加载 ResolvedTarget 时命中缓存。
        assert_eq!(
            declarations
                .entries
                .borrow()
                .keys()
                .filter(|key| key.role == RecipeRole::Product && key.product == "nginx")
                .count(),
            3
        );
    }

    #[test]
    fn nginx_scoped_resolution_only_binds_demanded_slots() {
        let resources = crate::package::Resources::discover(&dir()).unwrap();
        let (packages, sources) = resources.load().unwrap();
        let catalog = sources.to_catalog();
        let declarations = DeclarationCache::default();
        let platform = crate::platform::PlatformContext::default();
        let metas = load_package_metas(
            &resources.packages_root,
            &packages,
            &catalog,
            &declarations,
            &platform,
        )
        .unwrap();
        let index = crate::bundle::ProductBundleIndex::load(&resources.root, &packages).unwrap();
        let entry = index.resolve("nginx", "1.29").unwrap();
        let layers = crate::bundle::BundleLayers::load_package(
            &resources.root,
            entry,
            &packages,
            &metas,
            &platform,
        )
        .unwrap();
        let bundle = layers.effective(&platform).unwrap();
        let (product_target, _) = load_package_product_target(
            &resources.packages_root,
            &packages,
            &catalog,
            &declarations,
            "product:nginx:1.29,1.30,1.31",
            "nginx",
            "1.29",
            "1.29.8",
            &metas,
            &platform,
        )
        .unwrap();
        let definition = product_target.definition.as_ref().unwrap();
        let base_slots: BTreeSet<String> = definition
            .needs
            .iter()
            .map(|need| need.slot().to_owned())
            .collect();
        assert_eq!(
            base_slots,
            BTreeSet::from(["pcre2".to_owned(), "openssl".to_owned(), "zlib".to_owned()])
        );
        let pins = crate::lock::EffectivePins::default();
        let dep_sources = BTreeMap::new();
        let bindings = bind::resolve_scoped_for_package(
            &catalog,
            &bundle,
            &metas,
            "nginx",
            "1.29",
            &[],
            &pins,
            &platform,
            &dep_sources,
            &BTreeSet::new(),
            &base_slots,
            "product:nginx:1.29,1.30,1.31",
        )
        .unwrap();
        let slots: BTreeSet<&str> = bindings.lines.keys().map(String::as_str).collect();
        assert_eq!(slots, BTreeSet::from(["openssl", "pcre2", "zlib"]));
        assert_eq!(bindings.lines["zlib"].package, "zlib-ng-compat");
        // 未选组件的依赖、未激活 Feature 的依赖都不应被预绑定。
        for unused in [
            "libxcrypt",
            "brotli",
            "luajit",
            "lua-resty-core",
            "lua-resty-lrucache",
            "lua-nginx-module",
            "ngx-brotli",
        ] {
            assert!(!bindings.lines.contains_key(unused), "不应预绑定 {unused}");
        }

        // Feature xcrypt 的 need(libxcrypt) 进入闭包后才有 libxcrypt。
        let mut with_feature = base_slots.clone();
        with_feature.insert("libxcrypt".to_owned());
        let bindings = bind::resolve_scoped_for_package(
            &catalog,
            &bundle,
            &metas,
            "nginx",
            "1.29",
            &[],
            &pins,
            &platform,
            &dep_sources,
            &BTreeSet::new(),
            &with_feature,
            "product:nginx:1.29,1.30,1.31",
        )
        .unwrap();
        assert_eq!(bindings.lines["libxcrypt"].line, "4.5");

        // 选中外部组件时只增加该组件和它声明的 needs，不带入未选组件的依赖。
        let component_bindings = bind::resolve_scoped_for_package(
            &catalog,
            &bundle,
            &metas,
            "nginx",
            "1.29",
            &["lua-nginx-module".to_owned()],
            &pins,
            &platform,
            &dep_sources,
            &BTreeSet::from(["lua-nginx-module".to_owned()]),
            &BTreeSet::new(),
            "product:nginx:1.29,1.30,1.31",
        )
        .unwrap();
        let component_target = load_package_component_target(
            &resources.packages_root,
            &packages,
            &catalog,
            &declarations,
            &product_target,
            "product:nginx:1.29,1.30,1.31",
            "nginx",
            "1.29",
            "1.29.8",
            "lua-nginx-module",
            &component_bindings,
            &metas,
            &platform,
        )
        .unwrap()
        .unwrap();
        let component_definition = component_target.definition.as_ref().unwrap();
        let mut active_slots = base_slots.clone();
        for need in &component_definition.needs {
            active_slots.insert(need.slot().to_owned());
        }
        let bindings = bind::resolve_scoped_for_package(
            &catalog,
            &bundle,
            &metas,
            "nginx",
            "1.29",
            &["lua-nginx-module".to_owned()],
            &pins,
            &platform,
            &dep_sources,
            &BTreeSet::from(["lua-nginx-module".to_owned()]),
            &active_slots,
            "product:nginx:1.29,1.30,1.31",
        )
        .unwrap();
        assert!(bindings.component_lines.contains_key("lua-nginx-module"));
        for expected in ["luajit", "lua-resty-core", "lua-resty-lrucache"] {
            assert!(bindings.lines.contains_key(expected), "缺少 {expected}");
        }
        assert!(!bindings.lines.contains_key("brotli"));
        assert!(!bindings.lines.contains_key("ngx-brotli"));
    }

    #[test]
    fn dep_constraints_are_validated_at_load() {
        fn dep_with(rule: ConstraintDecl) -> Target {
            let mut target = Target {
                kind: Kind::Dep,
                name: "demo".to_owned(),
                needs: vec![Need::from("zstd")],
                constraints: vec![rule],
                ..Target::default()
            };
            target.features.insert("x".to_owned(), Feature::default());
            target.features.insert("y".to_owned(), Feature::default());
            target
        }
        fn rule(when: (&str, &str), fact: ConstraintFact) -> ConstraintDecl {
            ConstraintDecl {
                id: "r".to_owned(),
                when: ConstraintWhen {
                    variant: when.0.to_owned(),
                    feature: when.1.to_owned(),
                    ..Default::default()
                },
                fact,
                reason: String::new(),
            }
        }
        let link = |dep: &str, variant: &str| ConstraintFact {
            unit: "self".to_owned(),
            dep: dep.to_owned(),
            variant: variant.to_owned(),
            ..Default::default()
        };
        let feature = |name: &str, enabled: bool| ConstraintFact {
            unit: "self".to_owned(),
            feature: name.to_owned(),
            enabled: Some(enabled),
            ..Default::default()
        };
        let path = std::path::Path::new("demo.star");
        let check = |target: Target| target.validate_dep_constraints(&path.display());
        check(dep_with(rule(("static", ""), link("zstd", "shared")))).unwrap();
        check(dep_with(rule(("", "x"), feature("y", false)))).unwrap();
        for (target, expected) in [
            (
                dep_with(rule(("", ""), link("zstd", "shared"))),
                "缺少 when.variant 或 when.feature",
            ),
            (
                dep_with(rule(("both", ""), link("zstd", "shared"))),
                "when.variant=both 不合法",
            ),
            (
                dep_with(rule(("", "nope"), feature("y", false))),
                "when.feature=nope 不是它声明的 feature",
            ),
            (
                dep_with(rule(("static", ""), link("openssl", "shared"))),
                "fact.dep=openssl 不在它的 needs",
            ),
            (
                dep_with(rule(("", "x"), feature("nope", true))),
                "fact.feature=nope 不是它声明的 feature",
            ),
            (
                dep_with(rule(
                    ("static", ""),
                    ConstraintFact {
                        unit: "parent".to_owned(),
                        ..link("zstd", "shared")
                    },
                )),
                "fact.unit 必须是 self",
            ),
            (
                dep_with(rule(
                    ("static", ""),
                    ConstraintFact {
                        feature: "x".to_owned(),
                        ..link("zstd", "shared")
                    },
                )),
                "不能同时写 dep/variant 和 feature/enabled",
            ),
        ] {
            let err = check(target).unwrap_err().to_string();
            assert!(err.contains(expected), "{err}");
        }
    }

    #[test]
    fn feature_requires_dep_checks_final_managed_binding() {
        let mut product = Target {
            kind: Kind::Product,
            name: "demo".to_owned(),
            version: "1.0".to_owned(),
            series: "1.0".to_owned(),
            needs: vec![Need::from("openssl")],
            ..Target::default()
        };
        product.features.insert(
            "tls".to_owned(),
            Feature {
                requires: Requires {
                    dep: BTreeMap::from([("openssl".to_owned(), vec!["3.5".to_owned()])]),
                    ..Default::default()
                },
                ..Default::default()
            },
        );
        let mut reg = Registry::from_targets(vec![product]).unwrap();
        reg.dep_sources
            .insert("openssl".to_owned(), DepSource::Bundled);
        let availability =
            feature_available(&reg, reg.get("product:demo@1.0").unwrap(), "tls").unwrap();
        let FeatureAvailability::Unavailable { reason } = availability else {
            panic!("非 managed 来源必须是不可用");
        };
        assert!(
            reason.contains("managed") && reason.contains("bundled"),
            "{reason}"
        );

        let product = reg.get("product:demo@1.0").unwrap().clone();
        let mut dep_target = Target {
            kind: Kind::Dep,
            name: "openssl".to_owned(),
            version: "3.5.10".to_owned(),
            line: "3.5".to_owned(),
            ..Target::default()
        };
        dep_target.build = Some(crate::flow::BuildFlow::Autoconf(
            crate::flow::AutoconfFlow {
                script: "./configure".to_owned(),
                configure: vec![],
                make: vec![],
                shared: None,
                static_: None,
            },
        ));
        let mut reg = Registry::from_targets(vec![product, dep_target]).unwrap();
        reg.dep_sources
            .insert("openssl".to_owned(), DepSource::Managed);
        assert_eq!(
            feature_available(&reg, reg.get("product:demo@1.0").unwrap(), "tls").unwrap(),
            FeatureAvailability::Available
        );
    }

    #[test]
    fn feature_requires_dep_accepts_logical_slot_line_for_provider() {
        let mut product = Target {
            kind: Kind::Product,
            name: "demo".to_owned(),
            version: "1.0".to_owned(),
            series: "1.0".to_owned(),
            needs: vec![Need::from("zlib")],
            ..Target::default()
        };
        product.features.insert(
            "compat".to_owned(),
            Feature {
                requires: Requires {
                    dep: BTreeMap::from([("zlib".to_owned(), vec!["1.3".to_owned()])]),
                    ..Default::default()
                },
                ..Default::default()
            },
        );
        let mut dep_target = Target {
            kind: Kind::Dep,
            name: "zlib".to_owned(),
            package: "zlib-ng-compat".to_owned(),
            version: "2.3.3".to_owned(),
            line: "2.3".to_owned(),
            slot_line: "1.3".to_owned(),
            ..Target::default()
        };
        dep_target.build = Some(crate::flow::BuildFlow::Autoconf(
            crate::flow::AutoconfFlow {
                script: "./configure".to_owned(),
                configure: vec![],
                make: vec![],
                shared: None,
                static_: None,
            },
        ));
        let reg = Registry::from_targets(vec![product, dep_target]).unwrap();
        assert_eq!(
            feature_available(&reg, reg.get("product:demo@1.0").unwrap(), "compat").unwrap(),
            FeatureAvailability::Available
        );
    }
}

#[cfg(test)]
mod build_type_tests {
    use super::*;
    use crate::flow::{AutoconfFlow, BuildFlow, BuildType};

    fn dir() -> PathBuf {
        PathBuf::from(env!("CARGO_MANIFEST_DIR"))
    }

    fn dep(name: &str, shared: bool, static_: bool) -> Target {
        let kind = |on: &[&str], artifacts: &[&str]| {
            Some(BuildType {
                on: on.iter().map(|arg| (*arg).to_owned()).collect(),
                off: vec![],
                artifacts: artifacts.iter().map(|arg| (*arg).to_owned()).collect(),
            })
        };
        Target {
            kind: Kind::Dep,
            name: name.to_owned(),
            version: "1".to_owned(),
            url: format!("https://example.com/{name}.tar.gz"),
            build: Some(BuildFlow::Autoconf(AutoconfFlow {
                script: "./configure".to_owned(),
                configure: vec!["--prefix={prefix}".to_owned()],
                make: vec![],
                shared: if shared {
                    kind(&[], &["lib/libdemo.so"])
                } else {
                    None
                },
                static_: if static_ {
                    kind(&["--enable-static"], &["lib/libdemo.a"])
                } else {
                    None
                },
            })),
            ..Target::default()
        }
    }

    #[test]
    fn variant_targets_pick_their_own_artifacts() {
        let reg = Registry::from_targets([dep("both", true, true)]).unwrap();
        let target = reg.get("dep:both").unwrap();
        let shared =
            crate::variant::target_for_variant(target, Some(crate::variant::Variant::Shared))
                .unwrap();
        let static_ =
            crate::variant::target_for_variant(target, Some(crate::variant::Variant::Static))
                .unwrap();
        assert_eq!(shared.dep_artifacts(), ["lib/libdemo.so"]);
        assert_eq!(static_.dep_artifacts(), ["lib/libdemo.a"]);
        // 变体不改 recipe 声明的 configure，参数由 flow 解释时追加。
        assert_eq!(
            static_.declared_configure(),
            &["--prefix={prefix}".to_owned()]
        );
    }

    #[test]
    fn missing_variant_is_an_error() {
        let reg = Registry::from_targets([dep("only-shared", true, false)]).unwrap();
        let target = reg.get("dep:only-shared").unwrap();
        let err = crate::variant::target_for_variant(target, Some(crate::variant::Variant::Static))
            .unwrap_err()
            .to_string();
        assert!(err.contains("没有 static 变体"), "{err}");
    }

    #[test]
    fn dep_spec_source_is_recorded_for_state_and_scheme() {
        let reg = Registry::default();
        let specs = crate::lock::parse_dep_specs(&["lz4=source:managed".to_owned()]).unwrap();
        let mut sel = Selection::default();
        sel.apply_dep_specs(&reg, &specs).unwrap();
        // 显式来源要留在 dep_intents 里，set_deps 和 scheme 都从这里读；
        // 只有没写 source 时才保持 None，按默认链决定。
        assert_eq!(sel.dep_intents["lz4"].source.as_deref(), Some("managed"));

        let specs = crate::lock::parse_dep_specs(&["lz4=version:1.10".to_owned()]).unwrap();
        let mut sel = Selection::default();
        sel.apply_dep_specs(&reg, &specs).unwrap();
        assert!(sel.dep_intents["lz4"].source.is_none());
    }

    #[test]
    fn php_86_dependency_and_autoconf_packages_declare_valid_definitions() {
        let resources = crate::package::Resources::discover(&dir()).unwrap();
        let (packages, sources) = resources.load().unwrap();
        let catalog = sources.to_catalog();
        let declarations = DeclarationCache::default();
        let platform = crate::platform::PlatformContext::default();
        let metas = load_package_metas(
            &resources.packages_root,
            &packages,
            &catalog,
            &declarations,
            &platform,
        )
        .unwrap();
        let deps = [
            "aom",
            "avif",
            "bzip2",
            "freetype",
            "icu",
            "jbigkit",
            "krb5",
            "lerc",
            "brotli",
            "libcurl",
            "libde265",
            "libffi",
            "libheif",
            "libidn2",
            "libimagequant",
            "libjpeg-turbo",
            "libpng",
            "libpsl",
            "libsodium",
            "libssh",
            "libssh2",
            "libtiff",
            "libultrahdr",
            "libunistring",
            "libxml2",
            "libzip",
            "nghttp2",
            "oniguruma",
            "openldap",
            "sqlite",
            "webp",
            "xz",
            "zstd",
        ];
        for name in deps {
            let package = packages
                .packages
                .iter()
                .find(|package| package.kind == Kind::Dep && package.name == name)
                .unwrap_or_else(|| panic!("缺少 dep package {name}"));
            let lines = catalog.lines(name).unwrap();
            let (line, artifacts) = lines.iter().next().unwrap();
            let artifact = artifacts.last().unwrap();
            let target = load_package_dep_target(
                &resources.packages_root,
                &packages,
                &catalog,
                &declarations,
                package,
                name,
                line,
                line,
                artifact,
                &metas,
                &platform,
            )
            .unwrap();
            assert_eq!(target.name, name);
            assert!(target.definition.is_some(), "{name} 缺少 BuildDefinition");
        }
        assert_eq!(
            packages
                .packages
                .iter()
                .find(|package| package.name == "jbigkit")
                .unwrap()
                .provides["2.2"]["jbig"],
            ["2.2"]
        );
        assert_eq!(
            packages
                .packages
                .iter()
                .find(|package| package.name == "libjpeg-turbo")
                .unwrap()
                .provides["3.1"]["jpeg"],
            ["3.1"]
        );

        let defs = read_defs(&resources.packages_root).unwrap();
        let host = crate::host_commands::Env::load(&resources.packages_root, &platform.os).unwrap();
        let host_ctx = host.recipe_ctx();
        let package = packages
            .packages
            .iter()
            .find(|package| package.kind == Kind::Tool && package.name == "autoconf")
            .unwrap();
        let lines = catalog.lines("autoconf").unwrap();
        let (line, artifacts) = lines.iter().next().unwrap();
        let artifact = artifacts.last().unwrap();
        let record = source_record_json(line, &artifact.version, &artifact.url, &artifact.sha256);
        let definition = package_declaration(
            &declarations,
            &defs,
            RecipeRole::Tool,
            package,
            package.recipe_path(),
            &package.name,
            None,
            None,
            None,
            Some(&record),
            &host_ctx,
            &platform,
        )
        .unwrap();
        assert_eq!(
            definition.artifacts,
            ["bin/autoconf"],
            "autoconf BuildDefinition 缺少产物"
        );
    }

    #[test]
    fn platform_bundle_carries_php_shared_defaults_into_new_path() {
        let resources = crate::package::Resources::discover(&dir()).unwrap();
        let (packages, sources) = resources.load().unwrap();
        let catalog = sources.to_catalog();
        let declarations = DeclarationCache::default();
        let platform = crate::platform::PlatformContext::default();
        let metas = load_package_metas(
            &resources.packages_root,
            &packages,
            &catalog,
            &declarations,
            &platform,
        )
        .unwrap();
        let index = crate::bundle::ProductBundleIndex::load(&resources.root, &packages).unwrap();
        let entry = index.resolve("nginx", "1.29").unwrap();
        let layers = crate::bundle::BundleLayers::load_package(
            &resources.root,
            entry,
            &packages,
            &metas,
            &platform,
        )
        .unwrap();
        let bundle = layers.effective(&platform).unwrap();
        assert_eq!(bundle.dep_lines["jpeg"], "libjpeg-turbo@3.1");
        assert_eq!(bundle.dep_lines["bzip2"], "bzip2@1.0");
        assert_eq!(bundle.dep_lines["xz"], "xz@5.8");
        assert_eq!(bundle.dep_lines["zstd"], "zstd@1.6");
        assert_eq!(bundle.dep_lines["libunistring"], "1.5");
        assert_eq!(bundle.dep_lines["libidn2"], "2.3");
        assert_eq!(bundle.dep_lines["libpsl"], "0.23");
        assert_eq!(bundle.dep_lines["libssh"], "0.11");
        assert_eq!(bundle.dep_lines["krb5"], "1.22");
        assert_eq!(bundle.dep_lines["openldap"], "2.6");
        assert!(bundle.dep_lines.contains_key("zlib"));
        let dep_features = |slot: &str, package: &str, line: &str| -> Vec<String> {
            bundle
                .dep_options
                .get(&crate::options::DepOptionKey {
                    slot: slot.to_owned(),
                    package: package.to_owned(),
                    line: line.to_owned(),
                })
                .map(|options| options.features.keys().cloned().collect())
                .unwrap_or_default()
        };
        for (slot, package, line, feature) in [
            ("libcurl", "libcurl", "8.23", "ssl"),
            ("libcurl", "libcurl", "8.23", "nghttp2"),
            ("libcurl", "libcurl", "8.23", "zlib"),
            ("libcurl", "libcurl", "8.23", "libidn2"),
            ("libzip", "libzip", "1.12", "bzip2"),
            ("libzip", "libzip", "1.12", "lzma"),
            ("libzip", "libzip", "1.12", "zstd"),
            ("libtiff", "libtiff", "4.7", "webp"),
            ("libtiff", "libtiff", "4.7", "zstd"),
            ("libtiff", "libtiff", "4.7", "lzma"),
            ("libtiff", "libtiff", "4.7", "jbig"),
            ("libtiff", "libtiff", "4.7", "lerc"),
        ] {
            assert!(
                dep_features(slot, package, line).contains(&feature.to_owned()),
                "缺少 {slot} {package}@{line} 的默认 feature {feature}"
            );
        }
        #[cfg(target_arch = "x86_64")]
        assert!(
            dep_features("jpeg", "libjpeg-turbo", "3.1").contains(&"simd".to_owned()),
            "x86_64 应匹配 jpeg 的 simd 覆盖"
        );
    }

    #[test]
    fn php_85_external_components_and_dependencies_declare_valid_definitions() {
        let resources = crate::package::Resources::discover(&dir()).unwrap();
        let (packages, sources) = resources.load().unwrap();
        let catalog = sources.to_catalog();
        let declarations = DeclarationCache::default();
        let platform = crate::platform::PlatformContext::default();
        let metas = load_package_metas(
            &resources.packages_root,
            &packages,
            &catalog,
            &declarations,
            &platform,
        )
        .unwrap();

        for name in [
            "libyaml",
            "libmemcached",
            "imagemagick",
            "rabbitmq-c",
            "librdkafka",
        ] {
            let package = packages
                .packages
                .iter()
                .find(|package| package.kind == Kind::Dep && package.name == name)
                .unwrap_or_else(|| panic!("缺少 dep package {name}"));
            let lines = catalog.lines(name).unwrap();
            let (line, artifacts) = lines.iter().next().unwrap();
            let artifact = artifacts.last().unwrap();
            let target = load_package_dep_target(
                &resources.packages_root,
                &packages,
                &catalog,
                &declarations,
                package,
                name,
                line,
                line,
                artifact,
                &metas,
                &platform,
            )
            .unwrap();
            assert_eq!(target.name, name);
            assert!(target.definition.is_some(), "{name} 缺少 BuildDefinition");
        }

        let defs = read_defs(&resources.packages_root).unwrap();
        let host = crate::host_commands::Env::load(&resources.packages_root, &platform.os).unwrap();
        let host_ctx = host.recipe_ctx();
        for name in [
            "amqp",
            "apcu",
            "igbinary",
            "imagick",
            "memcached",
            "msgpack",
            "protobuf",
            "rdkafka",
            "redis",
            "swoole",
            "xdebug",
            "yaml",
        ] {
            let package = packages
                .packages
                .iter()
                .find(|package| package.kind == Kind::Component && package.name == name)
                .unwrap_or_else(|| panic!("缺少 component package {name}"));
            for (line, compat) in &package.compat {
                let series = compat.series.first().unwrap();
                let artifact = catalog
                    .lines(&package.catalog)
                    .and_then(|lines| lines.get(line))
                    .and_then(|artifacts| artifacts.last())
                    .unwrap_or_else(|| panic!("{name} {line} 缺少源码记录"));
                let record =
                    source_record_json(line, &artifact.version, &artifact.url, &artifact.sha256);
                let definition = package_declaration(
                    &declarations,
                    &defs,
                    RecipeRole::ExternalComponent,
                    package,
                    package.recipe_path(),
                    name,
                    Some("php"),
                    Some(series),
                    Some("8.5.13"),
                    Some(&record),
                    &host_ctx,
                    &platform,
                )
                .unwrap_or_else(|error| panic!("{name} {line} 声明失败：{error}"));
                assert_eq!(definition.modes, ["static", "shared"], "{name} {line}");
                assert!(!definition.ini.is_empty(), "{name} {line} 缺少 ini");
            }
        }
    }

    #[test]
    fn php_lto_profiles_match_compiler_global_register_rules() {
        let resources = crate::package::Resources::discover(&dir()).unwrap();
        let (packages, sources) = resources.load().unwrap();
        let catalog = sources.to_catalog();
        let defs = read_defs(&resources.packages_root).unwrap();
        let platform = crate::platform::PlatformContext::default();
        let host = crate::host_commands::Env::load(&resources.packages_root, &platform.os).unwrap();
        let host_ctx = host.recipe_ctx();
        let arch = platform.target.triple.split('-').next().unwrap();
        let expected = match arch {
            "x86_64" => Some("-ffixed-r14 -ffixed-r15"),
            "i386" | "i686" => Some("-ffixed-esi -ffixed-edi"),
            "aarch64" => Some("-ffixed-x27 -ffixed-x28"),
            "powerpc64" | "powerpc64le" => Some("-ffixed-r14 -ffixed-r15"),
            "riscv64gc" | "riscv64" => Some("-ffixed-x18 -ffixed-x19"),
            _ => None,
        };

        for series in ["7.4", "8.0", "8.1", "8.2", "8.3", "8.4", "8.5", "8.6"] {
            let package = packages
                .packages
                .iter()
                .find(|package| {
                    package.kind == Kind::Product
                        && package.product.as_deref() == Some("php")
                        && package.series.iter().any(|item| item == series)
                })
                .unwrap_or_else(|| panic!("缺少 php {series} Product Package"));
            let artifact = catalog
                .get(&package.catalog, series)
                .unwrap_or_else(|| panic!("缺少 php {series} catalog"));
            let record =
                source_record_json(series, &artifact.version, &artifact.url, &artifact.sha256);
            let mut declarations = DeclarationCache::default();
            declarations.set_lto(true, false);
            let enabled = package_declaration(
                &declarations,
                &defs,
                RecipeRole::Product,
                package,
                package.recipe_path(),
                "php",
                Some("php"),
                Some(series),
                Some(&artifact.version),
                Some(&record),
                &host_ctx,
                &platform,
            )
            .unwrap_or_else(|error| panic!("php {series} LTO 声明失败：{error}"));
            assert_eq!(enabled.lto, Some(crate::lto::RecipeLto::On), "{series}");
            if series == "8.6" {
                // 8.6 由上游 Zend.m4 / libtool 2.5 自动处理，recipe 不额外写 LDFLAGS 或补丁。
                assert!(!enabled.profile.env.contains_key("LDFLAGS"), "{series}");
                assert!(
                    enabled
                        .prepare
                        .iter()
                        .all(|line| !line.contains("ltmain.sh")),
                    "{series}"
                );
            } else {
                assert_eq!(
                    enabled.profile.env.get("LDFLAGS").map(String::as_str),
                    expected,
                    "{series}"
                );
                assert!(
                    enabled
                        .prepare
                        .iter()
                        .any(|line| line.contains("build/ltmain.sh")),
                    "{series} 应修补旧版 libtool 的 ltmain.sh"
                );
            }

            declarations.set_lto(false, false);
            let disabled = package_declaration(
                &declarations,
                &defs,
                RecipeRole::Product,
                package,
                package.recipe_path(),
                "php",
                Some("php"),
                Some(series),
                Some(&artifact.version),
                Some(&record),
                &host_ctx,
                &platform,
            )
            .unwrap_or_else(|error| panic!("php {series} 关闭 LTO 声明失败：{error}"));
            assert_eq!(disabled.lto, Some(crate::lto::RecipeLto::On), "{series}");
            assert!(
                !disabled.profile.env.contains_key("LDFLAGS"),
                "{series} 关闭 LTO 不应注入固定寄存器参数"
            );
            assert!(
                disabled
                    .prepare
                    .iter()
                    .all(|line| !line.contains("ltmain.sh")),
                "{series} 关闭 LTO 不应修补 libtool"
            );
        }
    }

    #[test]
    fn frankenphp_closure_declares_valid_definitions() {
        let resources = crate::package::Resources::discover(&dir()).unwrap();
        let (packages, sources) = resources.load().unwrap();
        let catalog = sources.to_catalog();
        let declarations = DeclarationCache::default();
        let platform = crate::platform::PlatformContext::default();
        let metas = load_package_metas(
            &resources.packages_root,
            &packages,
            &catalog,
            &declarations,
            &platform,
        )
        .unwrap();
        let frankenphp = metas
            .iter()
            .find(|meta| meta.kind == Kind::Product && meta.name == "frankenphp")
            .unwrap();
        assert_eq!(frankenphp.series.as_deref(), Some("1.14"));
        assert_eq!(frankenphp.version, "1.14.0");

        let package = packages
            .packages
            .iter()
            .find(|package| package.kind == Kind::Dep && package.name == "watcher")
            .unwrap();
        let artifact = catalog.get("watcher", "0.14").unwrap();
        let target = load_package_dep_target(
            &resources.packages_root,
            &packages,
            &catalog,
            &declarations,
            package,
            "watcher",
            "0.14",
            "0.14",
            artifact,
            &metas,
            &platform,
        )
        .unwrap();
        let definition = target.definition.as_ref().unwrap();
        assert!(definition.build.is_some());
        assert_eq!(definition.artifacts, ["include/wtr/watcher-c.h"]);
        assert!(
            definition
                .build
                .as_ref()
                .unwrap()
                .build_type_artifacts("shared")
                .contains(&"lib/libwatcher-c.so".to_owned())
        );

        let defs = read_defs(&resources.packages_root).unwrap();
        let host = crate::host_commands::Env::load(&resources.packages_root, &platform.os).unwrap();
        let host_ctx = host.recipe_ctx();

        let go_package = packages
            .packages
            .iter()
            .find(|package| package.kind == Kind::Tool && package.name == "go")
            .unwrap();
        let go_artifact = catalog.get("go", "1.27").unwrap();
        let go_record = source_record_json(
            "1.27",
            &go_artifact.version,
            &go_artifact.url,
            &go_artifact.sha256,
        );
        let go = package_declaration(
            &declarations,
            &defs,
            RecipeRole::Tool,
            go_package,
            go_package.recipe_path(),
            "go",
            None,
            None,
            None,
            Some(&go_record),
            &host_ctx,
            &platform,
        )
        .unwrap();
        assert!(go.prebuilt);
        assert!(go.artifacts.contains(&"bin/go".to_owned()));

        let xcaddy_package = packages
            .packages
            .iter()
            .find(|package| package.kind == Kind::Tool && package.name == "xcaddy")
            .unwrap();
        let xcaddy_record = source_record_json("", "0.4.7", "", "");
        let xcaddy = package_declaration(
            &declarations,
            &defs,
            RecipeRole::Tool,
            xcaddy_package,
            xcaddy_package.recipe_path(),
            "xcaddy",
            None,
            None,
            None,
            Some(&xcaddy_record),
            &host_ctx,
            &platform,
        )
        .unwrap();
        assert!(!xcaddy.prebuilt);
        assert!(
            xcaddy
                .tools
                .iter()
                .any(|tool| tool.name == "go" && tool.min == "1.27")
        );
        assert!(xcaddy.build.is_some());

        let product_package = packages.product_named_series("frankenphp", "1.14").unwrap();
        let product_record = source_record_json("1.14", "1.14.0", "", "");
        let product = package_declaration(
            &declarations,
            &defs,
            RecipeRole::Product,
            product_package,
            product_package.recipe_path(),
            "frankenphp",
            Some("frankenphp"),
            Some("1.14"),
            Some("1.14.0"),
            Some(&product_record),
            &host_ctx,
            &platform,
        )
        .unwrap();
        let needs: Vec<&str> = product.needs.iter().map(|need| need.slot()).collect();
        assert_eq!(needs, ["watcher", "brotli"]);
        assert_eq!(product.artifacts, ["bin/frankenphp"]);
        assert!(product.build.is_some());
        assert!(product.domain.as_ref().unwrap().get("php_path").is_some());
        // C++ 要求由依赖 watcher 自己声明，产品只声明 gcc。
        assert!(product.toolchain.as_ref().unwrap().gxx.is_empty());
        assert!(
            product
                .profile
                .tools
                .iter()
                .any(|tool| tool.name == "xcaddy" && tool.min == "0.4.7")
        );
        assert_eq!(product.profile.verify, ["{tree}/bin/frankenphp", "version"]);
    }

    #[test]
    fn greatsql_closure_declares_valid_definitions() {
        let resources = crate::package::Resources::discover(&dir()).unwrap();
        let (packages, sources) = resources.load().unwrap();
        let catalog = sources.to_catalog();
        let mut declarations = DeclarationCache::default();
        declarations.set_lto(true, true);
        let platform = crate::platform::PlatformContext::default();
        let metas = load_package_metas(
            &resources.packages_root,
            &packages,
            &catalog,
            &declarations,
            &platform,
        )
        .unwrap();
        let greatsql = metas
            .iter()
            .find(|meta| meta.kind == Kind::Product && meta.name == "greatsql")
            .unwrap();
        assert_eq!(greatsql.series.as_deref(), Some("8.4"));
        assert_eq!(greatsql.version, "8.4.4-5");

        let defs = read_defs(&resources.packages_root).unwrap();
        let host = crate::host_commands::Env::load(&resources.packages_root, &platform.os).unwrap();
        let host_ctx = host.recipe_ctx();

        let product_package = packages.product("greatsql").unwrap();
        let product_artifact = catalog.get("greatsql", "8.4").unwrap();
        let product_record = source_record_json(
            "8.4",
            &product_artifact.version,
            &product_artifact.url,
            &product_artifact.sha256,
        );
        let product = package_declaration(
            &declarations,
            &defs,
            RecipeRole::Product,
            product_package,
            product_package.recipe_path(),
            "greatsql",
            Some("greatsql"),
            Some("8.4"),
            Some("8.4.4-5"),
            Some(&product_record),
            &host_ctx,
            &platform,
        )
        .unwrap();
        let needs: Vec<&str> = product.needs.iter().map(|need| need.slot()).collect();
        assert_eq!(
            needs,
            [
                "openssl",
                "libaio",
                "ncurses",
                "zlib",
                "zstd",
                "icu",
                "libcurl",
                "lz4",
                "protobuf",
                "rapidjson",
                "editline",
                "tirpc",
            ]
        );
        let openssl = product
            .needs
            .iter()
            .find(|need| need.slot() == "openssl")
            .unwrap();
        assert_eq!(
            openssl.source_set(),
            BTreeSet::from([DepSource::Managed, DepSource::System])
        );
        let rocksdb = product.features.get("rocksdb").unwrap();
        assert!(rocksdb.configure.contains(&"-DWITH_ROCKSDB=ON".to_owned()));
        assert!(rocksdb.disable.contains(&"-DWITH_ROCKSDB=OFF".to_owned()));
        assert_eq!(rocksdb.artifacts, ["lib/plugin/ha_rocksdb.so"]);
        let router = product.features.get("router").unwrap();
        assert!(router.configure.contains(&"-DWITH_ROUTER=ON".to_owned()));
        assert!(router.disable.contains(&"-DWITH_ROUTER=OFF".to_owned()));
        assert_eq!(
            router.artifacts,
            ["bin/mysqlrouter", "bin/mysqlrouter_keyring"]
        );
        assert_eq!(router.verify, ["{tree}/bin/mysqlrouter --version"]);
        assert_eq!(product.artifacts, ["bin/mysqld"]);
        assert!(product.build.is_some());
        assert_eq!(product.lto, Some(crate::lto::RecipeLto::SelfManaged));
        assert!(
            product
                .build
                .as_ref()
                .unwrap()
                .configure()
                .contains(&"-DWITH_LTO=ON".to_owned())
        );
        assert_eq!(product.toolchain.as_ref().unwrap().gcc[0].min, "11");
        assert_eq!(product.profile.runtime.lib_dir, "lib/phprt");
        assert_eq!(product.profile.runtime.self_managed, ["openssl"]);
        assert!(
            product
                .profile
                .tools
                .iter()
                .any(|tool| tool.name == "rpcgen" && tool.min == "1.4")
        );

        for (slot, package_name, line) in [
            ("abseil", "abseil", "20230802"),
            ("libaio", "libaio", "0.3"),
            ("ncurses", "ncurses", "6.5"),
            ("lz4", "lz4", "1.10"),
            ("rapidjson", "rapidjson", "1.1"),
            ("editline", "libedit", "3.1"),
            ("tirpc", "libtirpc", "1.3"),
            ("protobuf", "protobuf", "24"),
        ] {
            let package = packages
                .packages
                .iter()
                .find(|package| package.kind == Kind::Dep && package.name == package_name)
                .unwrap();
            let artifact = catalog.get(package_name, line).unwrap();
            let target = load_package_dep_target(
                &resources.packages_root,
                &packages,
                &catalog,
                &declarations,
                package,
                slot,
                line,
                line,
                artifact,
                &metas,
                &platform,
            )
            .unwrap();
            let definition = target.definition.as_ref().unwrap();
            assert!(definition.build.is_some(), "{package_name}");
            assert_eq!(target.name, slot, "{package_name}");
            if package_name == "libaio" {
                assert_eq!(target.lto, Some(crate::lto::RecipeLto::Off));
            }
            if package_name == "protobuf" {
                assert_eq!(definition.needs, ["abseil"]);
                let build = definition.build.as_ref().unwrap();
                let shared = build.build_type("shared").unwrap();
                assert!(
                    shared
                        .on
                        .contains(&"-Dprotobuf_HAVE_LD_VERSION_SCRIPT=OFF".to_owned())
                );
            }
            if package_name == "libedit" {
                assert_eq!(definition.needs, ["ncurses"]);
            }
        }

        let rpcgen_package = packages
            .packages
            .iter()
            .find(|package| package.kind == Kind::Tool && package.name == "rpcgen")
            .unwrap();
        let rpcgen_artifact = catalog.get("rpcgen", "1.4").unwrap();
        let rpcgen_record = source_record_json(
            "1.4",
            &rpcgen_artifact.version,
            &rpcgen_artifact.url,
            &rpcgen_artifact.sha256,
        );
        let rpcgen = package_declaration(
            &declarations,
            &defs,
            RecipeRole::Tool,
            rpcgen_package,
            rpcgen_package.recipe_path(),
            "rpcgen",
            None,
            None,
            None,
            Some(&rpcgen_record),
            &host_ctx,
            &platform,
        )
        .unwrap();
        assert_eq!(rpcgen.artifacts, ["bin/rpcgen"]);
        assert!(rpcgen.build.is_some());
    }
}
