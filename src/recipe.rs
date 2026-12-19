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
    #[serde(default)]
    pub configure: Vec<String>,
    /// 可组合的 configure 选项：选项名 -> 参数值列表。同一个选项的多个值合并成一条
    /// 参数，避免单值选项（如 nginx 的 `--with-ld-opt`）被后者覆盖。只用于产品 feature。
    #[serde(default)]
    pub configure_options: BTreeMap<String, Vec<String>>,
    /// feature 未启用时应用的参数（关闭上游自动探测或上游默认 ON 的选项）。
    #[serde(default)]
    pub disable: Vec<String>,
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
    /// 展示在 `list` 的说明；不参与构建。Product / Component / Dep feature 都可写。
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
    fn validate(&self, at: &str) -> Result<()> {
        if self.gcc.is_empty() && self.gxx.is_empty() {
            bail!("{at}: toolchain 至少要声明 gcc 或 gxx 中的一项");
        }
        validate_ranges(&self.gcc, "gcc", "cflags", at)?;
        validate_ranges(&self.gxx, "gxx", "cxxflags", at)?;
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
        let wrong = if flag_field == "cflags" {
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
    }

    fn validate(&self, at: &str) -> Result<()> {
        validate_tools(&self.tools, at)?;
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

/// 约束的生效条件：目前只支持组件以某个 mode 挂载。
#[derive(Debug, Clone, Default, PartialEq, Eq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct ConstraintWhen {
    pub mode: String,
}

/// 约束描述的事实：某个 link unit 对依赖链接方式的选择。
#[derive(Debug, Clone, Default, PartialEq, Eq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct ConstraintFact {
    /// 方向：目前只有 `parent`（父产品主 unit）。
    pub unit: String,
    /// 依赖槽名。
    pub dep: String,
    /// 链接方式：`shared` / `static`。
    pub variant: String,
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
    #[serde(default)]
    pub tools: Vec<ToolSpec>,
    #[serde(default)]
    pub toolchain: Option<Toolchain>,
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
    #[serde(default)]
    pub prepare: Vec<String>,
    #[serde(default)]
    pub feature_checks: BTreeMap<String, FeatureCheck>,
    #[serde(default)]
    pub features: BTreeMap<String, Feature>,
    #[serde(default)]
    pub ignored: BTreeMap<String, String>,
    #[serde(default)]
    pub configure: Vec<String>,
    #[serde(default)]
    pub configure_options: BTreeMap<String, Vec<String>>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub build: Option<crate::flow::BuildFlow>,
    #[serde(default)]
    pub artifacts: Vec<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub rebuild: Option<String>,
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

        // 顶层 features：Tool 不允许；其余四种角色允许。
        if role == RecipeRole::Tool && !self.features.is_empty() {
            bail!("{at}: tool 不支持 features");
        }

        // 顶层 domain：Product 专属。
        if role != RecipeRole::Product && self.domain.is_some() {
            bail!("{at}: {role_name} 不允许 domain（只用于 Product Recipe）");
        }
        // 顶层 toolchain：Product 专属。
        if role != RecipeRole::Product && self.toolchain.is_some() {
            bail!("{at}: {role_name} 不允许 toolchain（只用于 Product Recipe）");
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
                    ("prepare", !self.prepare.is_empty()),
                    ("ignored", !self.ignored.is_empty()),
                    ("feature_checks", !self.feature_checks.is_empty()),
                    ("rebuild", self.rebuild.is_some()),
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
                    ("build", self.build.is_some()),
                ] {
                    if present {
                        bail!("{at}: {role_name} 不允许字段 {name}");
                    }
                }
            }
            RecipeRole::Dep => {
                for (name, present) in [
                    ("toolchain", self.toolchain.is_some()),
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
                    ("constraints", !self.constraints.is_empty()),
                    ("dep_configure", !self.dep_configure.is_empty()),
                    ("prepare", !self.prepare.is_empty()),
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
                    ("toolchain", self.toolchain.is_some()),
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
                    ("prepare", !self.prepare.is_empty()),
                    ("features", !self.features.is_empty()),
                    ("ignored", !self.ignored.is_empty()),
                    ("configure", !self.configure.is_empty()),
                    ("configure_options", !self.configure_options.is_empty()),
                    ("rebuild", self.rebuild.is_some()),
                ] {
                    if present {
                        bail!("{at}: tool 不允许字段 {name}");
                    }
                }
            }
        }

        validate_needs(&self.needs, &at.to_string())?;
        for (name, feature) in &self.features {
            if name.is_empty() {
                bail!("{at}: {role_name} 的 features 里有空名字");
            }
            validate_needs(&feature.needs, &format!("{at}: {role_name} feature {name}"))?;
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
            // Feature 字段权限（方案 4 §3.8）。
            match role {
                RecipeRole::Product => {}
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
                    if !feature.requires.product.is_empty() || !feature.requires.dep.is_empty() {
                        bail!(
                            "{at}: dep 的 feature {name} 只允许 requires.commands / requires.platform"
                        );
                    }
                }
                RecipeRole::Tool => {
                    bail!("{at}: tool 不支持 features（{name}）");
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
}

/// 迁移包 Recipe 声明结果缓存：同一目标固定事实只求值一次。
#[derive(Debug, Default)]
pub struct DeclarationCache {
    entries: std::cell::RefCell<BTreeMap<DeclarationKey, BuildDefinition>>,
}

impl DeclarationCache {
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
    /// 构建期工具要求（dep / component / tool）；参与构建顺序和 PATH，不参与链接。
    #[serde(default)]
    pub tools: Vec<ToolSpec>,
    /// 产品：编译器版本档位；只做探测、选档和参数合并。
    #[serde(default)]
    pub toolchain: Option<Toolchain>,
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
    /// 组件声明对父产品的链接约束；只有 component 可以写。
    ///
    /// `when` 成立（组件按该 mode 挂载）且 `fact` 成立（父产品主 unit 以
    /// `fact.variant` 构建 `fact.dep`）时报错，不改写请求、不自动换变体。
    #[serde(default)]
    pub constraints: Vec<ConstraintDecl>,
    /// 依赖集成：依赖名 -> 选中该依赖时额外加给组件的 configure 参数。
    /// 出现即表示允许 dep:NAME；key 必须在 needs 或某个 feature 的 needs 里。
    #[serde(default)]
    pub dep_configure: BTreeMap<String, Vec<String>>,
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
    /// dep 的源码段：版本从 catalog.toml 的这个段取；空表示与包名相同。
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

/// 兼容旧路径/现有消费者对解析视图的称呼；新代码使用 [`ResolvedTarget`]。
pub type Target = ResolvedTarget;

impl ResolvedTarget {
    pub fn id(&self) -> String {
        match self.kind {
            Kind::Product => format!("product:{}@{}", self.name, self.version),
            Kind::Tool => format!("tool:{}@{}", self.name, self.version),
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

    fn validate(&self, path: &Path) -> Result<()> {
        let at = path.display();
        if self.name.is_empty() {
            bail!("{at}: name 不能为空");
        }
        if self.prebuilt && self.kind != Kind::Tool {
            bail!("{at}: 只有 tool 能声明 prebuilt");
        }
        validate_needs(&self.needs, &at.to_string())?;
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
                validate_tools(&self.tools, &at.to_string())?;
                if !self.dep_configure.is_empty() {
                    bail!("{at}: dep:{} 不允许 dep_configure", self.name);
                }
                if !self.prepare.is_empty() {
                    bail!("{at}: dep:{} 不允许 prepare", self.name);
                }
                for (name, f) in &self.features {
                    validate_needs(&f.needs, &format!("{at}: dep:{} feature {name}", self.name))?;
                    if !f.requires.product.is_empty() || !f.requires.dep.is_empty() {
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
                    validate_needs(
                        &f.needs,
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
                    || !self.features.is_empty()
                    || !self.dep_configure.is_empty()
                    || !self.ignored.is_empty()
                {
                    bail!(
                        "{at}: tool:{} 只允许 tools / build / artifacts / env / prebuilt 这些构建字段",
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
                if !self.prepare.is_empty() {
                    bail!("{at}: product:{} 不允许 prepare", self.name);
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
        Ok(())
    }

    /// Dep / 非预编译 Tool / Product 必须有 Build Flow，并按 Flow 校验声明。
    fn require_build(&self, at: &std::path::Display<'_>) -> Result<()> {
        let Some(flow) = &self.build else {
            bail!(
                "{at}: {}:{} 缺少 build；用 autoconf(...) / cmake(...) / script(...) 声明构建方式",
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
        if !self.constraints.is_empty() {
            bail!("{at}: {kind}:{} 不允许 constraints", self.name);
        }
        if !self.configure_options.is_empty() {
            bail!(
                "{at}: {kind}:{} 不允许 configure_options（只写在产品 recipe）",
                self.name
            );
        }
        if self.toolchain.is_some() {
            bail!(
                "{at}: {kind}:{} 不允许 toolchain（只写在产品 recipe）",
                self.name
            );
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
    /// 版本的来源段（catalog.toml 的段名）；默认等于包名。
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
    /// `feature:[...]` 选中的组件自己的 feature；None 表示没写，
    /// Some(空) 表示显式关闭（用于关掉 bundle 默认值）。这里是求值后的集合，
    /// 供构建和 plan 使用；state / scheme 保存 `feature_expr`。
    pub features: Option<BTreeSet<String>>,
    /// 组件 feature 的表达式；`...` 指向 bundle preset / state。
    #[serde(skip)]
    pub feature_expr: Option<crate::spec::FeatureExpr>,
    /// `version:6.2` 指定的版本线；只在这里记录，绑定在加载 recipe 前完成。
    pub version: Option<String>,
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
    ["mode:", "dep:", "feature:", "version:"]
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
                 （只支持 mode: / dep: / feature: / version:）"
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
                     （只支持 mode: / dep: / feature: / version:）"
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
            if spec.source.is_some() {
                intent.source = spec.source.clone();
            }
            if !spec.features.is_empty() {
                intent.features = spec.features.clone();
            }
            if spec.variant.is_some() {
                intent.variant = spec.variant.clone();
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

    /// 选中的组件 feature；None 表示没写，Some(空) 表示显式关闭。
    pub fn features_of(&self, component: &Target) -> Option<&BTreeSet<String>> {
        self.per_component
            .get(&component.name)
            .and_then(|s| s.features.as_ref())
    }

    /// 本次选择给各 dep 带来的 feature 表达式 token。
    ///
    /// 组件的 `dep:NAME[...]` 和产品 `deps` 是请求：只在 base 上加减；`--dep` /
    /// state 是依赖自己的表达式，没有 `...` 时替换。这里先把所有组件的请求合成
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

/// Feature 在当前环境的可用性。
///
/// 配置错误（recipe 引用了不存在的依赖、非法条件）走 `Err`；环境不满足走
/// `Unavailable` 并带上原因，由调用方按来源决定报错还是跳过。
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum FeatureAvailability {
    Available,
    Unavailable { reason: String },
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
    reg: &Registry,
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
    {
        return Ok(FeatureAvailability::Available);
    }

    if let Some(expr) = req.platform.as_deref() {
        let decl = feature_platform_decl(target, name, expr);
        if !reg.platform.eval(&decl, Scope::Recipe)? {
            return Ok(FeatureAvailability::Unavailable {
                reason: platform_false(&target.id(), &decl, &reg.platform),
            });
        }
    }

    if !req.product.is_empty() {
        let product = reg.product_any()?;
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
        let source = reg.dep_source(dep_name);
        if source != crate::recipe::DepSource::Managed {
            return Ok(FeatureAvailability::Unavailable {
                reason: format!(
                    "{} 的 feature {name} 需要 dep:{dep_name} 的 managed 绑定 {}，当前来源是 {source}",
                    target.id(),
                    lines.join(", ")
                ),
            });
        }
        let dep = reg.get(&format!("dep:{dep_name}")).ok_or_else(|| {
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
                reason: crate::host_commands::feature_hint(&reg.host, &target.id(), name, command),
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
    /// 工具名 -> 具名检查；来自 `recipes/tools/<名字>.star`，含只能由系统提供的工具。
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
                        if !slots.contains(&rule.fact.dep) {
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

/// 第一阶段：只读 recipe 顶层数据，建立版本关系，不需要 ctx。
/// 从 `eval_meta()` 已经拿到的 TARGET JSON 提取跨系列校验要用的声明索引：
/// Feature 名字（带 `needs` 依赖槽）、组件可集成的依赖名、产品 domain 段名。
///
/// 只读声明，不重新求值、不联网、不构建；没有 TARGET（函数 TARGET）返回空索引。
struct TargetIndex {
    features: BTreeMap<String, Vec<String>>,
    dep_configure: Vec<String>,
    need_sources: BTreeMap<String, Vec<String>>,
    domain_sections: Vec<String>,
}

fn target_index(target: Option<&serde_json::Value>) -> TargetIndex {
    let Some(value) = target.and_then(|v| v.as_object()) else {
        return TargetIndex {
            features: BTreeMap::new(),
            dep_configure: Vec::new(),
            need_sources: BTreeMap::new(),
            domain_sections: Vec::new(),
        };
    };

    let mut features = BTreeMap::new();
    if let Some(obj) = value.get("features").and_then(|v| v.as_object()) {
        for (name, spec) in obj {
            let needs = spec
                .get("needs")
                .and_then(|v| v.as_array())
                .map(|items| {
                    items
                        .iter()
                        .filter_map(|v| v.as_str().map(str::to_owned))
                        .collect()
                })
                .unwrap_or_default();
            features.insert(name.clone(), needs);
        }
    }

    let dep_configure = value
        .get("dep_configure")
        .and_then(|v| v.as_object())
        .map(|obj| obj.keys().cloned().collect())
        .unwrap_or_default();

    let mut need_sources = BTreeMap::new();
    if let Some(items) = value.get("needs").and_then(|v| v.as_array()) {
        for item in items {
            let Some(obj) = item.as_object() else {
                continue;
            };
            let Some(name) = obj
                .get("slot")
                .or_else(|| obj.get("name"))
                .and_then(|v| v.as_str())
            else {
                continue;
            };
            let sources = obj
                .get("sources")
                .and_then(|v| v.as_array())
                .map(|items| {
                    items
                        .iter()
                        .filter_map(|v| v.as_str().map(str::to_owned))
                        .collect()
                })
                .unwrap_or_default();
            need_sources.insert(name.to_owned(), sources);
        }
    }

    let domain_sections = value
        .get("domain")
        .and_then(|v| v.as_object())
        .map(|obj| obj.keys().cloned().collect())
        .unwrap_or_default();

    TargetIndex {
        features,
        dep_configure,
        need_sources,
        domain_sections,
    }
}

pub fn load_meta(dir: &Path, catalog: &Catalog) -> Result<Vec<RecipeMeta>> {
    let defs = read_defs(dir)?;
    let globals = Globals::standard();
    let dialect = Dialect::Standard;
    let mut metas = Vec::new();

    for file in recipe_files(dir)? {
        let src = fs::read_to_string(&file.path)
            .with_context(|| format!("读不到 {}", file.path.display()))?;
        let prelude = read_prelude(&file.path)?;
        let raw = eval_meta(
            &file.path,
            &defs,
            prelude.as_deref(),
            &src,
            &globals,
            &dialect,
            file.kind,
        )?;
        let lines = match raw.lines_json {
            Some(value) => parse_lines(value)
                .with_context(|| format!("{}: LINES 不合法", file.path.display()))?,
            None => BTreeMap::new(),
        };
        let platform = match raw.platform_json {
            Some(value) => {
                let text = value
                    .as_str()
                    .ok_or_else(|| anyhow!("{}: PLATFORM 必须是字符串", file.path.display()))?;
                Some(text.to_owned())
            }
            None => None,
        };
        let product_lines = match raw.product_lines_json {
            Some(value) => parse_product_lines(value)
                .with_context(|| format!("{}: PRODUCT_LINES 不合法", file.path.display()))?,
            None => BTreeMap::new(),
        };
        let product_dep_lines = match raw.product_dep_lines_json {
            Some(value) => parse_product_dep_lines(value)
                .with_context(|| format!("{}: PRODUCT_DEP_LINES 不合法", file.path.display()))?,
            None => BTreeMap::new(),
        };
        let provides = match raw.provides_json {
            Some(value) => parse_provides(value)
                .with_context(|| format!("{}: PROVIDES 不合法", file.path.display()))?,
            None => BTreeMap::new(),
        };
        if !provides.is_empty() && file.kind != Kind::Dep {
            bail!("{}: 只有 dep recipe 能声明 PROVIDES", file.path.display());
        }
        let catalog_name = match &raw.catalog_json {
            Some(value) => {
                if file.kind != Kind::Dep {
                    bail!("{}: 只有 dep recipe 能声明 CATALOG", file.path.display());
                }
                let name = value
                    .as_str()
                    .ok_or_else(|| anyhow!("{}: CATALOG 必须是字符串", file.path.display()))?;
                if name.is_empty() {
                    bail!("{}: CATALOG 不能为空", file.path.display());
                }
                name.to_owned()
            }
            None => file.name.clone(),
        };
        if matches!(file.kind, Kind::Dep | Kind::Tool)
            && (!lines.is_empty() || !product_lines.is_empty())
        {
            bail!(
                "{}: {} recipe 不能声明 LINES/PRODUCT_LINES",
                file.path.display(),
                file.kind.as_str()
            );
        }
        if file.kind != Kind::Component && !product_dep_lines.is_empty() {
            bail!(
                "{}: PRODUCT_DEP_LINES 只用于 component recipe",
                file.path.display()
            );
        }
        if file.kind == Kind::Component {
            for (line, meta) in &lines {
                if meta.product.is_empty() {
                    bail!(
                        "{}: LINES.{line} 缺少 product 数组（组件必须声明支持哪些产品系列）",
                        file.path.display()
                    );
                }
            }
        }

        let mut bundled = Vec::new();
        let mut version = String::new();
        let TargetIndex {
            features,
            dep_configure,
            need_sources,
            domain_sections,
        } = target_index(raw.target_json.as_ref());
        if file.kind == Kind::Product {
            let value = raw
                .target_json
                .ok_or_else(|| anyhow!("{}: 缺少 TARGET", file.path.display()))?;
            let obj = value
                .as_object()
                .ok_or_else(|| anyhow!("{}: TARGET 必须是 dict", file.path.display()))?;
            if obj.get("kind").and_then(|v| v.as_str()) != Some("product") {
                bail!(
                    "{}: products/<产品>/<系列>.star 的 kind 必须是 product",
                    file.path.display()
                );
            }
            let series = obj
                .get("series")
                .and_then(|v| v.as_str())
                .ok_or_else(|| anyhow!("{}: product TARGET 缺少 series", file.path.display()))?;
            if Some(series) != file.series.as_deref() {
                bail!(
                    "{}: 文件名 {} 与 series={series} 不一致",
                    file.path.display(),
                    file.name
                );
            }
            if let Some(name) = obj.get("name").and_then(|v| v.as_str())
                && Some(name) != file.product.as_deref()
            {
                bail!(
                    "{}: TARGET.name={name} 与目录 {} 不一致",
                    file.path.display(),
                    file.product.clone().unwrap_or_default()
                );
            }
            version = obj
                .get("version")
                .and_then(|v| v.as_str())
                .unwrap_or_default()
                .to_owned();
            bundled = obj
                .get("bundled")
                .map(|v| serde_json::from_value(v.clone()))
                .transpose()
                .with_context(|| format!("{}: bundled 不合法", file.path.display()))?
                .unwrap_or_default();
        } else if file.kind == Kind::Tool && !raw.is_function {
            // 没有源码包的工具（如 `go install` 装 xcaddy）：catalog 没有工具段时
            // 版本写在 recipe 里，加载器和产品一样按它建节点。
            let value = raw
                .target_json
                .ok_or_else(|| anyhow!("{}: 缺少 TARGET", file.path.display()))?;
            let obj = value
                .as_object()
                .ok_or_else(|| anyhow!("{}: TARGET 必须是 dict", file.path.display()))?;
            if obj.get("kind").and_then(|v| v.as_str()) != Some("tool") {
                bail!(
                    "{}: tools/<名字>.star 的 kind 必须是 tool",
                    file.path.display()
                );
            }
            version = obj
                .get("version")
                .and_then(|v| v.as_str())
                .unwrap_or_default()
                .to_owned();
        }

        metas.push(RecipeMeta {
            kind: file.kind,
            name: file.name,
            source: file.path.clone(),
            platform,
            series: file.series,
            version,
            product: file.product,
            package_id: String::new(),
            builtin: false,
            lines,
            product_lines,
            product_dep_lines,
            bundled,
            provides,
            catalog: catalog_name,
            features,
            dep_configure,
            need_sources,
            domain_sections,
        });
    }

    validate_meta_catalog(&metas, catalog)?;
    Ok(metas)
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

fn parse_build_definition(
    path: &Path,
    role: RecipeRole,
    raw: serde_json::Value,
) -> Result<BuildDefinition> {
    let at = path.display();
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
    target.tools = definition.tools.clone();
    target.toolchain = definition.toolchain.clone();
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
    target.prepare = definition.prepare.clone();
    target.feature_checks = definition.feature_checks.clone();
    target.features = definition.features.clone();
    target.ignored = definition.ignored.clone();
    target.configure = definition.configure.clone();
    target.configure_options = definition.configure_options.clone();
    target.build = definition.build.clone();
    target.artifacts = definition.artifacts.clone();
    target.rebuild = definition.rebuild.clone();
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
                for series in &package.series {
                    let artifact = catalog.get(&package.name, series);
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
                        &package.recipe,
                        &package.name,
                        Some(&package.name),
                        Some(series),
                        Some(&version),
                        Some(&self_record),
                        &host_ctx,
                        platform,
                    )?;
                    validate_package_product_definition(package, &definition, &package.recipe)?;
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
                        name: package.name.clone(),
                        source: package.recipe.clone(),
                        platform: None,
                        series: Some(series.clone()),
                        version: version.clone(),
                        product: Some(package.name.clone()),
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
                        product: Some(package.name.clone()),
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
                    source: package.recipe.clone(),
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
                    source: package.recipe.clone(),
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
                    source: package.recipe.clone(),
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

/// 产品系列：catalog 有产品段时按 catalog 归一；没有时按 recipe 的系列和版本。
pub fn product_series(
    metas: &[RecipeMeta],
    catalog: &Catalog,
    product: &str,
    spec: &str,
) -> Result<String> {
    if catalog.lines(product).is_some() {
        return catalog.find_product_series(product, spec);
    }
    let spec = spec.strip_prefix(&format!("{product}@")).unwrap_or(spec);
    let products: Vec<&RecipeMeta> = metas
        .iter()
        .filter(|meta| meta.kind == Kind::Product && meta.name == product)
        .collect();
    if products.is_empty() {
        bail!("没有找到产品 {product} 的 recipe");
    }
    for meta in &products {
        if meta.series.as_deref() == Some(spec) || meta.version == spec {
            return Ok(meta.series.clone().unwrap_or_default());
        }
    }
    let available: Vec<String> = products
        .iter()
        .map(|meta| {
            format!(
                "{}（{}）",
                meta.series.clone().unwrap_or_default(),
                meta.version
            )
        })
        .collect();
    bail!(
        "未知 {product} 版本 {spec}（可用：{}）",
        available.join(", ")
    )
}

/// 枚举一个产品的全部系列；唯一发现来源是已加载的 `RecipeMeta`，不扫 Bundle 目录。
///
/// 产品默认 Bundle 的跨系列校验用它拿到要校验的系列集合；新增产品系列只要加
/// `products/<产品>/<系列>.star`，就自动进入校验。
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
/// 把 recipe 第一阶段读到的顶层 `PLATFORM` 和来源文件带到 Target 上。
fn apply_recipe_platform(target: &mut Target, metas: &[RecipeMeta], path: &Path) {
    if let Some(meta) = metas.iter().find(|meta| meta.source.as_path() == path) {
        target.platform = meta.platform.clone().unwrap_or_default();
    }
    target.recipe = path.display().to_string();
}

#[allow(clippy::too_many_arguments)]
pub fn load_targets(
    dir: &Path,
    catalog: &Catalog,
    product_name: &str,
    series: &str,
    product_version: &str,
    metas: &[RecipeMeta],
    bindings: &Bindings,
    features: &[String],
    explicit_features: &[String],
    base_ctx: &serde_json::Value,
    platform: &PlatformContext,
) -> Result<Registry> {
    let defs = read_defs(dir)?;
    let files = recipe_files(dir)?;
    load_targets_inner(
        dir,
        defs,
        files,
        catalog,
        product_name,
        series,
        product_version,
        metas,
        bindings,
        features,
        explicit_features,
        base_ctx,
        platform,
    )
}

fn selected_product_package<'a>(
    packages: &'a crate::package::PackageIndex,
    package_id: &str,
    product_name: &str,
    series: &str,
) -> Result<&'a crate::package::Package> {
    let package = packages.product_by_id(package_id).ok_or_else(|| {
        anyhow!("Package Index 里没有 Product Package id={package_id}（产品 {product_name}）")
    })?;
    if package.name != product_name {
        bail!(
            "Product Package id={package_id} 的 name={} 与产品 {product_name} 不一致",
            package.name
        );
    }
    if !package.series.iter().any(|item| item == series) {
        bail!(
            "Product Package id={package_id} 不包含系列 {series}（{}）",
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
    let (version, url, sha256) = match catalog.artifact_for(product_name, series, product_version) {
        Some(artifact) => (
            artifact.version.clone(),
            artifact.url.clone(),
            artifact.sha256.clone(),
        ),
        None if catalog.lines(product_name).is_none() => {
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
        &product_package.recipe,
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
        &product_package.recipe,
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
            catalog: product_name.to_owned(),
            platform: declaration_meta_platform(metas, &product_package.recipe),
            recipe: product_package.recipe.display().to_string(),
        },
    );
    product_target.bundled = product_package.components.keys().cloned().collect();
    product_target.validate(&product_package.recipe)?;
    let domain = crate::domain::for_product(&product_target)
        .with_context(|| format!("{}: TARGET.domain 不合法", product_package.recipe.display()))?;
    domain
        .validate()
        .with_context(|| format!("{}: TARGET.domain 不合法", product_package.recipe.display()))?;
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
        &package.recipe,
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
            platform: declaration_meta_platform(metas, &package.recipe),
            recipe: package.recipe.display().to_string(),
        },
    );
    target.slot_line = slot_line.to_owned();
    target.validate(&package.recipe)?;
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
        let (line, virtual_line, artifact) = if let (Some(bound), Some(artifact)) = (
            bindings.lines.get(&package.name),
            bindings.artifacts.get(&package.name),
        ) {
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
                    .lines(&package.name)
                    .and_then(|lines| lines.keys().next().cloned())
                    .unwrap_or_default()
            };
            let artifact = catalog
                .artifact_for(&package.name, &line, version_hint)
                .or_else(|| catalog.get(&package.name, &line).cloned())
                .unwrap_or_else(|| crate::catalog::Artifact {
                    version: version_hint.to_owned(),
                    ..Default::default()
                });
            (line.clone(), line, artifact)
        } else {
            return Ok(None);
        };
        let record = source_record_json(&line, &artifact.version, &artifact.url, &artifact.sha256);
        let definition = package_declaration(
            declarations,
            &defs,
            RecipeRole::ExternalComponent,
            package,
            &package.recipe,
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
                catalog: String::new(),
                platform: declaration_meta_platform(metas, &package.recipe),
                recipe: package.recipe.display().to_string(),
            },
        );
        if target.default_mode.is_empty() {
            target.default_mode = default_mode_of(product_target, &target, &package.recipe)?;
        }
        target.validate(&package.recipe)?;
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
    let (version, url, sha256) = match catalog.artifact_for(product_name, series, product_version) {
        Some(artifact) => (
            artifact.version.clone(),
            artifact.url.clone(),
            artifact.sha256.clone(),
        ),
        None if catalog.lines(product_name).is_none() => {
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
        &product_package.recipe,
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
        &product_package.recipe,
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
            catalog: product_name.to_owned(),
            platform: declaration_meta_platform(metas, &product_package.recipe),
            recipe: product_package.recipe.display().to_string(),
        },
    );
    product_target.bundled = product_package.components.keys().cloned().collect();
    product_target.validate(&product_package.recipe)?;
    let domain = crate::domain::for_product(&product_target)
        .with_context(|| format!("{}: TARGET.domain 不合法", product_package.recipe.display()))?;
    domain
        .validate()
        .with_context(|| format!("{}: TARGET.domain 不合法", product_package.recipe.display()))?;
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
            &package.recipe,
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
                platform: declaration_meta_platform(metas, &package.recipe),
                recipe: package.recipe.display().to_string(),
            },
        );
        target.slot_line = bound.virtual_line.clone();
        target.validate(&package.recipe)?;
        targets.push(target);
    }

    // 工具包：有来源的按每条线每个补丁成为节点；没有来源的只声明宿主检查。
    for package in packages
        .packages
        .iter()
        .filter(|package| package.kind == Kind::Tool)
    {
        let Some(lines) = catalog.lines(&package.name) else {
            if let Some(version) = package.version.clone() {
                let record = source_record_json("", &version, "", "");
                let definition = package_declaration(
                    declarations,
                    &defs,
                    RecipeRole::Tool,
                    package,
                    &package.recipe,
                    &package.name,
                    None,
                    None,
                    None,
                    Some(&record),
                    &host_ctx,
                    platform,
                )?;
                validate_feature_checks(&definition.feature_checks, &package.recipe)?;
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
                        platform: declaration_meta_platform(metas, &package.recipe),
                        recipe: package.recipe.display().to_string(),
                    },
                );
                target.validate(&package.recipe)?;
                targets.push(target);
                continue;
            }
            let definition = package_declaration(
                declarations,
                &defs,
                RecipeRole::Tool,
                package,
                &package.recipe,
                &package.name,
                None,
                None,
                None,
                None,
                &host_ctx,
                platform,
            )?;
            validate_feature_checks(&definition.feature_checks, &package.recipe)?;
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
                    &defs,
                    RecipeRole::Tool,
                    package,
                    &package.recipe,
                    &package.name,
                    None,
                    None,
                    None,
                    Some(&record),
                    &host_ctx,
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
                        platform: declaration_meta_platform(metas, &package.recipe),
                        recipe: package.recipe.display().to_string(),
                    },
                );
                target.validate(&package.recipe)?;
                if !target.feature_checks.is_empty() {
                    host_tools.insert(target.name.clone(), target.feature_checks.clone());
                }
                targets.push(target);
            }
        }
    }

    // 外部组件：按绑定源码记录求值一次；当前系列可选但未被选中的外部组件
    // 也按兼容矩阵中的一条可用线加载进 Registry，让 list 能显示 available。
    for package in packages.packages.iter().filter(|package| {
        package.kind == Kind::Component && package.product.as_deref() == Some(product_name)
    }) {
        let (line, virtual_line, artifact) = if let (Some(bound), Some(artifact)) = (
            bindings.lines.get(&package.name),
            bindings.artifacts.get(&package.name),
        ) {
            (
                bound.line.clone(),
                bound.virtual_line.clone(),
                artifact.clone(),
            )
        } else {
            let catalog_lines = catalog.lines(&package.name);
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
            let Some(artifact) = catalog.get(&package.name, &line).cloned() else {
                continue;
            };
            (line.clone(), line, artifact)
        };
        let record = source_record_json(&line, &artifact.version, &artifact.url, &artifact.sha256);
        let definition = package_declaration(
            declarations,
            &defs,
            RecipeRole::ExternalComponent,
            package,
            &package.recipe,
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
                catalog: String::new(),
                platform: declaration_meta_platform(metas, &package.recipe),
                recipe: package.recipe.display().to_string(),
            },
        );
        if target.default_mode.is_empty() {
            target.default_mode = default_mode_of(&product, &target, &package.recipe)?;
        }
        target.validate(&package.recipe)?;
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

#[allow(clippy::too_many_arguments)]
fn load_targets_inner(
    dir: &Path,
    defs: String,
    files: Vec<RecipeFile>,
    catalog: &Catalog,
    product_name: &str,
    series: &str,
    product_version: &str,
    metas: &[RecipeMeta],
    bindings: &Bindings,
    features: &[String],
    explicit_features: &[String],
    base_ctx: &serde_json::Value,
    platform: &PlatformContext,
) -> Result<Registry> {
    let globals = Globals::standard();
    let dialect = Dialect::Standard;
    let mut targets = Vec::new();
    let mut host_tools: BTreeMap<String, BTreeMap<String, FeatureCheck>> = BTreeMap::new();

    // 宿主事实注入 ctx：recipe 据此选择跟系统路径有关的构建参数（如 --openssldir）。
    let host = crate::host_commands::Env::load(dir, &platform.os)?;
    let mut base_ctx = base_ctx.clone();
    base_ctx["host"] = host.recipe_ctx();

    let product_meta = metas
        .iter()
        .find(|meta| {
            meta.kind == Kind::Product
                && meta.name == product_name
                && meta.series.as_deref() == Some(series)
        })
        .ok_or_else(|| anyhow!("没有找到产品 {product_name}@{series} 的 recipe 元数据"))?;
    let bundled = product_meta.bundled.clone();

    // 产品先加载：组件的默认挂载方式来自产品 profile。
    for file in files.iter().filter(|file| {
        file.kind == Kind::Product
            && file.name == product_name
            && file.series.as_deref() == Some(series)
    }) {
        let src = fs::read_to_string(&file.path)
            .with_context(|| format!("读不到 {}", file.path.display()))?;
        let prelude = read_prelude(&file.path)?;
        let mut ctx = base_ctx.clone();
        ctx["is_bundled"] = serde_json::Value::Bool(false);
        let json = eval_target(
            &file.path,
            &defs,
            prelude.as_deref(),
            &src,
            &globals,
            &dialect,
            &ctx,
        )?;
        let mut target: Target = serde_json::from_value(json)
            .with_context(|| format!("{}: TARGET 字段不合法", file.path.display()))?;
        if target.kind != Kind::Product {
            bail!("{}: TARGET.kind 必须是 product", file.path.display());
        }
        match catalog.artifact_for(product_name, series, product_version) {
            Some(artifact) => {
                target.version = artifact.version.clone();
                target.url = artifact.url.clone();
                target.sha256 = artifact.sha256.clone();
            }
            // catalog 没有这个产品段：版本由 recipe 决定，也没有源码包可下载。
            None if catalog.lines(product_name).is_none() => {
                if target.version != product_version {
                    bail!(
                        "{}: 产品版本 {product_version} 与 recipe 的 version={} 不一致",
                        file.path.display(),
                        target.version
                    );
                }
                target.url.clear();
                target.sha256.clear();
            }
            None => bail!("catalog 里没有 {product_name} {product_version}"),
        }
        target.name = product_name.to_owned();
        target.series = series.to_owned();
        target.line = series.to_owned();
        target.validate(&file.path)?;
        // 领域层在这里解析并校验：有 domain 却没有解读者也在这里报错，不静默忽略。
        let domain = crate::domain::for_product(&target)
            .with_context(|| format!("{}: TARGET.domain 不合法", file.path.display()))?;
        domain
            .validate()
            .with_context(|| format!("{}: TARGET.domain 不合法", file.path.display()))?;
        apply_recipe_platform(&mut target, metas, &file.path);
        targets.push(target);
    }
    let product = targets
        .iter()
        .find(|t| t.kind == Kind::Product)
        .cloned()
        .ok_or_else(|| anyhow!("没有找到产品 {product_name}@{series} 的 recipe"))?;

    for file in files.iter().filter(|file| file.kind == Kind::Dep) {
        let src = fs::read_to_string(&file.path)
            .with_context(|| format!("读不到 {}", file.path.display()))?;
        // 一个包只按“被某个依赖槽选中”加载；槽名才是图节点和消费者的 key。
        let Some((slot, bound)) = bindings
            .lines
            .iter()
            .find(|(_, bound)| bound.package == file.name)
        else {
            continue;
        };
        let self_value = base_ctx
            .get("deps")
            .and_then(|deps| deps.get(slot))
            .cloned()
            .unwrap_or(serde_json::Value::Null);
        // 包被绑定但不在当前闭包（例如单线依赖没被任何组件引用）时不加载。
        if self_value.is_null() {
            continue;
        }
        let slot = slot.clone();
        let line = bound.line.clone();
        let prelude = read_prelude(&file.path)?;
        let mut ctx = base_ctx.clone();
        ctx["is_bundled"] = serde_json::Value::Bool(false);
        ctx["self"] = self_value;
        let json = eval_target(
            &file.path,
            &defs,
            prelude.as_deref(),
            &src,
            &globals,
            &dialect,
            &ctx,
        )?;
        let mut target: Target = serde_json::from_value(json)
            .with_context(|| format!("{}: TARGET 字段不合法", file.path.display()))?;
        if target.kind != Kind::Dep {
            bail!("{}: TARGET.kind 与目录不一致", file.path.display());
        }
        if target.name != file.name {
            bail!(
                "{}: TARGET.name={} 与包名 {} 不一致",
                file.path.display(),
                target.name,
                file.name
            );
        }
        target.name = slot;
        target.line = line;
        target.slot_line = bound.virtual_line.clone();
        target.package = file.name.clone();
        target.catalog = metas
            .iter()
            .find(|meta| meta.kind == Kind::Dep && meta.name == file.name)
            .map(|meta| meta.catalog.clone())
            .unwrap_or_else(|| file.name.clone());
        target.validate(&file.path)?;
        apply_recipe_platform(&mut target, metas, &file.path);
        targets.push(target);
    }

    // 工具 recipe：catalog 有版本线就按版本构建；没有就是系统提供，只读 feature_checks。
    for file in files.iter().filter(|file| file.kind == Kind::Tool) {
        let src = fs::read_to_string(&file.path)
            .with_context(|| format!("读不到 {}", file.path.display()))?;
        let prelude = read_prelude(&file.path)?;
        let Some(lines) = catalog.lines(&file.name) else {
            // 没有 catalog 段：有一种工具自己声明版本和安装命令（如 xcaddy 的
            // `go install`）；没有 version 的仍然只是系统命令检查。
            let version = metas
                .iter()
                .find(|meta| meta.kind == Kind::Tool && meta.name == file.name)
                .map(|meta| meta.version.clone())
                .unwrap_or_default();
            if !version.is_empty() {
                let mut ctx = base_ctx.clone();
                ctx["is_bundled"] = serde_json::Value::Bool(false);
                ctx["self"] = serde_json::json!({
                    "version": version,
                    "url": "",
                    "sha256": "",
                    "line": "",
                });
                let json = eval_target(
                    &file.path,
                    &defs,
                    prelude.as_deref(),
                    &src,
                    &globals,
                    &dialect,
                    &ctx,
                )?;
                let mut target: Target = serde_json::from_value(json)
                    .with_context(|| format!("{}: TARGET 字段不合法", file.path.display()))?;
                if target.kind != Kind::Tool {
                    bail!("{}: TARGET.kind 与目录不一致", file.path.display());
                }
                if target.name != file.name {
                    bail!(
                        "{}: TARGET.name={} 与文件名 {} 不一致",
                        file.path.display(),
                        target.name,
                        file.name
                    );
                }
                target.version = version;
                target.validate(&file.path)?;
                if !target.feature_checks.is_empty() {
                    host_tools.insert(target.name.clone(), target.feature_checks.clone());
                }
                apply_recipe_platform(&mut target, metas, &file.path);
                targets.push(target);
                continue;
            }
            let mut ctx = base_ctx.clone();
            ctx["is_bundled"] = serde_json::Value::Bool(false);
            ctx["self"] = serde_json::Value::Null;
            let json = eval_target(
                &file.path,
                &defs,
                prelude.as_deref(),
                &src,
                &globals,
                &dialect,
                &ctx,
            )?;
            let recipe: HostToolRecipe = serde_json::from_value(json)
                .with_context(|| format!("{}: TARGET 字段不合法", file.path.display()))?;
            if recipe.name != file.name {
                bail!(
                    "{}: TARGET.name={} 与文件名 {} 不一致",
                    file.path.display(),
                    recipe.name,
                    file.name
                );
            }
            validate_feature_checks(&recipe.feature_checks, &file.path)?;
            if !recipe.feature_checks.is_empty() {
                host_tools.insert(file.name.clone(), recipe.feature_checks);
            }
            continue;
        };
        // 一条线里的每个补丁都是可选版本；工具没有“产品系列”，
        // 每个版本各自成节点。
        let mut versions: Vec<(String, String, String, String)> = Vec::new();
        for (line, artifacts) in lines {
            for artifact in artifacts {
                versions.push((
                    line.clone(),
                    artifact.version.clone(),
                    artifact.url.clone(),
                    artifact.sha256.clone(),
                ));
            }
        }
        for (line, version, url, sha256) in versions {
            let mut ctx = base_ctx.clone();
            ctx["is_bundled"] = serde_json::Value::Bool(false);
            ctx["self"] = serde_json::json!({
                "version": version,
                "url": url,
                "sha256": sha256,
                "line": line,
            });
            let json = eval_target(
                &file.path,
                &defs,
                prelude.as_deref(),
                &src,
                &globals,
                &dialect,
                &ctx,
            )?;
            let mut target: Target = serde_json::from_value(json)
                .with_context(|| format!("{}: TARGET 字段不合法", file.path.display()))?;
            if target.kind != Kind::Tool {
                bail!("{}: TARGET.kind 与目录不一致", file.path.display());
            }
            if target.name != file.name {
                bail!(
                    "{}: TARGET.name={} 与文件名 {} 不一致",
                    file.path.display(),
                    target.name,
                    file.name
                );
            }
            target.version = version;
            target.url = url;
            target.sha256 = sha256;
            target.line = line;
            target.validate(&file.path)?;
            if !target.feature_checks.is_empty() {
                host_tools.insert(target.name.clone(), target.feature_checks.clone());
            }
            apply_recipe_platform(&mut target, metas, &file.path);
            targets.push(target);
        }
    }

    for file in files.iter().filter(|file| {
        file.kind == Kind::Component && file.product.as_deref() == Some(product_name)
    }) {
        let is_bundled = bundled.iter().any(|item| item == &file.name);
        let src = fs::read_to_string(&file.path)
            .with_context(|| format!("读不到 {}", file.path.display()))?;
        let self_value = if is_bundled {
            serde_json::Value::Null
        } else {
            base_ctx
                .get("deps")
                .and_then(|deps| deps.get(&file.name))
                .cloned()
                .unwrap_or(serde_json::Value::Null)
        };
        // 外部组件没有绑定版本线（多线且这次没选）时不加载。
        if !is_bundled && self_value.is_null() {
            continue;
        }
        let prelude = read_prelude(&file.path)?;
        let mut ctx = base_ctx.clone();
        ctx["is_bundled"] = serde_json::Value::Bool(is_bundled);
        ctx["self"] = self_value;
        let json = eval_target(
            &file.path,
            &defs,
            prelude.as_deref(),
            &src,
            &globals,
            &dialect,
            &ctx,
        )?;
        let mut target: Target = serde_json::from_value(json)
            .with_context(|| format!("{}: TARGET 字段不合法", file.path.display()))?;
        if target.kind != Kind::Component {
            bail!("{}: TARGET.kind 与目录不一致", file.path.display());
        }
        if target.name != file.name {
            bail!(
                "{}: TARGET.name={} 与文件名 {} 不一致",
                file.path.display(),
                target.name,
                file.name
            );
        }
        target.product = product_name.to_owned();
        target.source = if is_bundled {
            "bundled".to_owned()
        } else {
            "external".to_owned()
        };
        target.default_mode = if target.default_mode.is_empty() {
            default_mode_of(&product, &target, &file.path)?
        } else {
            target.default_mode
        };
        target.line = bindings
            .lines
            .get(&file.name)
            .map(|bound| bound.virtual_line.clone())
            .unwrap_or_default();
        target.validate(&file.path)?;
        apply_recipe_platform(&mut target, metas, &file.path);
        targets.push(target);
    }

    if !targets.iter().any(|t| t.kind == Kind::Product) {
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
    // provider-only 槽没有同名包，提示里也要能列出它可用的逻辑线。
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
    // 本次生效的依赖来源；只放进 registry，plan / link 闭包按它跳过 bundled / system。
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

/// catalog 里没有版本线的工具 recipe：只能由系统提供，只声明具名检查。
#[derive(Debug, Deserialize)]
struct HostToolRecipe {
    name: String,
    #[serde(default)]
    feature_checks: BTreeMap<String, FeatureCheck>,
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

struct RecipeFile {
    path: PathBuf,
    kind: Kind,
    name: String,
    /// 产品 / 组件所属的产品名。
    product: Option<String>,
    /// 产品系列。
    series: Option<String>,
}

fn recipe_files(dir: &Path) -> Result<Vec<RecipeFile>> {
    if dir.join("ext").is_dir() {
        bail!(
            "{} 还留着旧的 ext/ 目录；组件 recipe 已改到 components/<产品>/",
            dir.display()
        );
    }
    for path in star_files(dir)? {
        let stem = path
            .file_stem()
            .and_then(|s| s.to_str())
            .unwrap_or_default();
        if stem.starts_with("php") {
            bail!(
                "{} 是旧的产品 recipe 路径；已改到 products/php/<系列>.star",
                path.display()
            );
        }
    }

    let mut files = Vec::new();
    for file in star_files(&dir.join("dep"))? {
        files.push(classify(&file)?);
    }
    for file in star_files(&dir.join("tools"))? {
        files.push(classify(&file)?);
    }
    for (sub, kind) in [("components", Kind::Component), ("products", Kind::Product)] {
        let root = dir.join(sub);
        if !root.is_dir() {
            continue;
        }
        for entry in
            fs::read_dir(&root).with_context(|| format!("读不到目录 {}", root.display()))?
        {
            let product_dir = entry?.path();
            if !product_dir.is_dir() {
                continue;
            }
            for file in star_files(&product_dir)? {
                let stem = file
                    .file_stem()
                    .and_then(|s| s.to_str())
                    .unwrap_or_default();
                if stem.starts_with('_') {
                    continue;
                }
                let classified = classify(&file)?;
                if classified.kind != kind {
                    bail!("{}: 目录和 recipe 类型不一致", file.display());
                }
                files.push(classified);
            }
        }
    }
    if files.is_empty() {
        bail!("{} 下没有任何 recipe", dir.display());
    }
    files.sort_by(|a, b| a.path.cmp(&b.path));
    Ok(files)
}

fn star_files(dir: &Path) -> Result<Vec<PathBuf>> {
    let mut v = Vec::new();
    if !dir.is_dir() {
        return Ok(v);
    }
    for entry in fs::read_dir(dir).with_context(|| format!("读不到目录 {}", dir.display()))? {
        let path = entry?.path();
        if path.is_file() && path.extension().and_then(|s| s.to_str()) == Some("star") {
            v.push(path);
        }
    }
    v.sort();
    Ok(v)
}

fn classify(path: &Path) -> Result<RecipeFile> {
    let stem = path
        .file_stem()
        .and_then(|s| s.to_str())
        .ok_or_else(|| anyhow!("{}: 文件名不合法", path.display()))?;
    let parent = path
        .parent()
        .and_then(|p| p.file_name())
        .and_then(|s| s.to_str())
        .unwrap_or_default();
    let grand = path
        .parent()
        .and_then(|p| p.parent())
        .and_then(|p| p.file_name())
        .and_then(|s| s.to_str())
        .unwrap_or_default();
    if parent == "dep" {
        return Ok(RecipeFile {
            path: path.to_path_buf(),
            kind: Kind::Dep,
            name: stem.to_owned(),
            product: None,
            series: None,
        });
    }
    if parent == "tools" {
        return Ok(RecipeFile {
            path: path.to_path_buf(),
            kind: Kind::Tool,
            name: stem.to_owned(),
            product: None,
            series: None,
        });
    }
    match grand {
        "components" => Ok(RecipeFile {
            path: path.to_path_buf(),
            kind: Kind::Component,
            name: stem.to_owned(),
            product: Some(parent.to_owned()),
            series: None,
        }),
        "products" => Ok(RecipeFile {
            path: path.to_path_buf(),
            kind: Kind::Product,
            name: parent.to_owned(),
            product: Some(parent.to_owned()),
            series: Some(stem.to_owned()),
        }),
        _ => bail!(
            "{}: recipe 必须放在 dep/、tools/、components/<产品>/ 或 products/<产品>/ 下",
            path.display()
        ),
    }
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

struct MetaRaw {
    target_json: Option<serde_json::Value>,
    platform_json: Option<serde_json::Value>,
    lines_json: Option<serde_json::Value>,
    product_lines_json: Option<serde_json::Value>,
    product_dep_lines_json: Option<serde_json::Value>,
    provides_json: Option<serde_json::Value>,
    catalog_json: Option<serde_json::Value>,
    is_function: bool,
}

fn eval_meta(
    path: &Path,
    defs: &str,
    prelude: Option<&str>,
    src: &str,
    globals: &Globals,
    dialect: &Dialect,
    kind: Kind,
) -> Result<MetaRaw> {
    let name = path.display().to_string();
    let ast_defs = AstModule::parse("defs.star", defs.to_owned(), dialect)
        .map_err(|e| anyhow!("defs.star 解析失败: {e}"))?;
    let ast_prelude = parse_prelude(path, prelude, dialect)?;
    let ast = AstModule::parse(&name, src.to_owned(), dialect)
        .map_err(|e| anyhow!("{name} 解析失败: {e}"))?;

    Module::with_temp_heap(|module| {
        let mut eval = Evaluator::new(&module);
        eval.eval_module(ast_defs, globals)
            .map_err(|e| anyhow!("defs.star 求值失败: {e}"))?;
        if let Some(ast) = ast_prelude {
            eval.eval_module(ast, globals)
                .map_err(|e| anyhow!("{} 求值失败: {e}", prelude_name(path)))?;
        }
        eval.eval_module(ast, globals)
            .map_err(|e| anyhow!("{name} 求值失败: {e}"))?;
        let target = module
            .get("TARGET")
            .ok_or_else(|| anyhow!("{name} 没有定义顶层 TARGET"))?;
        let is_function = target.get_type() == "function";
        let target_json = if is_function && kind == Kind::Product {
            // 产品也可以写成 target(ctx)。元数据阶段还没有真实绑定，先用一个
            // 只含空依赖的 ctx 求一遍；依赖来源取默认值，足够建 bundled /
            // domain 索引。真正的 ctx 在 load_targets 里再求一次。
            let ctx = serde_json::json!({
                "product": "",
                "product_series": "",
                "product_version": "",
                "bindings": {},
                "deps": {},
                "dep_sources": {},
                "host": {},
            });
            let ctx_src = format!("ctx = {}", starlark_literal(&ctx));
            let ast_ctx = AstModule::parse("<meta-ctx>", ctx_src, dialect)
                .map_err(|e| anyhow!("{name}: 注入 ctx 失败: {e}"))?;
            eval.eval_module(ast_ctx, globals)
                .map_err(|e| anyhow!("{name}: 注入 ctx 失败: {e}"))?;
            let ctx_value = module
                .get("ctx")
                .ok_or_else(|| anyhow!("{name}: TARGET 是函数，但 ctx 不存在"))?;
            let value = eval
                .eval_function(target, &[ctx_value], &[])
                .map_err(|e| anyhow!("{name}: 调用 target(ctx) 失败: {e}"))?;
            Some(
                value
                    .to_json_value()
                    .with_context(|| format!("{name}: TARGET 无法转成 JSON"))?,
            )
        } else if is_function {
            None
        } else {
            Some(
                target
                    .to_json_value()
                    .with_context(|| format!("{name}: TARGET 无法转成 JSON"))?,
            )
        };
        let lines_json = module
            .get("LINES")
            .map(|value| value.to_json_value())
            .transpose()
            .with_context(|| format!("{name}: LINES 无法转成 JSON"))?;
        let platform_json = module
            .get("PLATFORM")
            .map(|value| value.to_json_value())
            .transpose()
            .with_context(|| format!("{name}: PLATFORM 无法转成 JSON"))?;
        let product_lines_json = module
            .get("PRODUCT_LINES")
            .map(|value| value.to_json_value())
            .transpose()
            .with_context(|| format!("{name}: PRODUCT_LINES 无法转成 JSON"))?;
        let product_dep_lines_json = module
            .get("PRODUCT_DEP_LINES")
            .map(|value| value.to_json_value())
            .transpose()
            .with_context(|| format!("{name}: PRODUCT_DEP_LINES 无法转成 JSON"))?;
        let provides_json = module
            .get("PROVIDES")
            .map(|value| value.to_json_value())
            .transpose()
            .with_context(|| format!("{name}: PROVIDES 无法转成 JSON"))?;
        let catalog_json = module
            .get("CATALOG")
            .map(|value| value.to_json_value())
            .transpose()
            .with_context(|| format!("{name}: CATALOG 无法转成 JSON"))?;
        Ok(MetaRaw {
            target_json,
            platform_json,
            lines_json,
            product_lines_json,
            product_dep_lines_json,
            provides_json,
            catalog_json,
            is_function,
        })
    })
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

fn parse_product_lines(value: serde_json::Value) -> Result<BTreeMap<String, Vec<String>>> {
    let obj = value
        .as_object()
        .ok_or_else(|| anyhow!("PRODUCT_LINES 必须是 dict"))?;
    let mut out = BTreeMap::new();
    for (series, value) in obj {
        let list = value
            .as_array()
            .ok_or_else(|| anyhow!("PRODUCT_LINES.{series} 必须是数组"))?;
        let lines: Vec<String> = list
            .iter()
            .map(|v| {
                v.as_str()
                    .map(str::to_owned)
                    .ok_or_else(|| anyhow!("PRODUCT_LINES.{series} 里必须是字符串"))
            })
            .collect::<Result<_>>()?;
        if lines.is_empty() {
            bail!("PRODUCT_LINES.{series} 不能为空");
        }
        out.insert(series.clone(), lines);
    }
    Ok(out)
}

fn parse_product_dep_lines(
    value: serde_json::Value,
) -> Result<BTreeMap<String, BTreeMap<String, Vec<String>>>> {
    let obj = value
        .as_object()
        .ok_or_else(|| anyhow!("PRODUCT_DEP_LINES 必须是 dict"))?;
    let mut out = BTreeMap::new();
    for (series, value) in obj {
        let deps = value
            .as_object()
            .ok_or_else(|| anyhow!("PRODUCT_DEP_LINES.{series} 必须是 dict"))?;
        let mut parsed = BTreeMap::new();
        for (dep, value) in deps {
            let list = value
                .as_array()
                .ok_or_else(|| anyhow!("PRODUCT_DEP_LINES.{series}.{dep} 必须是数组"))?;
            let lines: Vec<String> = list
                .iter()
                .map(|v| {
                    v.as_str()
                        .map(str::to_owned)
                        .ok_or_else(|| anyhow!("PRODUCT_DEP_LINES.{series}.{dep} 里必须是字符串"))
                })
                .collect::<Result<_>>()?;
            if lines.is_empty() {
                bail!("PRODUCT_DEP_LINES.{series}.{dep} 不能为空");
            }
            parsed.insert(dep.clone(), lines);
        }
        if parsed.is_empty() {
            bail!("PRODUCT_DEP_LINES.{series} 不能为空");
        }
        out.insert(series.clone(), parsed);
    }
    Ok(out)
}

/// `PROVIDES = {"2.3": {"zlib": ["1.3"]}}`：包线 -> 依赖槽 -> 能填的逻辑线。
fn parse_provides(
    value: serde_json::Value,
) -> Result<BTreeMap<String, BTreeMap<String, Vec<String>>>> {
    let obj = value
        .as_object()
        .ok_or_else(|| anyhow!("PROVIDES 必须是 dict"))?;
    if obj.is_empty() {
        bail!("PROVIDES 不能为空");
    }
    let mut out = BTreeMap::new();
    for (line, value) in obj {
        if line.is_empty() {
            bail!("PROVIDES 里有空版本线");
        }
        let slots = value
            .as_object()
            .ok_or_else(|| anyhow!("PROVIDES.{line} 必须是 dict"))?;
        if slots.len() != 1 {
            bail!("PROVIDES.{line} 必须只声明一个依赖槽（一个 provider 只填一个槽）");
        }
        let mut deps = BTreeMap::new();
        for (slot, value) in slots {
            if slot.is_empty() {
                bail!("PROVIDES.{line} 里有空依赖槽名");
            }
            let list = value
                .as_array()
                .ok_or_else(|| anyhow!("PROVIDES.{line}.{slot} 必须是数组"))?;
            let lines: Vec<String> = list
                .iter()
                .map(|v| {
                    v.as_str()
                        .map(str::to_owned)
                        .ok_or_else(|| anyhow!("PROVIDES.{line}.{slot} 里必须是字符串"))
                })
                .collect::<Result<_>>()?;
            if lines.is_empty() {
                bail!("PROVIDES.{line}.{slot} 不能为空");
            }
            deps.insert(slot.clone(), lines);
        }
        out.insert(line.clone(), deps);
    }
    Ok(out)
}

fn parse_lines(value: serde_json::Value) -> Result<BTreeMap<String, LineMeta>> {
    let obj = value
        .as_object()
        .ok_or_else(|| anyhow!("LINES 必须是 dict"))?;
    let mut out = BTreeMap::new();
    for (line, value) in obj {
        let line_obj = value
            .as_object()
            .ok_or_else(|| anyhow!("LINES.{line} 必须是 dict"))?;
        let product = line_obj
            .get("product")
            .map(|v| {
                v.as_array()
                    .ok_or_else(|| anyhow!("LINES.{line}.product 必须是数组"))?
                    .iter()
                    .map(|v| {
                        v.as_str()
                            .map(str::to_owned)
                            .ok_or_else(|| anyhow!("LINES.{line}.product 必须是字符串"))
                    })
                    .collect::<Result<Vec<_>>>()
            })
            .transpose()?
            .unwrap_or_default();
        let mut deps = BTreeMap::new();
        for (key, value) in line_obj {
            if key == "product" || key == "platform" {
                continue;
            }
            let list = value
                .as_array()
                .ok_or_else(|| anyhow!("LINES.{line}.{key} 必须是数组"))?;
            let list: Vec<String> = list
                .iter()
                .map(|v| {
                    v.as_str()
                        .map(str::to_owned)
                        .ok_or_else(|| anyhow!("LINES.{line}.{key} 里必须是字符串"))
                })
                .collect::<Result<_>>()?;
            deps.insert(key.clone(), list);
        }
        let platform = line_obj
            .get("platform")
            .map(|v| {
                v.as_str()
                    .map(str::to_owned)
                    .ok_or_else(|| anyhow!("LINES.{line}.platform 必须是字符串"))
            })
            .transpose()?;
        out.insert(
            line.clone(),
            LineMeta {
                product,
                platform,
                deps,
            },
        );
    }
    Ok(out)
}

/// provider 的加载期校验：PROVIDES 的包线必须在自己的源码段里，且只填一个槽。
fn validate_provides(metas: &[RecipeMeta], catalog: &Catalog) -> Result<()> {
    for meta in metas.iter().filter(|meta| meta.is_provider()) {
        let Some(package_lines) = catalog.lines(&meta.catalog) else {
            bail!(
                "{}: PROVIDES 声明了，但 catalog 没有段 {}",
                meta.name,
                meta.catalog
            );
        };
        for (line, slots) in &meta.provides {
            if !package_lines.contains_key(line) {
                bail!(
                    "{}: PROVIDES 的线 {line} 不在 catalog 的 {} 里",
                    meta.name,
                    meta.catalog
                );
            }
            if slots.len() != 1 {
                bail!(
                    "{}: PROVIDES.{line} 必须只声明一个依赖槽（一个 provider 只填一个槽）",
                    meta.name
                );
            }
            for (slot, lines) in slots {
                if slot.is_empty() {
                    bail!("{}: PROVIDES.{line} 里有空依赖槽名", meta.name);
                }
                if lines.is_empty() {
                    bail!("{}: PROVIDES.{line}.{slot} 不能为空", meta.name);
                }
                if lines.iter().any(String::is_empty) {
                    bail!("{}: PROVIDES.{line}.{slot} 里有空线", meta.name);
                }
            }
        }
    }
    Ok(())
}

fn validate_meta_catalog(metas: &[RecipeMeta], catalog: &Catalog) -> Result<()> {
    validate_provides(metas, catalog)?;

    let product_names: BTreeSet<String> = metas
        .iter()
        .filter(|m| m.kind == Kind::Product)
        .map(|m| m.name.clone())
        .collect();

    for name in &product_names {
        let recipe_series: BTreeSet<String> = metas
            .iter()
            .filter(|m| m.kind == Kind::Product && &m.name == name)
            .filter_map(|m| m.series.clone())
            .collect();
        let Some(lines) = catalog.lines(name) else {
            // 不在 catalog 下载源码的产品（如 FrankenPHP）：版本只能写在 recipe 里，
            // 系列不再和 catalog 比对。
            for meta in metas
                .iter()
                .filter(|m| m.kind == Kind::Product && &m.name == name)
            {
                if meta.version.is_empty() {
                    bail!(
                        "catalog 没有产品段 {name}，{} 的 recipe 必须写 version",
                        meta.series.clone().unwrap_or_default()
                    );
                }
            }
            continue;
        };
        for meta in metas
            .iter()
            .filter(|m| m.kind == Kind::Product && &m.name == name)
        {
            if !meta.version.is_empty() {
                bail!(
                    "{}: catalog 已有产品段 {name}，版本由 catalog 决定，recipe 不能写 version",
                    meta.series.clone().unwrap_or_default()
                );
            }
        }
        let catalog_series: BTreeSet<String> = lines.keys().cloned().collect();
        if recipe_series != catalog_series {
            bail!(
                "catalog 的 {name} 系列与 recipe 不一致：recipe={recipe_series:?} catalog={catalog_series:?}"
            );
        }
    }

    // 没有源码包的工具由 recipe 声明版本；有 catalog 段时版本必须来自 catalog。
    for meta in metas.iter().filter(|m| m.kind == Kind::Tool) {
        if catalog.lines(&meta.name).is_some() && !meta.version.is_empty() {
            bail!(
                "{}: catalog 已有工具段 {}，版本由 catalog 决定，recipe 不能写 version",
                meta.name,
                meta.name
            );
        }
    }

    for (name, lines) in &catalog.components {
        if product_names.contains(name) {
            continue;
        }
        let meta = metas
            .iter()
            .find(|m| &m.name == name)
            .or_else(|| {
                // 变体包可以共用别的段：段名是源码，不是包名。
                metas
                    .iter()
                    .find(|m| m.kind == Kind::Dep && &m.catalog == name)
            })
            .ok_or_else(|| anyhow!("catalog 里的 {name} 没有 recipe"))?;
        if !meta.lines.is_empty() {
            let recipe_lines: BTreeSet<&String> = meta.lines.keys().collect();
            let catalog_lines: BTreeSet<&String> = lines.keys().collect();
            if recipe_lines != catalog_lines {
                bail!(
                    "{name} 的 LINES 与 catalog 不一致：recipe={recipe_lines:?} catalog={catalog_lines:?}"
                );
            }
        }
    }

    for meta in metas.iter().filter(|m| m.kind == Kind::Dep) {
        if product_names.contains(&meta.catalog) {
            bail!("{}: CATALOG 不能指向产品段 {}", meta.name, meta.catalog);
        }
        if catalog.lines(&meta.catalog).is_none() {
            bail!(
                "{}: CATALOG = {:?} 不在 catalog 里",
                meta.name,
                meta.catalog
            );
        }
    }

    for meta in metas.iter().filter(|m| m.kind == Kind::Component) {
        let product = meta.product.clone().unwrap_or_default();
        let product_series: BTreeSet<String> = metas
            .iter()
            .filter(|m| m.kind == Kind::Product && m.name == product)
            .filter_map(|m| m.series.clone())
            .collect();
        if product_series.is_empty() {
            bail!(
                "组件 {} 的 product={product} 没有对应的产品 recipe",
                meta.name
            );
        }
        if !meta.lines.is_empty() && !catalog.components.contains_key(&meta.name) {
            bail!("{} 声明了 LINES，但 catalog 没有同名组件", meta.name);
        }
        for (line, lm) in &meta.lines {
            for series in &lm.product {
                if !product_series.contains(series) {
                    bail!(
                        "组件 {} 的 LINES.{line}.product 里有未知产品系列 {series}",
                        meta.name
                    );
                }
            }
        }
        if !meta.product_lines.is_empty() {
            let Some(component) = catalog.lines(&meta.name) else {
                bail!(
                    "{} 声明了 PRODUCT_LINES，但 catalog 没有同名组件",
                    meta.name
                );
            };
            for (series, allowed) in &meta.product_lines {
                if !product_series.contains(series) {
                    bail!("{} 的 PRODUCT_LINES 里有未知产品系列 {series}", meta.name);
                }
                if allowed.is_empty() {
                    bail!("{} 的 PRODUCT_LINES.{series} 不能为空", meta.name);
                }
                for line in allowed {
                    if !component.contains_key(line) {
                        bail!(
                            "{} 的 PRODUCT_LINES.{series} 引用了 catalog 里不存在的线 {line}",
                            meta.name
                        );
                    }
                }
            }
        }
        if meta.product_dep_lines.is_empty() {
            continue;
        }
        for (series, deps) in &meta.product_dep_lines {
            if !product_series.contains(series) {
                bail!(
                    "{} 的 PRODUCT_DEP_LINES 里有未知产品系列 {series}",
                    meta.name
                );
            }
            for (dep_name, allowed) in deps {
                if allowed.is_empty() {
                    bail!(
                        "{} 的 PRODUCT_DEP_LINES.{series}.{dep_name} 不能为空",
                        meta.name
                    );
                }
                if !crate::bind::slot_exists(metas, dep_name) {
                    bail!(
                        "{} 的 PRODUCT_DEP_LINES.{series}.{dep_name} 不是依赖槽（没有同名 dep，也没有 provider 声明能填它）",
                        meta.name
                    );
                }
                let available = crate::bind::slot_lines(catalog, metas, dep_name);
                for line in allowed {
                    if !available.contains(line) {
                        bail!(
                            "{} 的 PRODUCT_DEP_LINES.{series}.{dep_name} 引用了依赖槽里不存在的线 {line}",
                            meta.name
                        );
                    }
                }
            }
        }
    }
    Ok(())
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
    use crate::bundle::Bundle;

    fn dir() -> PathBuf {
        PathBuf::from(env!("CARGO_MANIFEST_DIR")).join("recipes")
    }

    fn load(
        series: &str,
        selected: &[&str],
        pins: &[(&str, &str)],
    ) -> Result<(Registry, bind::Bindings)> {
        load_product("php", series, selected, pins)
    }

    fn load_product(
        product: &str,
        series: &str,
        selected: &[&str],
        pins: &[(&str, &str)],
    ) -> Result<(Registry, bind::Bindings)> {
        let dir = dir();
        let catalog = Catalog::load(&dir.join("catalog.toml"))?;
        let metas = load_meta(&dir, &catalog)?;
        let platform = crate::platform::PlatformContext::default();
        let bundle = crate::bundle::BundleLayers::load(&dir, product, series, &metas, &platform)?
            .effective(&platform)?;
        let mut pin_map = BTreeMap::new();
        for (name, line) in pins {
            pin_map.insert((*name).to_owned(), bind::SlotChoice::bare(line));
        }
        let selected: Vec<String> = selected.iter().map(|s| (*s).to_owned()).collect();
        let mut selected = selected;
        for name in bundle.default_components.keys() {
            if !selected.contains(name) {
                selected.push(name.clone());
            }
        }
        let bindings = bind::resolve(
            &catalog,
            &bundle,
            &metas,
            product,
            series,
            &selected,
            &crate::lock::EffectivePins {
                lines: pin_map,
                versions: BTreeMap::new(),
            },
            &platform,
            &BTreeMap::new(),
        )?;
        let version = catalog.product_version_for(product, series, series)?;
        let ctx = bind::context(product, series, &version, &bindings);
        let reg = load_targets(
            &dir,
            &catalog,
            product,
            series,
            &version,
            &metas,
            &bindings,
            &bundle.features,
            &[],
            &ctx,
            &crate::platform::PlatformContext::default(),
        )?;
        Ok((reg, bindings))
    }

    #[test]
    fn openssl_ssl_dir_follows_the_host_family() {
        let family = crate::host_commands::Env::load(
            &dir(),
            &crate::platform::PlatformContext::default().os,
        )
        .unwrap()
        .family();
        let expected = match family {
            "rpm" => "--openssldir=/etc/pki/tls",
            "deb" => "--openssldir=/etc/ssl",
            _ => "--openssldir={prefix}/ssl",
        };
        for series in ["7.4", "8.5"] {
            let (reg, _) = load(series, &[], &[]).unwrap();
            let openssl = reg.get("dep:openssl").unwrap();
            assert!(
                openssl
                    .declared_configure()
                    .iter()
                    .any(|arg| arg == expected),
                "{series}: {:?}",
                openssl.declared_configure()
            );
        }
    }

    #[test]
    fn bundled_facts_come_from_the_product_recipe() {
        let (reg, _) = load("8.5", &[], &[]).unwrap();
        let product = reg.product_any().unwrap();
        assert!(product.bundled.contains(&"openssl".to_owned()));
        assert!(product.bundled.contains(&"libxml".to_owned()));
        assert_eq!(
            product.bundled_disable.get("libxml").map(String::as_str),
            Some("--without-libxml")
        );
        assert_eq!(reg.component("openssl").unwrap().source, "bundled");
        assert!(reg.component("openssl").unwrap().url.is_empty());
        assert_eq!(reg.component("swoole").unwrap().source, "external");
        assert!(!reg.component("swoole").unwrap().url.is_empty());
    }

    /// 依赖带一段和产品无关的构建基线；产品 profile 的工具不下发到依赖。
    #[test]
    fn dependencies_carry_a_product_neutral_tool_baseline() {
        let (reg, _) = load("8.5", &[], &[]).unwrap();
        let openssl = reg
            .of_kind(Kind::Dep)
            .find(|target| target.name == "openssl")
            .expect("php 的依赖图里应该有 dep openssl");
        let names: Vec<&str> = openssl
            .tools
            .iter()
            .map(|tool| tool.name.as_str())
            .collect();
        for name in ["make", "ar", "ranlib", "sh"] {
            assert!(names.contains(&name), "依赖基线缺 {name}: {names:?}");
        }
        for name in ["m4", "pkg-config", "patchelf"] {
            assert!(
                !names.contains(&name),
                "依赖不该继承产品工具 {name}: {names:?}"
            );
        }
    }

    #[test]
    fn php_profile_is_shared_and_series_can_extend_it() {
        let (reg, _) = load("8.5", &[], &[]).unwrap();
        let product = reg.product_any().unwrap();
        assert!(!product.profile.tools.iter().any(|tool| tool.name == "gcc"));
        let toolchain = product.toolchain.as_ref().expect("8.5 要声明 toolchain");
        assert_eq!(toolchain.gcc.len(), 1);
        assert_eq!(toolchain.gcc[0].min, "9");
        assert!(!product.profile.post_install.is_empty());
        assert_eq!(product.profile.entry_template, "entry.sh");
        assert_eq!(product.profile.env["CC"], "gcc");
        assert_eq!(product.profile.register_dir("php-ini"), Some("etc/conf.d"));
        assert_eq!(product.profile.register_dir("site-packages"), None);

        let (reg, _) = load("8.0", &[], &[]).unwrap();
        let product = reg.product_any().unwrap();
        assert_eq!(product.profile.env["CC"], "gcc");
        let toolchain = product.toolchain.as_ref().expect("8.0 要声明 toolchain");
        assert_eq!(
            toolchain.gcc.last().unwrap().cflags,
            "-std=gnu17 -Wno-error=incompatible-pointer-types"
        );
    }

    #[test]
    fn php_sapis_are_declared_per_series() {
        let (reg, _) = load("8.5", &[], &[]).unwrap();
        let product = reg.product_any().unwrap();
        let domain = crate::domain::for_product(product).unwrap();
        let sapis = domain.entries("sapi").unwrap();
        for name in ["cli", "fpm", "cgi"] {
            assert!(sapis.contains_key(name), "缺少 sapi {name}");
        }
        assert_eq!(sapis["cli"].artifacts, vec!["bin/php".to_owned()]);
        assert_eq!(sapis["fpm"].artifacts, vec!["sbin/php-fpm".to_owned()]);
        assert!(
            sapis["fpm"].disable_flags.is_empty(),
            "PHP 没有 --disable-fpm，不能生成禁用参数"
        );
        assert_eq!(sapis["fpm"].config["user"].flags, "--with-fpm-user={value}");
    }

    #[test]
    fn php_bundle_default_sapis_are_declared() {
        for series in ["7.4", "8.0", "8.1", "8.2", "8.3", "8.4", "8.5", "8.6"] {
            let (reg, _) = load(series, &[], &[]).unwrap();
            let product = reg.product_any().unwrap();
            let bundle =
                crate::bundle::Bundle::load(&dir().join(format!("bundles/php/{series}.toml")))
                    .unwrap();
            let domain = crate::domain::for_product(product).unwrap();
            let defaults = domain.section_default(&bundle, "sapi").unwrap();
            assert!(!defaults.is_empty(), "{series} 没有默认 sapi");
            let sapis = domain.entries("sapi").unwrap();
            for name in &defaults {
                assert!(
                    sapis.contains_key(name),
                    "{series} 的默认 sapi {name} 没有声明"
                );
            }
        }
    }

    #[test]
    fn nginx_profile_is_shared() {
        let (reg, _) = load_product("nginx", "1.29", &[], &[]).unwrap();
        let product = reg.product_any().unwrap();
        assert!(product.profile.tools.iter().any(|tool| tool.name == "perl"));
        assert_eq!(product.profile.entry, "");
        assert!(product.profile.post_install.is_empty());
    }

    #[test]
    fn php_profile_declares_ini_backup() {
        let (reg, _) = load("8.5", &[], &[]).unwrap();
        let backup = reg
            .product_any()
            .unwrap()
            .profile
            .backup
            .as_ref()
            .expect("PHP 应该声明 backup");
        assert_eq!(backup.relative_dir, "backup");
        assert_eq!(backup.name, "{timestamp}_{component}.ini");
    }

    #[test]
    fn nginx_profile_has_no_backup() {
        let (reg, _) = load_product("nginx", "1.29", &[], &[]).unwrap();
        assert!(reg.product_any().unwrap().profile.backup.is_none());
    }

    #[test]
    fn backup_policy_rejects_bad_templates() {
        let policy = |relative_dir: &str, name: &str| BackupPolicy {
            relative_dir: relative_dir.into(),
            name: name.into(),
        };
        policy("backup", "{timestamp}_{component}.ini")
            .validate("test")
            .unwrap();
        policy("backup/php", "{component}-{mode}.ini")
            .validate("test")
            .unwrap();
        for bad in [
            policy("", "{component}.ini"),
            policy("../x", "{component}.ini"),
            policy("backup", "fixed.ini"),
            policy("backup", "{component}/x.ini"),
            policy("backup", "{unknown}.ini"),
        ] {
            assert!(bad.validate("test").is_err(), "{bad:?}");
        }
    }

    #[test]
    fn nginx_profile_has_no_php_env_or_prepare() {
        let (reg, _) = load_product("nginx", "1.29", &["lua-nginx-module"], &[]).unwrap();
        let product = reg.product_any().unwrap();
        let nginx_component = reg.component("lua-nginx-module").unwrap();
        for key in product.profile.env.keys() {
            assert!(!key.starts_with("PHP_"), "nginx profile 不应有 {key}");
        }
        for mode in product.profile.modes.values() {
            for step in &mode.steps {
                assert!(!step.contains("phpize"), "nginx 步骤不应含 phpize: {step}");
            }
        }

        // PHP profile 反过来要有 phpize 步骤；autoconf 走 PATH，不用环境变量。
        let (reg, _) = load("8.5", &[], &[]).unwrap();
        let product = reg.product_any().unwrap();
        assert!(!product.profile.env.contains_key("PHP_AUTOCONF"));
        assert!(product.profile.tools.iter().any(|tool| tool.name == "m4"));
        let shared = product.profile.modes.get("shared").unwrap();
        assert!(shared.steps.iter().any(|step| step.contains("phpize")));

        assert!(nginx_component.prepare.is_empty());
    }

    #[test]
    fn php_bundled_extensions_declare_config_m4_prepare() {
        let (reg, _) = load("8.5", &[], &[]).unwrap();
        for name in ["openssl", "zlib"] {
            let component = reg.component(name).unwrap();
            assert!(
                component
                    .prepare
                    .iter()
                    .any(|line| line.contains("config0.m4") && line.contains("config.m4")),
                "{name}: {:?}",
                component.prepare
            );
        }

        let (reg, _) = load_product("nginx", "1.29", &[], &[]).unwrap();
        let component = reg.component("lua-nginx-module").unwrap();
        assert!(
            !component
                .prepare
                .iter()
                .any(|line| line.contains("config0.m4"))
        );
    }

    #[test]
    fn default_selection_comes_from_the_bundle_table() {
        let dir = dir();
        let bundle = Bundle::load(&dir.join("bundles/php/8.5.toml")).unwrap();
        let (reg, _) = load("8.5", &[], &[]).unwrap();
        let sel = crate::bundle::selection(
            &reg,
            &bundle,
            "8.5",
            &bundle
                .default_components
                .keys()
                .cloned()
                .collect::<Vec<_>>(),
        )
        .unwrap();
        assert_eq!(
            sel.mode_of(reg.component("curl").unwrap()),
            "static".to_owned()
        );
        // curl 不再有 component_presets；默认 dep feature 来自
        // defaults.toml 的 [dep_features]，不在 Selection 里。
        assert!(sel.per_component["curl"].deps.is_empty());
        assert_eq!(
            sel.features_of(reg.component("openssl").unwrap()),
            Some(&BTreeSet::from(["argon2".to_owned()]))
        );
    }

    #[test]
    fn argon2_requires_the_right_series_and_openssl_line() {
        let (reg, _) = load("8.5", &["openssl"], &[]).unwrap();
        assert!(
            reg.component("openssl")
                .unwrap()
                .features
                .contains_key("argon2")
        );
        assert!(Selection::parse(&reg, &["openssl=feature:[argon2]".into()]).is_ok());

        let (reg, _) = load("8.5", &["openssl"], &[("openssl", "3.0")]).unwrap();
        let err = Selection::parse(&reg, &["openssl=feature:[argon2]".into()])
            .unwrap_err()
            .to_string();
        assert!(err.contains("需要 dep:openssl 3.5, 4.0，当前 3.0"), "{err}");

        let (reg, _) = load("8.2", &["openssl"], &[]).unwrap();
        let err = Selection::parse(&reg, &["openssl=feature:[argon2]".into()])
            .unwrap_err()
            .to_string();
        assert!(
            err.contains("需要产品系列 8.4, 8.5, 8.6，当前 8.2"),
            "{err}"
        );
    }

    #[test]
    fn feature_selection_is_validated_and_can_be_cleared() {
        let (reg, _) = load("8.5", &[], &[]).unwrap();
        let sel = Selection::parse(&reg, &["openssl=feature:[argon2]".into()]).unwrap();
        assert_eq!(
            sel.features_of(reg.component("openssl").unwrap()),
            Some(&BTreeSet::from(["argon2".to_owned()]))
        );

        let sel = Selection::parse(&reg, &["openssl=feature:[]".into()]).unwrap();
        assert_eq!(
            sel.features_of(reg.component("openssl").unwrap()),
            Some(&BTreeSet::from([]))
        );

        let err = Selection::parse(&reg, &["openssl=feature:argon2".into()])
            .unwrap_err()
            .to_string();
        assert!(err.contains("必须写方括号"), "{err}");
    }

    #[test]
    fn provider_package_reads_a_shared_source_section() {
        let dir = dir();
        let catalog = Catalog::load(&dir.join("catalog.toml")).unwrap();
        let metas = load_meta(&dir, &catalog).unwrap();
        let meta = metas
            .iter()
            .find(|meta| meta.kind == Kind::Dep && meta.name == "zlib-ng-compat")
            .unwrap();
        // 段名是源码，不复用成包名。
        assert_eq!(meta.catalog, "zlib-ng");
        assert!(metas.iter().all(|meta| meta.name != "zlib-ng"));
        assert!(catalog.lines("zlib-ng").unwrap().contains_key("2.3"));
    }

    #[test]
    fn zlib_provider_defaults_follow_the_series() {
        for series in ["7.4", "8.0", "8.1", "8.2", "8.3", "8.4", "8.5", "8.6"] {
            let (_, bindings) = load(series, &[], &[]).unwrap();
            assert_eq!(
                bindings.lines["zlib"].package, "zlib-ng-compat",
                "php {series}"
            );
            assert_eq!(bindings.lines["zlib"].line, "2.3", "php {series}");
        }
        for series in ["1.29", "1.30", "1.31"] {
            let (_, bindings) = load_product("nginx", series, &[], &[]).unwrap();
            assert_eq!(
                bindings.lines["zlib"].package, "zlib-ng-compat",
                "nginx {series}"
            );
            assert_eq!(bindings.lines["zlib"].line, "2.3", "nginx {series}");
        }
    }

    #[test]
    fn every_series_builds_with_bundle_defaults() {
        let dir = dir();
        let catalog = Catalog::load(&dir.join("catalog.toml")).unwrap();
        for series in catalog.lines("php").unwrap().keys() {
            let series = series.clone();
            // 8.6 还没适配；swoole / xdebug 也没有支持 8.6 的版本线，不在这里验收。
            if series == "8.6" {
                continue;
            }
            let (reg, bindings) = load(&series, &["swoole", "openssl", "xdebug"], &[]).unwrap();
            let product = reg.product_any().unwrap();
            assert_eq!(
                product.version,
                catalog
                    .product_version_for("php", &series, &series)
                    .unwrap()
            );
            assert_eq!(product.line, series);
            assert!(reg.get("dep:swoole").is_none());
            let swoole = reg.component("swoole").unwrap();
            assert_eq!(swoole.line, bindings.lines["swoole"].virtual_line);
            assert_eq!(swoole.version, bindings.artifacts["swoole"].version);
            assert!(
                swoole.needs.contains(&Need::from("openssl")),
                "{series} swoole 应该依赖 openssl"
            );
            assert_eq!(
                reg.get("dep:openssl").unwrap().line,
                bindings.lines["openssl"].line
            );
            assert_eq!(
                reg.get("dep:libcurl").unwrap().version,
                catalog
                    .get("libcurl", bindings.lines["libcurl"].line.as_str())
                    .unwrap()
                    .version
            );
        }
    }

    #[test]
    fn bundle_dep_line_conflict_with_a_component_is_an_error() {
        let err = load("8.2", &["swoole"], &[("swoole", "4.8")])
            .unwrap_err()
            .to_string();
        assert!(err.contains("bundle 里 openssl = 3.5"), "{err}");
        assert!(err.contains("1.1.1"), "{err}");
    }

    #[test]
    fn hard_pin_conflict_is_an_error() {
        let err = load("8.2", &["swoole"], &[("swoole", "4.8"), ("openssl", "3.5")])
            .unwrap_err()
            .to_string();
        assert!(err.contains("冲突"), "{err}");
    }

    #[test]
    fn unsupported_product_line_is_an_error() {
        let err = load("8.5", &["swoole"], &[("swoole", "4.8")])
            .unwrap_err()
            .to_string();
        assert!(err.contains("不支持产品 8.5"), "{err}");
    }

    #[test]
    fn preparse_reads_version_option() {
        let raw =
            preparse(&["swoole=mode:shared,dep:libcurl[ssl],version:6.2".to_owned()]).unwrap();
        assert_eq!(raw.len(), 1);
        assert_eq!(raw[0].name, "swoole");
        assert_eq!(raw[0].version.as_deref(), Some("6.2"));
    }

    #[test]
    fn preparse_reads_two_components_in_one_spec() {
        let raw = preparse(&["curl,openssl=version:4.0".to_owned()]).unwrap();
        let names: Vec<&str> = raw.iter().map(|item| item.name.as_str()).collect();
        assert_eq!(names, vec!["curl", "openssl"]);
        assert_eq!(raw[1].version.as_deref(), Some("4.0"));

        // add 走 preparse_single，仍然只接受一个组件。
        let err = preparse_single(&["a,b".to_owned()])
            .unwrap_err()
            .to_string();
        assert!(err.contains("一次只能指定一个组件"), "{err}");
    }

    #[test]
    fn gd_preset_is_used_for_explicit_selection() {
        let dir = dir();
        let (reg, _) = load("8.5", &[], &[]).unwrap();
        let bundle = Bundle::load(&dir.join("bundles/php/8.5.toml")).unwrap();
        let presets = crate::bundle::presets(
            &reg,
            &bundle,
            "8.5",
            &["gd".to_owned(), "openssl".to_owned()],
        )
        .unwrap();
        assert_eq!(
            presets.per_component["gd"].features,
            Some(BTreeSet::from([
                "freetype".to_owned(),
                "jpeg".to_owned(),
                "webp".to_owned(),
            ]))
        );
        assert_eq!(
            presets.per_component["openssl"].features,
            Some(BTreeSet::from(["argon2".to_owned()]))
        );
    }

    #[test]
    fn default_component_ref_uses_preset_and_local_mode() {
        let (reg, _) = load("8.5", &[], &[]).unwrap();
        let path =
            std::env::temp_dir().join(format!("phprt-bundle-gd-ref-{}.toml", std::process::id()));
        std::fs::write(
            &path,
            r#"
product = "php"
[component_presets]
gd = { features = ["jpeg", "webp", "freetype"] }
[default_components]
gd = { ref = "component_presets.gd", mode = "shared" }
"#,
        )
        .unwrap();
        let bundle = Bundle::load(&path).unwrap();
        let sel = crate::bundle::selection(&reg, &bundle, "8.5", &["gd".to_owned()]).unwrap();
        assert_eq!(
            sel.per_component["gd"].features,
            Some(BTreeSet::from([
                "freetype".to_owned(),
                "jpeg".to_owned(),
                "webp".to_owned(),
            ]))
        );
        assert_eq!(sel.per_component["gd"].mode.as_deref(), Some("shared"));
        let _ = std::fs::remove_file(&path);
    }

    #[test]
    fn bundle_specs_only_cover_selected_components() {
        let dir = dir();
        let bundle = Bundle::load(&dir.join("bundles/php/8.5.toml")).unwrap();
        let (reg, _) = load("8.5", &[], &[]).unwrap();
        let selected = ["openssl".to_owned()];

        let presets = crate::bundle::presets(&reg, &bundle, "8.5", &selected).unwrap();
        assert!(presets.per_component.contains_key("openssl"));
        assert!(!presets.per_component.contains_key("gd"));
        assert!(!presets.per_component.contains_key("curl"));

        let defaults = crate::bundle::selection(&reg, &bundle, "8.5", &selected).unwrap();
        assert!(defaults.per_component.contains_key("openssl"));
        assert!(!defaults.per_component.contains_key("curl"));
    }

    #[test]
    fn bundle_default_name_must_exist_even_when_not_selected() {
        let (reg, _) = load("8.5", &[], &[]).unwrap();
        let path = std::env::temp_dir().join(format!(
            "phprt-bundle-unknown-default-{}.toml",
            std::process::id()
        ));
        std::fs::write(
            &path,
            "product = \"php\"\n[default_components]\nnope = {}\n",
        )
        .unwrap();
        let bundle = Bundle::load(&path).unwrap();
        let err = crate::bundle::selection(&reg, &bundle, "8.5", &[])
            .unwrap_err()
            .to_string();
        let _ = std::fs::remove_file(&path);
        assert!(err.contains("component:nope"), "{err}");
    }

    #[test]
    fn gd_loads_for_series_with_bundled_facts() {
        for series in ["7.4", "8.0", "8.1", "8.2", "8.3", "8.4", "8.5", "8.6"] {
            let (reg, _) = load(series, &[], &[]).unwrap();
            assert!(reg.get("component:gd").is_some(), "{series} 应该加载 gd");
        }
    }

    #[test]
    fn zlib_is_bundled_for_minimal_series() {
        // zlib 必须在内置列表里，否则会被 catalog 的同名库记录当成外部 PHP 扩展。
        for series in ["7.4", "8.6"] {
            let (reg, _) = load(series, &[], &[]).unwrap();
            let zlib = reg.component("zlib").unwrap();
            assert_eq!(zlib.source, "bundled", "{series}");
        }
    }

    #[test]
    fn default_components_are_the_same_for_adapted_series() {
        let dir = dir();
        let mut keys: Option<BTreeSet<String>> = None;
        for series in ["7.4", "8.3", "8.4", "8.5"] {
            let bundle = Bundle::load(
                &dir.join("bundles")
                    .join("php")
                    .join(format!("{series}.toml")),
            )
            .unwrap_or_else(|e| panic!("{series} bundle: {e}"));
            let this: BTreeSet<String> = bundle.default_components.keys().cloned().collect();
            match &keys {
                None => keys = Some(this),
                Some(first) => assert_eq!(
                    first,
                    &this,
                    "{series} 的默认集和已验收系列不一致：{:?}",
                    this.symmetric_difference(first).collect::<Vec<_>>()
                ),
            }
        }
    }

    #[test]
    fn opcache_is_default_and_uses_series_mode() {
        let dir = dir();
        let catalog = Catalog::load(&dir.join("catalog.toml")).unwrap();
        for series in catalog.lines("php").unwrap().keys() {
            let bundle = Bundle::load(
                &dir.join("bundles")
                    .join("php")
                    .join(format!("{series}.toml")),
            )
            .unwrap();
            assert!(
                bundle.default_components.contains_key("opcache"),
                "{series} 的默认组件里没有 opcache"
            );

            let (reg, _) = load(series, &[], &[]).unwrap();
            let product = reg.product_any().unwrap();
            let opcache = reg.component("opcache").unwrap();
            let shared = matches!(
                series.as_str(),
                "7.4" | "8.0" | "8.1" | "8.2" | "8.3" | "8.4"
            );
            let expected = if shared { "shared" } else { "static" };
            assert_eq!(opcache.default_mode, expected, "{series}");
            assert_eq!(opcache.modes, vec![expected.to_owned()], "{series}");
            assert_eq!(reg.default_mode(opcache).unwrap(), expected, "{series}");

            let selection =
                crate::bundle::selection(&reg, &bundle, series, &["opcache".to_owned()]).unwrap();
            assert!(
                selection.per_component.contains_key("opcache"),
                "{series} 的默认选择里没有 opcache"
            );
            assert_eq!(selection.mode_of(opcache), expected, "{series}");

            if shared {
                assert_eq!(
                    product.bundled_disable.get("opcache").map(String::as_str),
                    Some("--disable-opcache"),
                    "{series}"
                );
                assert_eq!(opcache.ini, "10-opcache.ini", "{series}");
                assert_eq!(
                    opcache.ini_lines,
                    vec!["zend_extension=opcache.so".to_owned()],
                    "{series}"
                );
            } else {
                assert!(
                    !product.bundled_disable.contains_key("opcache"),
                    "{series} 不能有 --disable-opcache"
                );
                assert!(opcache.ini.is_empty(), "{series}");
                assert!(opcache.ini_lines.is_empty(), "{series}");
            }
        }
    }

    #[test]
    fn gd_product_dep_lines_cover_every_series() {
        let dir = dir();
        let catalog = Catalog::load(&dir.join("catalog.toml")).unwrap();
        let mut metas = load_meta(&dir, &catalog).unwrap();
        let gd = metas
            .iter()
            .find(|m| m.kind == Kind::Component && m.name == "gd")
            .unwrap();
        for series in catalog.lines("php").unwrap().keys() {
            assert!(
                gd.product_dep_lines.contains_key(series),
                "gd 的 PRODUCT_DEP_LINES 缺少 {series}"
            );
        }
        assert_eq!(gd.product_dep_lines["8.5"]["jpeg"], vec!["3.1".to_owned()]);

        let gd = metas
            .iter_mut()
            .find(|m| m.kind == Kind::Component && m.name == "gd")
            .unwrap();
        gd.product_dep_lines
            .insert("9.9".to_owned(), BTreeMap::new());
        let err = validate_meta_catalog(&metas, &catalog)
            .unwrap_err()
            .to_string();
        assert!(err.contains("PRODUCT_DEP_LINES"), "{err}");
    }

    #[test]
    fn gd_product_dep_lines_reject_other_lines() {
        let dir = dir();
        let mut catalog = Catalog::load(&dir.join("catalog.toml")).unwrap();
        catalog.components.get_mut("libjpeg-turbo").unwrap().insert(
            "4.0".into(),
            vec![crate::catalog::Artifact {
                version: "4.0.0".into(),
                url: "https://example.com/jpeg-4.0.0.tar.gz".into(),
                sha256: String::new(),
            }],
        );
        let mut metas = load_meta(&dir, &catalog).unwrap();
        metas
            .iter_mut()
            .find(|m| m.kind == Kind::Dep && m.name == "libjpeg-turbo")
            .unwrap()
            .provides
            .insert(
                "4.0".into(),
                BTreeMap::from([("jpeg".into(), vec!["4.0".into()])]),
            );
        let bundle = Bundle::load(&dir.join("bundles/php/8.5.toml")).unwrap();
        let mut pins = BTreeMap::new();
        pins.insert("jpeg".to_owned(), bind::SlotChoice::bare("4.0"));
        let err = crate::bind::resolve(
            &catalog,
            &bundle,
            &metas,
            "php",
            "8.5",
            &["gd".into()],
            &crate::lock::EffectivePins {
                lines: pins,
                versions: BTreeMap::new(),
            },
            &crate::platform::PlatformContext::default(),
            &BTreeMap::new(),
        )
        .unwrap_err()
        .to_string();
        assert!(err.contains("jpeg 4.0 与当前产品/组件选择冲突"), "{err}");
    }

    #[test]
    fn gd_dependencies_are_bound_and_ordered() {
        let (mut reg, bindings) = load("8.5", &["gd"], &[]).unwrap();
        assert_eq!(bindings.lines["jpeg"].package, "libjpeg-turbo");
        assert_eq!(bindings.lines["jpeg"].line, "3.1");
        assert_eq!(bindings.lines["libpng"].line, "1.6");
        assert_eq!(bindings.lines["freetype"].line, "2.13");

        let sel = Selection::parse(&reg, &["gd=feature:[jpeg,webp,freetype]".into()]).unwrap();
        let features = sel.features(&reg);
        let product = reg.product_any().unwrap();
        let product_id = product.id();
        reg.targets.get_mut(&product_id).unwrap().components = vec!["gd".into()];
        let order =
            crate::plan::resolve(&reg, &product_id, &sel, &features, &BTreeMap::new()).unwrap();
        let ids: Vec<String> = order.iter().map(|t| t.id()).collect();
        let pos = |id: &str| ids.iter().position(|x| x == id).unwrap();
        assert!(pos("dep:zlib") < pos("dep:libpng"));
        assert!(pos("dep:libpng") < pos("dep:freetype"));
        assert!(pos("dep:libpng") < pos("dep:jpeg"));
        assert!(pos("component:gd") < pos(&product_id));
        assert!(pos("dep:jpeg") < pos("component:gd"));
    }

    #[test]
    fn imagick_binds_the_provider_only_jpeg_slot() {
        let (reg, bindings) = load("8.5", &["imagick"], &[]).unwrap();
        assert_eq!(bindings.lines["jpeg"].package, "libjpeg-turbo");
        assert_eq!(bindings.lines["jpeg"].line, "3.1");
        assert!(reg.get("dep:jpeg").is_some());
    }

    #[test]
    fn product_features_merge_needs_and_configure() {
        fn demo() -> Vec<Target> {
            let mut product = Target {
                kind: Kind::Product,
                name: "demo".to_owned(),
                series: "1.0".to_owned(),
                needs: vec![Need::from("zlib")],
                build: Some(crate::flow::BuildFlow::Autoconf(
                    crate::flow::AutoconfFlow {
                        script: "./configure".to_owned(),
                        configure: vec!["--prefix={tree}".to_owned()],
                        make: vec![],
                        shared: None,
                        static_: None,
                    },
                )),
                ..Target::default()
            };
            product.features.insert(
                "xcrypt".to_owned(),
                Feature {
                    needs: vec![Need::from("libxcrypt")],
                    configure: vec!["--with-ld-opt=-L{dep:libxcrypt}/lib".to_owned()],
                    ..Feature::default()
                },
            );
            let dep = Target {
                kind: Kind::Dep,
                name: "libxcrypt".to_owned(),
                version: "4.5.2".to_owned(),
                ..Target::default()
            };
            vec![product, dep]
        }

        let mut reg = Registry::from_targets(demo()).unwrap();
        apply_product_features(&mut reg, "demo", "1.0", &[], &[]).unwrap();
        assert_eq!(reg.product("demo").unwrap().needs, ["zlib".to_owned()]);

        let mut reg = Registry::from_targets(demo()).unwrap();
        apply_product_features(
            &mut reg,
            "demo",
            "1.0",
            &["xcrypt".to_owned()],
            &["xcrypt".to_owned()],
        )
        .unwrap();
        let product = reg.product("demo").unwrap();
        assert_eq!(product.needs, ["zlib".to_owned(), "libxcrypt".to_owned()]);
        assert_eq!(
            product.declared_configure(),
            [
                "--prefix={tree}".to_owned(),
                "--with-ld-opt=-L{dep:libxcrypt}/lib".to_owned()
            ]
        );

        let mut reg = Registry::from_targets(demo()).unwrap();
        let err = apply_product_features(
            &mut reg,
            "demo",
            "1.0",
            &["missing".to_owned()],
            &["missing".to_owned()],
        )
        .unwrap_err()
        .to_string();
        assert!(err.contains("只有：xcrypt"), "{err}");
    }

    #[test]
    fn unselected_product_feature_applies_disable() {
        let mut product = demo_product();
        product.features.insert(
            "rocksdb".to_owned(),
            Feature {
                configure: vec!["-DWITH_ROCKSDB=ON".to_owned()],
                disable: vec!["-DWITH_ROCKSDB=OFF".to_owned()],
                artifacts: vec!["lib/plugin/{name}.so".to_owned()],
                verify: vec!["{tree}/bin/demo --version".to_owned()],
                desc: "RocksDB 存储引擎".to_owned(),
                ..Feature::default()
            },
        );

        let mut reg = Registry::from_targets(vec![product]).unwrap();
        apply_product_features(&mut reg, "demo", "1.0", &[], &[]).unwrap();
        let product = reg.product("demo").unwrap();
        assert_eq!(
            product.declared_configure(),
            ["--prefix={tree}", "-DWITH_ROCKSDB=OFF"]
        );
        assert!(product.artifacts.is_empty());
        assert!(product.feature_verify.is_empty());
        assert!(product.selected_features.is_empty());
    }

    #[test]
    fn selected_product_feature_contributes_artifacts_and_verify() {
        let mut product = demo_product();
        product.features.insert(
            "rocksdb".to_owned(),
            Feature {
                configure: vec!["-DWITH_ROCKSDB=ON".to_owned()],
                disable: vec!["-DWITH_ROCKSDB=OFF".to_owned()],
                artifacts: vec!["lib/plugin/{name}.so".to_owned()],
                verify: vec!["{tree}/bin/demo --version".to_owned()],
                desc: "RocksDB 存储引擎".to_owned(),
                ..Feature::default()
            },
        );

        let mut reg = Registry::from_targets(vec![product]).unwrap();
        apply_product_features(
            &mut reg,
            "demo",
            "1.0",
            &["rocksdb".to_owned()],
            &["rocksdb".to_owned()],
        )
        .unwrap();
        let product = reg.product("demo").unwrap();
        assert_eq!(
            product.declared_configure(),
            ["--prefix={tree}", "-DWITH_ROCKSDB=ON"]
        );
        assert_eq!(product.artifacts, ["lib/plugin/{name}.so"]);
        assert_eq!(product.feature_verify, ["{tree}/bin/demo --version"]);
        assert_eq!(product.selected_features, ["rocksdb"]);
    }

    #[test]
    fn unavailable_default_product_feature_is_skipped() {
        let mut product = demo_product();
        product.features.insert(
            "ndb".to_owned(),
            Feature {
                configure: vec!["-DWITH_NDB=ON".to_owned()],
                disable: vec!["-DWITH_NDB=OFF".to_owned()],
                requires: Requires {
                    product: vec!["9.0".to_owned()],
                    ..Requires::default()
                },
                ..Feature::default()
            },
        );

        let mut reg = Registry::from_targets(vec![product]).unwrap();
        apply_product_features(&mut reg, "demo", "1.0", &["ndb".to_owned()], &[]).unwrap();
        let product = reg.product("demo").unwrap();
        // 不可用的默认项既不加 configure，也不加 disable。
        assert_eq!(product.declared_configure(), ["--prefix={tree}"]);
        assert!(product.selected_features.is_empty());
    }

    #[test]
    fn unavailable_explicit_product_feature_is_an_error() {
        let mut product = demo_product();
        product.features.insert(
            "ndb".to_owned(),
            Feature {
                configure: vec!["-DWITH_NDB=ON".to_owned()],
                requires: Requires {
                    product: vec!["9.0".to_owned()],
                    ..Requires::default()
                },
                ..Feature::default()
            },
        );

        let mut reg = Registry::from_targets(vec![product]).unwrap();
        let err = apply_product_features(
            &mut reg,
            "demo",
            "1.0",
            &["ndb".to_owned()],
            &["ndb".to_owned()],
        )
        .unwrap_err()
        .to_string();
        assert!(err.contains("需要产品系列 9.0"), "{err}");
        assert!(err.contains("显式选择的 feature"), "{err}");
    }

    fn demo_product() -> Target {
        let mut profile = Profile::default();
        profile.modes.insert(
            "static".to_owned(),
            ProfileMode {
                strategy: "fold".to_owned(),
                ..Default::default()
            },
        );
        Target {
            kind: Kind::Product,
            name: "demo".to_owned(),
            series: "1.0".to_owned(),
            version: "1.0".to_owned(),
            url: "https://example.com/demo.tar.gz".to_owned(),
            profile,
            build: Some(crate::flow::BuildFlow::Autoconf(
                crate::flow::AutoconfFlow {
                    script: "./configure".to_owned(),
                    configure: vec!["--prefix={tree}".to_owned()],
                    make: vec!["make".to_owned(), "make install".to_owned()],
                    shared: None,
                    static_: None,
                },
            )),
            ..Target::default()
        }
    }

    #[test]
    fn product_feature_configure_options_append_in_enabled_order() {
        let mut product = demo_product();
        product.configure_options.insert(
            "--with-ld-opt".to_owned(),
            vec!["-Lbase".to_owned(), "-Lbase".to_owned()],
        );
        product
            .configure_options
            .insert("--with-cc-opt".to_owned(), vec!["-Ibase".to_owned()]);
        for (name, values) in [("a", vec!["-La"]), ("b", vec!["-Lb1", "-Lb2"])] {
            product.features.insert(
                name.to_owned(),
                Feature {
                    configure_options: BTreeMap::from([(
                        "--with-ld-opt".to_owned(),
                        values.iter().map(|value| (*value).to_owned()).collect(),
                    )]),
                    ..Feature::default()
                },
            );
        }
        let mut reg = Registry::from_targets(vec![product]).unwrap();

        // feature 未启用时只有基础值；重复的值不去重。
        apply_product_features(&mut reg, "demo", "1.0", &[], &[]).unwrap();
        assert_eq!(
            reg.product("demo").unwrap().configure_options["--with-ld-opt"],
            ["-Lbase", "-Lbase"]
        );

        // 值按 feature 的启用顺序追加：b 在前，b 的两个值保持声明顺序；
        // 不同 key 互不影响，普通 configure 也不变。
        apply_product_features(
            &mut reg,
            "demo",
            "1.0",
            &["b".to_owned(), "a".to_owned()],
            &["b".to_owned(), "a".to_owned()],
        )
        .unwrap();
        let product = reg.product("demo").unwrap();
        assert_eq!(
            product.configure_options["--with-ld-opt"],
            ["-Lbase", "-Lbase", "-Lb1", "-Lb2", "-La"]
        );
        assert_eq!(product.configure_options["--with-cc-opt"], ["-Ibase"]);
        assert_eq!(product.declared_configure(), ["--prefix={tree}"]);
    }

    #[test]
    fn configure_options_reject_conflicting_configure_flag() {
        let mut product = demo_product();
        product
            .declared_configure_mut()
            .push("--with-ld-opt=-L/x/lib".to_owned());
        product
            .configure_options
            .insert("--with-ld-opt".to_owned(), vec!["-L/y/lib".to_owned()]);
        let err = product
            .validate(Path::new("demo.star"))
            .unwrap_err()
            .to_string();
        assert!(
            err.contains("configure 和 configure_options 都声明了 --with-ld-opt"),
            "{err}"
        );

        // 只是前缀相似的另一选项不算冲突。
        *product.declared_configure_mut() = vec!["--with-ld-opt-extra=1".to_owned()];
        product.validate(Path::new("demo.star")).unwrap();

        // feature 内部也不允许两种写法并存。
        let mut feature_product = demo_product();
        feature_product.features.insert(
            "xcrypt".to_owned(),
            Feature {
                configure: vec!["--with-ld-opt=-L/y/lib".to_owned()],
                configure_options: BTreeMap::from([(
                    "--with-ld-opt".to_owned(),
                    vec!["-L/z/lib".to_owned()],
                )]),
                ..Feature::default()
            },
        );
        let err = feature_product
            .validate(Path::new("demo.star"))
            .unwrap_err()
            .to_string();
        assert!(err.contains("feature xcrypt"), "{err}");
        assert!(err.contains("都声明了 --with-ld-opt"), "{err}");
    }

    #[test]
    fn configure_options_reject_bad_keys_and_values() {
        let mut product = demo_product();
        product
            .configure_options
            .insert("with-ld-opt".to_owned(), vec!["-L/x/lib".to_owned()]);
        let err = product
            .validate(Path::new("demo.star"))
            .unwrap_err()
            .to_string();
        assert!(err.contains("必须是不带值的选项名"), "{err}");

        product.configure_options = BTreeMap::from([("--with-ld-opt".to_owned(), vec![])]);
        let err = product
            .validate(Path::new("demo.star"))
            .unwrap_err()
            .to_string();
        assert!(err.contains("不能为空"), "{err}");

        product.configure_options =
            BTreeMap::from([("--with-ld-opt".to_owned(), vec!["-L/a -L/b".to_owned()])]);
        let err = product
            .validate(Path::new("demo.star"))
            .unwrap_err()
            .to_string();
        assert!(err.contains("必须恰好是一个参数"), "{err}");

        // dep / component 的 feature 不支持 configure_options，只能写在产品上。
        let dep = Target {
            kind: Kind::Dep,
            name: "demo".to_owned(),
            version: "1.0".to_owned(),
            url: "https://example.com/demo.tar.gz".to_owned(),
            build: Some(crate::flow::BuildFlow::Autoconf(
                crate::flow::AutoconfFlow {
                    script: "./configure".to_owned(),
                    configure: vec![],
                    make: vec![],
                    shared: None,
                    static_: None,
                },
            )),
            features: BTreeMap::from([(
                "extra".to_owned(),
                Feature {
                    configure_options: BTreeMap::from([(
                        "--with-ld-opt".to_owned(),
                        vec!["-L/x".to_owned()],
                    )]),
                    ..Feature::default()
                },
            )]),
            ..Target::default()
        };
        let err = dep
            .validate(Path::new("demo.star"))
            .unwrap_err()
            .to_string();
        assert!(err.contains("只用于产品 feature"), "{err}");
    }

    #[test]
    fn component_feature_allows_disable_but_not_product_fields() {
        let mut component = Target {
            kind: Kind::Component,
            name: "demo".to_owned(),
            product: "php".to_owned(),
            source: "bundled".to_owned(),
            version: "1.0".to_owned(),
            modes: vec!["static".to_owned()],
            default_mode: "static".to_owned(),
            ..Target::default()
        };
        component.features.insert(
            "argon2".to_owned(),
            Feature {
                configure: vec!["--with-argon2".to_owned()],
                disable: vec!["--without-argon2".to_owned()],
                ..Feature::default()
            },
        );
        component.validate(Path::new("demo.star")).unwrap();

        component.features.get_mut("argon2").unwrap().artifacts = vec!["lib/x.so".to_owned()];
        let err = component
            .validate(Path::new("demo.star"))
            .unwrap_err()
            .to_string();
        assert!(err.contains("只用于产品 feature"), "{err}");
    }

    #[test]
    fn product_feature_artifacts_and_verify_are_validated() {
        let mut product = demo_product();
        product.features.insert(
            "rocksdb".to_owned(),
            Feature {
                artifacts: vec!["/abs/ha_rocksdb.so".to_owned()],
                ..Feature::default()
            },
        );
        let err = product
            .validate(Path::new("demo.star"))
            .unwrap_err()
            .to_string();
        assert!(err.contains("安装树内的相对路径"), "{err}");

        product.features.get_mut("rocksdb").unwrap().artifacts =
            vec!["lib/plugin/ha_rocksdb.so".to_owned()];
        product.features.get_mut("rocksdb").unwrap().verify = vec!["  ".to_owned()];
        let err = product
            .validate(Path::new("demo.star"))
            .unwrap_err()
            .to_string();
        assert!(err.contains("verify 里有空命令"), "{err}");
    }

    #[test]
    fn feature_configure_options_conflict_with_product_configure() {
        let mut product = demo_product();
        product
            .configure_options
            .insert("--with-ld-opt".to_owned(), vec!["-L/x/lib".to_owned()]);
        product.features.insert(
            "xcrypt".to_owned(),
            Feature {
                configure: vec!["--with-ld-opt=-L/y/lib".to_owned()],
                ..Feature::default()
            },
        );
        let err = product
            .validate(Path::new("demo.star"))
            .unwrap_err()
            .to_string();
        assert!(err.contains("冲突"), "{err}");
        assert!(err.contains("--with-ld-opt"), "{err}");
    }

    #[test]
    fn nginx_configure_options_merge_base_and_xcrypt() {
        let (reg, _) = load_product("nginx", "1.29", &[], &[]).unwrap();
        let product = reg.product_any().unwrap();
        // bundle 默认启用 xcrypt：基础值在前，feature 的值追加在后面。
        assert_eq!(
            product.configure_options["--with-ld-opt"],
            [
                "-L{dep:openssl}/lib",
                "-L{dep:pcre2}/lib",
                "-L{dep:zlib}/lib",
                "-L{dep:libxcrypt}/lib"
            ]
        );
        // --with-cc-opt 走同一个机制，不是 --with-ld-opt 的特例。
        assert_eq!(
            product.configure_options["--with-cc-opt"],
            [
                "-I{dep:openssl}/include",
                "-I{dep:pcre2}/include",
                "-I{dep:zlib}/include"
            ]
        );
        // 单值选项不再出现在普通 configure 列表里。
        assert!(
            !product
                .declared_configure()
                .iter()
                .any(|arg| arg.starts_with("--with-cc-opt") || arg.starts_with("--with-ld-opt")),
            "{:?}",
            product.declared_configure()
        );
    }

    #[test]
    fn product_feature_needs_must_be_bound() {
        let mut product = Target {
            kind: Kind::Product,
            name: "demo".to_owned(),
            series: "1.0".to_owned(),
            ..Target::default()
        };
        product.features.insert(
            "xcrypt".to_owned(),
            Feature {
                needs: vec![Need::from("libxcrypt")],
                ..Feature::default()
            },
        );
        let mut reg = Registry::from_targets(vec![product]).unwrap();
        let err = apply_product_features(
            &mut reg,
            "demo",
            "1.0",
            &["xcrypt".to_owned()],
            &["xcrypt".to_owned()],
        )
        .unwrap_err()
        .to_string();
        assert!(err.contains("bundle [deps]"), "{err}");
    }

    #[test]
    fn feature_commands_are_checked() {
        let dir = dir();
        let catalog = Catalog::load(&dir.join("catalog.toml")).unwrap();
        let metas = load_meta(&dir, &catalog).unwrap();
        let bindings = crate::bind::resolve(
            &catalog,
            &Bundle::load(&dir.join("bundles/php/8.5.toml")).unwrap(),
            &metas,
            "php",
            "8.5",
            &[],
            &crate::lock::EffectivePins::default(),
            &crate::platform::PlatformContext::default(),
            &BTreeMap::new(),
        )
        .unwrap();
        let version = catalog.product_version_for("php", "8.5", "8.5").unwrap();
        let ctx = crate::bind::context("php", "8.5", &version, &bindings);
        let mut reg = load_targets(
            &dir,
            &catalog,
            "php",
            "8.5",
            &version,
            &metas,
            &bindings,
            &[],
            &[],
            &ctx,
            &crate::platform::PlatformContext::default(),
        )
        .unwrap();
        let id = "dep:jpeg".to_owned();
        let dep = reg.targets.get_mut(&id).unwrap();
        dep.features.insert(
            "missing".into(),
            Feature {
                requires: Requires {
                    commands: vec!["definitely-not-a-phprt-command".into()],
                    ..Default::default()
                },
                ..Default::default()
            },
        );
        let availability = feature_available(&reg, reg.get(&id).unwrap(), "missing").unwrap();
        let FeatureAvailability::Unavailable { reason } = availability else {
            panic!("缺少命令时必须是 Unavailable");
        };
        assert!(
            reason.contains("需要命令 definitely-not-a-phprt-command"),
            "{reason}"
        );
    }

    #[test]
    fn component_openssl_product_lines_are_enforced() {
        let (_, bindings) = load("7.4", &["openssl"], &[]).unwrap();
        assert_eq!(bindings.lines["openssl"].line, "1.1.1");

        let err = load("7.4", &["openssl"], &[("openssl", "3.5")])
            .unwrap_err()
            .to_string();
        assert!(err.contains("冲突"), "{err}");

        let (_, bindings) = load("8.5", &["openssl"], &[("openssl", "4.0")]).unwrap();
        assert_eq!(bindings.lines["openssl"].line, "4.0");
    }

    #[test]
    fn dep_recipes_have_no_product_relationship() {
        let dir = dir();
        let catalog = Catalog::load(&dir.join("catalog.toml")).unwrap();
        let metas = load_meta(&dir, &catalog).unwrap();
        let dep = metas
            .iter()
            .find(|m| m.kind == Kind::Dep && m.name == "openssl")
            .unwrap();
        assert!(dep.lines.is_empty());
        assert!(dep.product_lines.is_empty());

        let component = metas
            .iter()
            .find(|m| m.kind == Kind::Component && m.name == "openssl")
            .unwrap();
        assert_eq!(
            component.product_lines["8.5"],
            vec!["1.1.1", "3.0", "3.5", "4.0"]
        );
    }

    #[test]
    fn dep_recipe_cannot_declare_product_relations() {
        let dir = std::env::temp_dir().join(format!("phprt-dep-lines-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&dir);
        std::fs::create_dir_all(dir.join("dep")).unwrap();
        std::fs::write(dir.join("defs.star"), "").unwrap();
        std::fs::write(
            dir.join("dep/foo.star"),
            r#"
LINES = {"1": {"product": ["8.5"]}}

def target(ctx):
    return {"kind": "dep", "name": "foo", "version": "1", "url": "https://example.com/foo.tar.gz"}

TARGET = target
"#,
        )
        .unwrap();
        let err = load_meta(&dir, &Catalog::default())
            .unwrap_err()
            .to_string();
        assert!(err.contains("dep recipe 不能声明"), "{err}");
        let _ = std::fs::remove_dir_all(&dir);
    }

    #[test]
    fn script_flow_clean_is_rejected_by_recipes() {
        let dir = std::env::temp_dir().join(format!("phprt-script-clean-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&dir);
        std::fs::create_dir_all(dir.join("dep")).unwrap();
        let defs = Path::new(env!("CARGO_MANIFEST_DIR")).join("recipes/defs.star");
        std::fs::copy(defs, dir.join("defs.star")).unwrap();
        std::fs::write(
            dir.join("dep/foo.star"),
            r#"
TARGET = dep(
    name="foo",
    version="1",
    url="https://example.com/foo-1.tar.gz",
    build=script(make=["make"], clean=["make clean"]),
)
"#,
        )
        .unwrap();
        let err = load_meta(&dir, &Catalog::default())
            .unwrap_err()
            .to_string();
        assert!(err.contains("clean") || err.contains("unexpected"), "{err}");
        let _ = std::fs::remove_dir_all(&dir);
    }

    #[test]
    fn old_recipe_layout_is_rejected() {
        let dir = std::env::temp_dir().join(format!("phprt-old-layout-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&dir);
        std::fs::create_dir_all(dir.join("ext")).unwrap();
        std::fs::write(dir.join("defs.star"), "").unwrap();
        std::fs::write(dir.join("php8.5.star"), "TARGET = {}").unwrap();
        let err = load_meta(&dir, &Catalog::default())
            .unwrap_err()
            .to_string();
        assert!(err.contains("旧的 ext/ 目录"), "{err}");
        let _ = std::fs::remove_dir_all(&dir);
    }

    #[test]
    fn catalog_rejects_unknown_versions() {
        let dir = dir();
        let catalog = Catalog::load(&dir.join("catalog.toml")).unwrap();
        assert_eq!(catalog.find_product_series("php", "8.5").unwrap(), "8.5");
        assert_eq!(
            catalog.find_product_series("php", "php@8.5.12").unwrap(),
            "8.5"
        );
        assert!(catalog.find_product_series("php", "8.9").is_err());
    }
    #[test]
    fn rebuild_is_dep_only_and_validated() {
        let dep = |rebuild: &str| -> Target {
            serde_json::from_value(serde_json::json!({
                "kind": "dep",
                "name": "demo",
                "version": "1",
                "url": "https://example.com/demo.tar.gz",
                "rebuild": rebuild,
            }))
            .unwrap()
        };

        assert!(dep("fresh").rebuild_fresh());
        assert!(!dep("incremental").rebuild_fresh());

        let err = dep("bogus")
            .validate(Path::new("demo.star"))
            .unwrap_err()
            .to_string();
        assert!(err.contains("rebuild=bogus"), "{err}");

        let product: Target = serde_json::from_value(serde_json::json!({
            "kind": "product",
            "name": "demo",
            "version": "1",
            "series": "8.5",
            "rebuild": "fresh",
        }))
        .unwrap();
        let err = product
            .validate(Path::new("demo.star"))
            .unwrap_err()
            .to_string();
        assert!(err.contains("只用于 dep"), "{err}");
    }

    #[test]
    fn target_rejects_unknown_fields() {
        let value = serde_json::json!({
            "kind": "dep",
            "name": "demo",
            "version": "1",
            "url": "https://example.com/demo.tar.gz",
            "host_tools": ["cmake"],
        });
        assert!(serde_json::from_value::<Target>(value).is_err());
    }

    #[test]
    fn tool_feature_checks_are_parsed() {
        let spec: ToolSpec = serde_json::from_value(serde_json::json!({
            "name": "perl",
            "min": "5.20",
            "feature_checks": ["findbin"],
        }))
        .unwrap();
        assert_eq!(spec.feature_checks, vec!["findbin".to_owned()]);
    }

    #[test]
    fn need_spec_parses_from_a_recipe_dict_and_a_bare_slot() {
        let slot: Need = serde_json::from_value(serde_json::json!("zlib")).unwrap();
        assert_eq!(slot, Need::Slot("zlib".into()));

        let spec: Need = serde_json::from_value(serde_json::json!({
            "name": "icu",
            "sources": ["bundled", "managed", "system"],
            "configure": {
                "bundled": ["-DWITH_ICU=bundled"],
                "managed": ["-DWITH_ICU={dep:icu}"],
                "system": ["-DWITH_ICU=system"],
            },
        }))
        .unwrap();
        assert_eq!(spec.name(), "icu");
        assert_eq!(spec.spec().unwrap().sources.len(), 3);
    }

    #[test]
    fn need_spec_must_cover_every_source() {
        let need = Need::Spec(NeedSpec {
            slot: "icu".to_owned(),
            sources: vec!["bundled".to_owned(), "managed".to_owned()],
            configure: BTreeMap::from([(
                "bundled".to_owned(),
                vec!["-DWITH_ICU=bundled".to_owned()],
            )]),
        });
        let err = validate_needs(&[need], "fixture").unwrap_err().to_string();
        assert!(err.contains("缺少 configure.managed"), "{err}");
    }

    #[test]
    fn need_spec_rejects_unknown_and_extra_sources() {
        let unknown = Need::Spec(NeedSpec {
            slot: "icu".to_owned(),
            sources: vec!["dynamic".to_owned()],
            configure: BTreeMap::from([(
                "dynamic".to_owned(),
                vec!["-DWITH_ICU=dynamic".to_owned()],
            )]),
        });
        let err = validate_needs(&[unknown], "fixture")
            .unwrap_err()
            .to_string();
        assert!(err.contains("不合法"), "{err}");

        let extra = Need::Spec(NeedSpec {
            slot: "icu".to_owned(),
            sources: vec!["managed".to_owned()],
            configure: BTreeMap::from([
                (
                    "managed".to_owned(),
                    vec!["-DWITH_ICU={dep:icu}".to_owned()],
                ),
                ("system".to_owned(), vec!["-DWITH_ICU=system".to_owned()]),
            ]),
        });
        let err = validate_needs(&[extra], "fixture").unwrap_err().to_string();
        assert!(err.contains("不在 sources 里"), "{err}");
    }

    #[test]
    fn need_spec_rejects_dep_prefix_for_non_managed_sources() {
        let need = Need::Spec(NeedSpec {
            slot: "icu".to_owned(),
            sources: vec!["system".to_owned()],
            configure: BTreeMap::from([(
                "system".to_owned(),
                vec!["-DWITH_ICU={dep:icu}".to_owned()],
            )]),
        });
        let err = validate_needs(&[need], "fixture").unwrap_err().to_string();
        assert!(err.contains("{dep:...}"), "{err}");
    }

    #[test]
    fn need_spec_configure_is_optional_and_may_use_empty_branches() {
        let omitted = Need::Spec(NeedSpec {
            slot: "icu".to_owned(),
            sources: vec!["managed".to_owned(), "bundled".to_owned()],
            configure: BTreeMap::new(),
        });
        validate_needs(std::slice::from_ref(&omitted), "fixture").unwrap();
        assert!(omitted.configure_for(DepSource::Managed).is_empty());
        assert!(omitted.configure_for(DepSource::Bundled).is_empty());

        let empty_branch = Need::Spec(NeedSpec {
            slot: "icu".to_owned(),
            sources: vec!["managed".to_owned(), "system".to_owned()],
            configure: BTreeMap::from([
                (
                    "managed".to_owned(),
                    vec!["-DWITH_ICU={dep:icu}".to_owned()],
                ),
                ("system".to_owned(), Vec::new()),
            ]),
        });
        validate_needs(std::slice::from_ref(&empty_branch), "fixture").unwrap();
        assert!(empty_branch.configure_for(DepSource::System).is_empty());
        assert_eq!(
            empty_branch.configure_for(DepSource::Managed),
            ["-DWITH_ICU={dep:icu}"]
        );
    }

    #[test]
    fn feature_requires_dep_must_reference_top_level_needs() {
        let path = Path::new("/tmp/recipe.star");
        let err = parse_build_definition(
            path,
            RecipeRole::Product,
            serde_json::json!({
                "needs": [],
                "features": {
                    "f": {
                        "needs": ["openssl"],
                        "requires": {"dep": {"openssl": ["3.5"]}}
                    }
                }
            }),
        )
        .unwrap_err()
        .to_string();
        assert!(err.contains("不在顶层 needs 里"), "{err}");

        parse_build_definition(
            path,
            RecipeRole::Product,
            serde_json::json!({
                "needs": ["openssl"],
                "features": {
                    "f": {
                        "needs": ["openssl"],
                        "requires": {"dep": {"openssl": ["3.5"]}}
                    }
                }
            }),
        )
        .unwrap();
    }

    #[test]
    fn need_spec_requires_sources_and_unique_names() {
        let empty = Need::Spec(NeedSpec {
            slot: "icu".to_owned(),
            sources: Vec::new(),
            configure: BTreeMap::new(),
        });
        let err = validate_needs(&[empty], "fixture").unwrap_err().to_string();
        assert!(err.contains("必须声明 sources"), "{err}");

        let err = validate_needs(&[Need::from("zlib"), Need::from("zlib")], "fixture")
            .unwrap_err()
            .to_string();
        assert!(err.contains("重复声明了 zlib"), "{err}");
    }

    #[test]
    fn compilers_are_toolchain_not_tools() {
        for name in ["gcc", "g++", "gxx", "cc", "c++"] {
            let tools = vec![ToolSpec {
                name: name.to_owned(),
                min: "9".to_owned(),
                max: String::new(),
                probe: vec!["--version".to_owned()],
                feature_checks: Vec::new(),
            }];
            let err = validate_tools(&tools, "fixture").unwrap_err().to_string();
            assert!(err.contains("toolchain"), "{err}");
        }
    }

    #[test]
    fn preparse_scheme_reads_many_components_and_version_lines() {
        let raw = preparse_scheme(
            "curl=mode:shared,dep:libcurl[ssl,nghttp2],zip=dep:libzip[encryption],swoole=version:6.2",
        )
        .unwrap();
        let names: Vec<&str> = raw.iter().map(|item| item.name.as_str()).collect();
        assert_eq!(names, vec!["curl", "zip", "swoole"]);
        assert_eq!(raw[2].version.as_deref(), Some("6.2"));

        // `;` 和重复参数等价；单组件命令走 preparse_single。
        let raw = preparse(&["curl=mode:shared;zip=mode:shared".to_owned()]).unwrap();
        let names: Vec<&str> = raw.iter().map(|item| item.name.as_str()).collect();
        assert_eq!(names, vec!["curl", "zip"]);

        let err = preparse_single(&["a,b".to_owned()])
            .unwrap_err()
            .to_string();
        assert!(err.contains("一次只能指定一个组件"), "{err}");
    }

    #[test]
    fn parse_lines_keeps_platform_out_of_dep_names() {
        let value = serde_json::json!({
            "1.0": {
                "platform": "cfg(target_arch = \"x86_64\")",
                "product": ["8.5", "8.6"],
                "openssl": ["3.5", "4.0"],
            }
        });
        let lines = parse_lines(value).unwrap();
        let line = &lines["1.0"];
        assert_eq!(
            line.platform.as_deref(),
            Some("cfg(target_arch = \"x86_64\")")
        );
        assert_eq!(line.product, vec!["8.5", "8.6"]);
        assert_eq!(line.deps["openssl"], vec!["3.5", "4.0"]);
        assert!(!line.deps.contains_key("platform"));
    }

    #[test]
    fn recipe_platform_uses_the_unified_template() {
        let meta = RecipeMeta {
            kind: Kind::Component,
            name: "demo".to_owned(),
            source: PathBuf::from("recipes/components/demo.star"),
            platform: Some("cfg(target_os = \"macos\")".to_owned()),
            ..RecipeMeta::default()
        };
        let err = check_recipe_platform(&meta, &PlatformContext::default())
            .unwrap_err()
            .to_string();
        assert!(err.starts_with("component:demo 不支持当前平台"), "{err}");
        assert!(
            err.contains("声明：PLATFORM = `cfg(target_os = \"macos\")`"),
            "{err}"
        );
        assert!(err.contains("来源：recipes/components/demo.star"), "{err}");
    }

    #[test]
    fn line_platform_filters_lines_and_reports_the_line_field() {
        let mut lines = BTreeMap::new();
        lines.insert(
            "6.0".to_owned(),
            LineMeta {
                product: vec!["8.5".to_owned()],
                platform: Some("cfg(target_os = \"macos\")".to_owned()),
                deps: BTreeMap::new(),
            },
        );
        let meta = RecipeMeta {
            kind: Kind::Component,
            name: "demo".to_owned(),
            source: PathBuf::from("recipes/components/demo.star"),
            lines,
            ..RecipeMeta::default()
        };
        let ctx = PlatformContext::default();
        assert!(!line_supported(&meta, "6.0", &ctx).unwrap());
        let err = line_unsupported(&meta, "6.0", &ctx).to_string();
        assert!(
            err.contains("声明：LINES.6.0.platform = `cfg(target_os = \"macos\")`"),
            "{err}"
        );
    }

    #[test]
    fn feature_platform_is_reported_as_unavailable() {
        let mut target = Target {
            kind: Kind::Component,
            name: "demo".to_owned(),
            product: "php".to_owned(),
            recipe: "recipes/components/demo.star".to_owned(),
            ..Target::default()
        };
        target.features.insert(
            "simd".to_owned(),
            Feature {
                requires: Requires {
                    platform: Some("cfg(target_os = \"macos\")".to_owned()),
                    ..Requires::default()
                },
                ..Feature::default()
            },
        );
        let product = Target {
            kind: Kind::Product,
            name: "php".to_owned(),
            version: "8.5.12".to_owned(),
            series: "8.5".to_owned(),
            ..Target::default()
        };
        let reg = Registry::from_targets([product, target]).unwrap();
        let demo = reg.get("component:demo").unwrap();
        let availability = feature_available(&reg, demo, "simd").unwrap();
        assert!(matches!(
            availability,
            FeatureAvailability::Unavailable { .. }
        ));
        let FeatureAvailability::Unavailable { reason } = availability else {
            unreachable!();
        };
        assert!(reason.contains("不支持当前平台"), "{reason}");
        assert!(
            reason.contains("features.simd.requires.platform"),
            "{reason}"
        );
    }
    #[test]
    fn declaration_ctx_exposes_only_fixed_facts() {
        let resources = crate::package::Resources::discover(&dir())
            .unwrap()
            .unwrap();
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
                "host",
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
        );
        assert_eq!(dep_ctx["role"], "dep");
        assert!(dep_ctx.get("product").is_none());
        assert!(dep_ctx.get("product_series").is_none());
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
        assert!(err.contains("tool 不支持 features"), "{err}");
        let err = parse(
            RecipeRole::ExternalComponent,
            serde_json::json!({"modes": ["static"], "domain": {}}),
        )
        .unwrap_err()
        .to_string();
        assert!(err.contains("不允许 domain"), "{err}");
        let err = parse(RecipeRole::Dep, serde_json::json!({"toolchain": {}}))
            .unwrap_err()
            .to_string();
        assert!(err.contains("不允许 toolchain"), "{err}");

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
        let resources = crate::package::Resources::discover(&dir())
            .unwrap()
            .unwrap();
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

        let layers = crate::bundle::BundleLayers::load_package(
            &resources.root,
            "nginx",
            "1.29",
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
            "nginx",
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
        let resources = crate::package::Resources::discover(&dir())
            .unwrap()
            .unwrap();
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
        let layers = crate::bundle::BundleLayers::load_package(
            &resources.root,
            "nginx",
            "1.29",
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
            "nginx",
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
            &base_slots,
            "nginx",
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
            &with_feature,
            "nginx",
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
            "nginx",
        )
        .unwrap();
        let component_target = load_package_component_target(
            &resources.packages_root,
            &packages,
            &catalog,
            &declarations,
            &product_target,
            "nginx",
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
        let mut active = base_slots.clone();
        active.insert("lua-nginx-module".to_owned());
        for need in &component_definition.needs {
            active.insert(need.slot().to_owned());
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
            &active,
            "nginx",
        )
        .unwrap();
        for expected in [
            "lua-nginx-module",
            "luajit",
            "lua-resty-core",
            "lua-resty-lrucache",
        ] {
            assert!(bindings.lines.contains_key(expected), "缺少 {expected}");
        }
        assert!(!bindings.lines.contains_key("brotli"));
        assert!(!bindings.lines.contains_key("ngx-brotli"));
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
        PathBuf::from(env!("CARGO_MANIFEST_DIR")).join("recipes")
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
        let resources = crate::package::Resources::discover(&dir())
            .unwrap()
            .unwrap();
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
            &package.recipe,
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
        let resources = crate::package::Resources::discover(&dir())
            .unwrap()
            .unwrap();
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
        let layers = crate::bundle::BundleLayers::load_package(
            &resources.root,
            "nginx",
            "1.29",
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
        for (package, feature) in [
            ("libcurl", "ssl"),
            ("libcurl", "nghttp2"),
            ("libcurl", "zlib"),
            ("libcurl", "libidn2"),
            ("libzip", "compression"),
            ("libtiff", "webp"),
            ("libtiff", "zstd"),
            ("libtiff", "lzma"),
            ("libtiff", "jbig"),
            ("libtiff", "lerc"),
        ] {
            assert!(
                bundle.global_dep_features[package].contains_key(feature),
                "缺少 {package} 的默认 feature {feature}"
            );
        }
        #[cfg(target_arch = "x86_64")]
        assert!(bundle.global_dep_features["libjpeg-turbo"].contains_key("simd"));
    }

    #[test]
    fn php_85_external_components_and_dependencies_declare_valid_definitions() {
        let resources = crate::package::Resources::discover(&dir())
            .unwrap()
            .unwrap();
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
                    .lines(name)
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
                    &package.recipe,
                    name,
                    Some("php"),
                    Some(series),
                    Some("8.5.13"),
                    Some(&record),
                    &host_ctx,
                    &platform,
                )
                .unwrap_or_else(|error| panic!("{name} {line} 声明失败：{error}"));
                assert_eq!(definition.modes, ["shared"], "{name} {line}");
                assert!(!definition.ini.is_empty(), "{name} {line} 缺少 ini");
            }
        }
    }

    #[test]
    fn frankenphp_closure_declares_valid_definitions() {
        let resources = crate::package::Resources::discover(&dir())
            .unwrap()
            .unwrap();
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
            &go_package.recipe,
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
            &xcaddy_package.recipe,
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

        let product_package = packages.product_by_id("frankenphp").unwrap();
        let product_record = source_record_json("1.14", "1.14.0", "", "");
        let product = package_declaration(
            &declarations,
            &defs,
            RecipeRole::Product,
            product_package,
            &product_package.recipe,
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
        assert!(product.toolchain.as_ref().unwrap().gxx.len() == 1);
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
        let resources = crate::package::Resources::discover(&dir())
            .unwrap()
            .unwrap();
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
            &product_package.recipe,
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
                "libprotobuf",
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
            ("libprotobuf", "libprotobuf", "24"),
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
            if package_name == "libprotobuf" {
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
            &rpcgen_package.recipe,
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
