//! LTO 策略与能力表。
//!
//! 选择（是否启用）来自 CLI / state / Product Bundle / Platform Bundle；
//! 具体参数配方来自 `packages/toolchain.toml` 的 `[compilers.<族>.lto]`。
//! 本模块只负责策略解析、配方查找和校验；注入和构建身份由 build.rs / marker.rs 消费。

use std::collections::BTreeMap;
use std::fs;
use std::path::Path;

use anyhow::{Context, Result, anyhow, bail};
use serde::{Deserialize, Serialize};

use crate::bundle::Bundle;
use crate::linker;
use crate::recipe::Target;
use crate::state::ProjectState;
use crate::toolchain::Facts;

pub const ALLOWED_FIELDS: &[&str] = &["enabled"];

/// recipe 顶层 `lto` 声明；省略等价于 `"on"`。
#[derive(Debug, Clone, Copy, Default, PartialEq, Eq, Serialize, Deserialize)]
pub enum RecipeLto {
    #[default]
    #[serde(rename = "on")]
    On,
    #[serde(rename = "off")]
    Off,
    #[serde(rename = "self")]
    SelfManaged,
}

impl RecipeLto {
    pub fn as_str(self) -> &'static str {
        match self {
            RecipeLto::On => "on",
            RecipeLto::Off => "off",
            RecipeLto::SelfManaged => "self",
        }
    }
}

/// state 顶层保存的单个作用域 LTO 策略。
#[derive(Debug, Clone, Default, PartialEq, Eq, Serialize, Deserialize)]
pub struct LtoPolicyState {
    #[serde(default)]
    pub enabled: bool,
}

/// state 顶层保存的两个独立 LTO 策略：产品 / 组件与构建环境（依赖）。
#[derive(Debug, Clone, Default, PartialEq, Eq, Serialize, Deserialize)]
pub struct LtoState {
    #[serde(default)]
    pub product: LtoPolicyState,
    #[serde(default)]
    pub build_environment: LtoPolicyState,
}

impl LtoState {
    pub fn from_enabled(product: bool, build_environment: bool) -> Self {
        Self {
            product: LtoPolicyState { enabled: product },
            build_environment: LtoPolicyState {
                enabled: build_environment,
            },
        }
    }
}

/// CLI 对两个作用域的显式覆盖。
#[derive(Debug, Clone, Copy, Default)]
pub struct Overrides {
    pub product: Option<bool>,
    pub build_environment: Option<bool>,
}

/// 开关来源，用于 plan 展示和错误提示。
#[derive(Debug, Clone, Copy, Default, PartialEq, Eq)]
pub enum Source {
    Cli,
    State,
    ProductBundle,
    PlatformBundle,
    #[default]
    Default,
}

impl Source {
    pub fn as_str(self) -> &'static str {
        match self {
            Source::Cli => "cli",
            Source::State => "state",
            Source::ProductBundle => "product_bundle",
            Source::PlatformBundle => "platform_bundle",
            Source::Default => "default",
        }
    }
}

/// 只表示是否启用以及来源；配方与编译器校验在 [`activate`] 完成。
#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub struct Policy {
    pub enabled: bool,
    pub source: Source,
    /// 平台默认因当前架构无适用配方而关闭时的说明。
    pub note: String,
}

/// `packages/toolchain.toml` 中一个编译器族的 LTO 配方。
#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub struct Recipe {
    pub compile: Vec<String>,
    pub link: Vec<String>,
    pub archive_tool: String,
    /// 可选的 ranlib 配套命令；空表示不注入 `RANLIB`。
    pub ranlib_tool: String,
    pub allowed_linkers: Vec<String>,
    /// 明确不支持的架构（如 Fedora 的 riscv64）；平台默认在该架构上自动关闭。
    pub excluded_arches: Vec<String>,
    /// recipe 声明 `lto = "self"` 时静态库能否 `--strip-debug`：上游自管 LTO 时
    /// phprt 不知道是否带 fat 参数，只有对象一定是 ELF 的族（gcc）才为 true。
    pub self_static_strip: bool,
}

/// 整个 `[compilers.*.lto]` 能力表。
#[derive(Debug, Clone, Default)]
pub struct Table {
    pub recipes: BTreeMap<String, Recipe>,
}

/// 本次构建实际生效的 LTO。
#[derive(Debug, Clone, Default)]
pub struct Effective {
    pub enabled: bool,
    /// recipe 声明 `lto = "self"`：phprt 不注入统一 flags / AR / RANLIB。
    pub self_managed: bool,
    pub source: Source,
    pub note: String,
    pub family: String,
    pub recipe: Option<Recipe>,
    pub compiler: Option<Facts>,
    /// 实际 LTO 插件的身份（文件名 + 内容摘要）；只在启用的族需要插件时填写。
    pub plugin: String,
    pub plugin_path: String,
}

impl Effective {
    pub fn disabled(source: Source) -> Self {
        Self {
            enabled: false,
            source,
            ..Self::default()
        }
    }

    /// dep 节点实际生效的 LTO：recipe 的 `lto = "off"` 只关闭本节点；
    /// `lto = "self"` 保留开启状态供 Strip 和身份使用，但不注入统一配方。
    pub fn for_dep(target: &Target, configured: &Effective) -> Effective {
        Self::for_node(target, configured)
    }

    /// product 节点实际生效的 LTO；`off` 的拒绝在 [`activate_product`] 校验。
    pub fn for_product(target: &Target, configured: &Effective) -> Effective {
        Self::for_node(target, configured)
    }

    /// 本节点静态库的 Strip 方式，见 `docs/design/CONTRACT.md` 的 `lto` 字段。
    pub fn static_strip(&self) -> crate::strip::StaticMode {
        use crate::strip::StaticMode;
        if !self.enabled {
            return StaticMode::Configured;
        }
        match &self.recipe {
            Some(recipe) if self.self_managed && !recipe.self_static_strip => StaticMode::Skip,
            _ => StaticMode::LtoKeep,
        }
    }

    fn for_node(target: &Target, configured: &Effective) -> Effective {
        match target.lto {
            Some(RecipeLto::Off) => Effective::disabled(configured.source),
            Some(RecipeLto::SelfManaged) if configured.enabled => {
                let mut effective = configured.clone();
                effective.self_managed = true;
                effective
            }
            _ => configured.clone(),
        }
    }

    pub fn identity_text(&self) -> String {
        if !self.enabled {
            return "lto=off\n".to_owned();
        }
        let recipe = self.recipe.as_ref().expect("启用 LTO 时一定有配方");
        let mut text = String::from("lto=on\n");
        if self.self_managed {
            text.push_str(&format!(
                "mode=self\nself_static_strip={}\n",
                recipe.self_static_strip
            ));
        }
        if let Some(facts) = &self.compiler {
            text.push_str(&format!(
                "compiler={} {} triple={}\n",
                facts.cc, facts.gcc, facts.triple
            ));
        }
        text.push_str(&format!(
            "compile={}\nlink={}\narchive_tool={}\n",
            recipe.compile.join(" "),
            recipe.link.join(" "),
            recipe.archive_tool
        ));
        if !recipe.ranlib_tool.is_empty() {
            text.push_str(&format!("ranlib_tool={}\n", recipe.ranlib_tool));
        }
        if !self.plugin.is_empty() {
            text.push_str(&format!("plugin={}\n", self.plugin));
        }
        for linker in &recipe.allowed_linkers {
            text.push_str(&format!("allowed_linker={linker}\n"));
        }
        text
    }

    /// 依赖 `build.json` 里的结构化 LTO 记录；参与 `build_id`。
    pub fn record_json(&self) -> serde_json::Value {
        if !self.enabled {
            return serde_json::json!({ "enabled": false });
        }
        let recipe = self.recipe.as_ref().expect("启用 LTO 时一定有配方");
        let mut value = serde_json::json!({
            "enabled": true,
            "mode": if self.self_managed { "self" } else { "on" },
            "family": self.family,
            "compile": recipe.compile,
            "link": recipe.link,
            "archive_tool": recipe.archive_tool,
            "allowed_linkers": recipe.allowed_linkers,
        });
        if let Some(facts) = &self.compiler {
            value["compiler"] = serde_json::Value::String(format!(
                "{} {} triple={}",
                facts.cc, facts.gcc, facts.triple
            ));
        }
        if !recipe.ranlib_tool.is_empty() {
            value["ranlib_tool"] = serde_json::Value::String(recipe.ranlib_tool.clone());
        }
        if !self.plugin.is_empty() {
            value["plugin"] = serde_json::Value::String(self.plugin.clone());
        }
        value
    }

    pub fn compile_flags(&self) -> Vec<&str> {
        self.recipe
            .as_ref()
            .map(|recipe| split_flags(&recipe.compile))
            .unwrap_or_default()
    }

    pub fn link_flags(&self) -> Vec<&str> {
        self.recipe
            .as_ref()
            .map(|recipe| split_flags(&recipe.link))
            .unwrap_or_default()
    }
}

fn split_flags(items: &[String]) -> Vec<&str> {
    items
        .iter()
        .flat_map(|item| item.split_whitespace())
        .collect()
}

impl Table {
    /// 读取并严格校验 `compilers` 段；其他段留给 Linker 解析器。
    pub fn load(path: &Path) -> Result<Self> {
        let text = match fs::read_to_string(path) {
            Ok(text) => text,
            Err(err) if err.kind() == std::io::ErrorKind::NotFound => {
                return Ok(Self::default());
            }
            Err(err) => return Err(err).with_context(|| format!("读不到 {}", path.display())),
        };
        let value: toml::Value = toml::from_str(&text)
            .with_context(|| format!("{} 不是合法的 toolchain 表", path.display()))?;
        Self::parse(&value, path)
    }

    fn parse(value: &toml::Value, path: &Path) -> Result<Self> {
        let table = value
            .as_table()
            .ok_or_else(|| anyhow!("{} 的顶层必须是表", path.display()))?;
        let Some(compilers) = table.get("compilers") else {
            return Ok(Self::default());
        };
        let compilers = compilers
            .as_table()
            .ok_or_else(|| anyhow!("{} 的 compilers 必须是表", path.display()))?;
        let mut recipes = BTreeMap::new();
        for (family, value) in compilers {
            if family.is_empty()
                || !family
                    .chars()
                    .all(|c| c.is_ascii_lowercase() || c.is_ascii_digit() || c == '-' || c == '_')
            {
                bail!("{} 的 compilers.{family} 名字不合法", path.display());
            }
            let family_table = value
                .as_table()
                .ok_or_else(|| anyhow!("{} 的 compilers.{family} 必须是表", path.display()))?;
            for key in family_table.keys() {
                if !matches!(
                    key.as_str(),
                    "cc" | "cxx" | "binutils" | "ar" | "ranlib" | "nm" | "strip" | "lto"
                ) {
                    bail!(
                        "{} 的 compilers.{family} 里未知字段 {key}（只允许 cc、cxx、binutils、ar、ranlib、nm、strip、lto）",
                        path.display()
                    );
                }
            }
            let Some(lto) = family_table.get("lto") else {
                continue;
            };
            recipes.insert(family.clone(), parse_recipe(lto, path, family)?);
        }
        Ok(Self { recipes })
    }

    pub fn recipe_for(&self, family: &str) -> Option<&Recipe> {
        self.recipes.get(family)
    }

    /// 当前架构是否存在至少一个可用配方（表为空时交给 activate 报缺配方）。
    pub fn supports_arch(&self, arch: &str) -> bool {
        self.recipes.is_empty()
            || self
                .recipes
                .values()
                .any(|recipe| !recipe.excluded_arches.iter().any(|item| item == arch))
    }

    pub fn choices(&self) -> String {
        if self.recipes.is_empty() {
            return "无".to_owned();
        }
        self.recipes.keys().cloned().collect::<Vec<_>>().join("、")
    }
}

fn parse_recipe(value: &toml::Value, path: &Path, family: &str) -> Result<Recipe> {
    let field = format!("compilers.{family}.lto");
    let table = value
        .as_table()
        .ok_or_else(|| anyhow!("{} 的 {field} 必须是表", path.display()))?;
    for key in table.keys() {
        if !matches!(
            key.as_str(),
            "compile"
                | "link"
                | "archive_tool"
                | "ranlib_tool"
                | "allowed_linkers"
                | "excluded_arches"
                | "self_static_strip"
        ) {
            bail!(
                "{} 的 {field} 里未知字段 {key}（只允许 compile、link、archive_tool、ranlib_tool、allowed_linkers、excluded_arches、self_static_strip）",
                path.display()
            );
        }
    }
    let string_array = |key: &str, required: bool| -> Result<Vec<String>> {
        let Some(value) = table.get(key) else {
            if required {
                bail!("{} 的 {field} 缺少 {key}", path.display());
            }
            return Ok(Vec::new());
        };
        let list = value
            .as_array()
            .ok_or_else(|| anyhow!("{} 的 {field}.{key} 必须是字符串数组", path.display()))?;
        let mut out = Vec::new();
        for item in list {
            let text = item
                .as_str()
                .ok_or_else(|| anyhow!("{} 的 {field}.{key} 里必须是字符串", path.display()))?;
            let text = text.trim();
            if text.is_empty() {
                bail!("{} 的 {field}.{key} 里有空值", path.display());
            }
            out.push(text.to_owned());
        }
        Ok(out)
    };
    let compile = string_array("compile", true)?;
    if compile.is_empty() {
        bail!("{} 的 {field}.compile 不能为空", path.display());
    }
    let link = string_array("link", false)?;
    let archive_tool = table
        .get("archive_tool")
        .ok_or_else(|| anyhow!("{} 的 {field} 缺少 archive_tool", path.display()))?
        .as_str()
        .ok_or_else(|| anyhow!("{} 的 {field}.archive_tool 必须是字符串", path.display()))?
        .trim()
        .to_owned();
    if archive_tool.is_empty() {
        bail!("{} 的 {field}.archive_tool 不能为空", path.display());
    }
    let ranlib_tool = match table.get("ranlib_tool") {
        Some(value) => value
            .as_str()
            .ok_or_else(|| anyhow!("{} 的 {field}.ranlib_tool 必须是字符串", path.display()))?
            .trim()
            .to_owned(),
        None => String::new(),
    };
    let allowed_linkers = string_array("allowed_linkers", true)?;
    let excluded_arches = string_array("excluded_arches", false)?;
    let self_static_strip = table
        .get("self_static_strip")
        .ok_or_else(|| anyhow!("{} 的 {field} 缺少 self_static_strip", path.display()))?
        .as_bool()
        .ok_or_else(|| {
            anyhow!(
                "{} 的 {field}.self_static_strip 必须是 bool",
                path.display()
            )
        })?;
    Ok(Recipe {
        compile,
        link,
        archive_tool,
        ranlib_tool,
        allowed_linkers,
        excluded_arches,
        self_static_strip,
    })
}

/// 解析两个作用域是否启用以及来源，规则与 Strip 的持久策略一致。
///
/// `product` 管 Product 及其组件 / 扩展，`build_environment` 管 Dep。
/// 已安装且 state 没有 `lto` 的旧实例两个作用域都按关闭处理；首次安装用 Bundle
/// 默认值。`--reset` 忽略旧 state；`--reinstall` 保留 state。
pub fn resolve(
    table: &Table,
    bundle: &Bundle,
    project: &ProjectState,
    cli: Overrides,
    reset: bool,
) -> (Policy, Policy) {
    let product = resolve_scope(
        table,
        ScopeState {
            enabled: project.lto.as_ref().map(|lto| lto.product.enabled),
            bundle_enabled: bundle.product_lto,
            bundle_origin: bundle.product_lto_origin.as_deref(),
        },
        project,
        cli.product,
        reset,
    );
    let build_environment = resolve_scope(
        table,
        ScopeState {
            enabled: project
                .lto
                .as_ref()
                .map(|lto| lto.build_environment.enabled),
            bundle_enabled: bundle.build_environment_lto,
            bundle_origin: bundle.build_environment_lto_origin.as_deref(),
        },
        project,
        cli.build_environment,
        reset,
    );
    (product, build_environment)
}

struct ScopeState<'a> {
    enabled: Option<bool>,
    bundle_enabled: bool,
    bundle_origin: Option<&'a str>,
}

fn resolve_scope(
    table: &Table,
    state: ScopeState<'_>,
    project: &ProjectState,
    cli: Option<bool>,
    reset: bool,
) -> Policy {
    let bundle_policy = || {
        (
            state.bundle_enabled,
            state
                .bundle_origin
                .map(bundle_source)
                .unwrap_or(Source::Default),
        )
    };
    let (base, source) = if reset {
        bundle_policy()
    } else if let Some(enabled) = state.enabled {
        (enabled, Source::State)
    } else if !project.installed_version.is_empty() {
        (false, Source::State)
    } else {
        bundle_policy()
    };
    let mut policy = match cli {
        Some(enabled) => Policy {
            enabled,
            source: Source::Cli,
            note: String::new(),
        },
        None => Policy {
            enabled: base,
            source,
            note: String::new(),
        },
    };
    // 当前架构没有任何可用配方时，平台/state 默认关闭并留下原因；
    // 显式 CLI 仍交给 activate 按所选编译器族报错。
    if policy.enabled && policy.source != Source::Cli {
        let arch = crate::toolchain::arch();
        if !table.supports_arch(&arch) {
            policy.enabled = false;
            policy.note = format!("当前架构 {arch} 没有适用的 LTO 配方");
        }
    }
    policy
}

fn bundle_source(origin: &str) -> Source {
    match origin {
        "product_bundle" => Source::ProductBundle,
        "platform_bundle" => Source::PlatformBundle,
        _ => Source::Default,
    }
}

/// 校验并激活产品作用域的 LTO：检查产品 recipe 的拒绝声明、配方、编译器族和 Linker。
pub fn activate_product(
    table: &Table,
    policy: &Policy,
    product: &Target,
    resolved_linker: &linker::Resolved,
    selected_compiler: Option<&crate::compiler::Selected>,
) -> Result<Effective> {
    if policy.enabled && product.lto == Some(RecipeLto::Off) {
        bail!("{} 声明不支持全局 LTO；本次请加 --no-lto", product.id());
    }
    let effective = activate(
        table,
        policy,
        product,
        resolved_linker,
        "--no-lto",
        selected_compiler,
    )?;
    Ok(Effective::for_product(product, &effective))
}

/// 校验并激活构建环境作用域（Dep）的 LTO；不受产品 recipe 的 LTO 拒绝约束。
pub fn activate_build_environment(
    table: &Table,
    policy: &Policy,
    product: &Target,
    resolved_linker: &linker::Resolved,
    selected_compiler: Option<&crate::compiler::Selected>,
) -> Result<Effective> {
    activate(
        table,
        policy,
        product,
        resolved_linker,
        "--no-lto-build-environment",
        selected_compiler,
    )
}

fn activate(
    table: &Table,
    policy: &Policy,
    product: &Target,
    resolved_linker: &linker::Resolved,
    disable_flag: &str,
    selected_compiler: Option<&crate::compiler::Selected>,
) -> Result<Effective> {
    if !policy.enabled {
        return Ok(Effective {
            note: policy.note.clone(),
            ..Effective::disabled(policy.source)
        });
    }
    let (family, compiler) = if let Some(selected) = selected_compiler {
        (selected.family.clone(), selected.facts())
    } else {
        crate::toolchain::family(product)
            .map_err(|err| anyhow!("{err}；本次不能启用 LTO，请加 {disable_flag}"))?
    };
    let Some(recipe) = table.recipe_for(&family) else {
        bail!(
            "编译器 {}（{}，族 {}）没有 LTO 配方（packages/toolchain.toml 的 [compilers.<族>.lto]；可用配方：{}）；\
             本次不能启用 LTO，请加 {disable_flag}",
            compiler.cc,
            compiler.gcc,
            family,
            table.choices()
        );
    };
    let arch = crate::toolchain::arch();
    if recipe.excluded_arches.iter().any(|item| item == &arch) {
        bail!(
            "LTO 配方 compilers.{family}.lto 不支持当前架构 {arch}；本次不能启用 LTO，请加 {disable_flag}"
        );
    }
    let allowed = &recipe.allowed_linkers;
    let candidates = linker_candidates(resolved_linker, disable_flag)?;
    if !candidates
        .iter()
        .any(|name| allowed.iter().any(|item| item == name))
    {
        bail!(
            "LTO 配方 compilers.{family}.lto 只允许 Linker {}，当前为 {}；\
             请改 --linker 或加 {disable_flag}",
            allowed.join(" / "),
            candidates.join(" -> ")
        );
    }
    let (plugin, plugin_path) = match family.as_str() {
        "gcc" => gcc_lto_plugin(&compiler.cc, disable_flag)?,
        // lld 自带 LTO 后端，不需要 LLVMgold.so；只用 bfd / 系统 Linker 时才探测插件。
        "clang" if candidates.iter().any(|name| name == "lld") => {
            clang_lto_smoke(&compiler.cc, &["-fuse-ld=lld"], disable_flag)?;
            ("lld".to_owned(), String::new())
        }
        "clang" => clang_lto_plugin(&compiler.cc, disable_flag)?,
        _ => (String::new(), String::new()),
    };
    Ok(Effective {
        enabled: true,
        self_managed: false,
        source: policy.source,
        note: String::new(),
        family,
        recipe: Some(recipe.clone()),
        compiler: Some(compiler),
        plugin,
        plugin_path,
    })
}

/// 找到 GCC 的 LTO 插件并用内容摘要作为缓存身份；路径本身不进身份。
fn gcc_lto_plugin(cc: &str, disable_flag: &str) -> Result<(String, String)> {
    let mut last = String::new();
    for arg in [
        "-print-file-name=liblto_plugin.so",
        "-print-prog-name=liblto_plugin.so",
    ] {
        let output = std::process::Command::new(cc)
            .arg(arg)
            .output()
            .with_context(|| format!("运行 {cc} {arg} 失败"))?;
        let path = String::from_utf8_lossy(&output.stdout).trim().to_owned();
        if output.status.success() && !path.is_empty() && std::path::Path::new(&path).is_file() {
            let bytes = fs::read(&path).with_context(|| format!("读不到 LTO 插件 {path}"))?;
            use sha2::Digest;
            let digest = sha2::Sha256::digest(&bytes);
            let hash: String = digest.iter().map(|byte| format!("{byte:02x}")).collect();
            let name = std::path::Path::new(&path)
                .file_name()
                .and_then(|name| name.to_str())
                .unwrap_or("liblto_plugin.so");
            return Ok((format!("{name}#{hash}"), path));
        }
        last = path;
    }
    bail!(
        "{cc} 找不到 LTO 插件 liblto_plugin.so（-print-file-name / -print-prog-name 返回 {last:?}）；\
         本次不能启用 LTO，请加 {disable_flag}"
    )
}

/// Clang 用 bfd / 系统 Linker 消费 bitcode 需要 LLVMgold.so：先找插件，再用一次
/// thin LTO 编译加链接确认 Linker 真能加载它；插件内容摘要进缓存身份。
fn clang_lto_plugin(cc: &str, disable_flag: &str) -> Result<(String, String)> {
    let output = std::process::Command::new(cc)
        .arg("-print-file-name=LLVMgold.so")
        .output()
        .with_context(|| format!("运行 {cc} -print-file-name=LLVMgold.so 失败"))?;
    let path = String::from_utf8_lossy(&output.stdout).trim().to_owned();
    if !output.status.success() || path.is_empty() || !std::path::Path::new(&path).is_file() {
        bail!(
            "{cc} 找不到 LTO 插件 LLVMgold.so（-print-file-name 返回 {path:?}）；\
             bfd 需要它才能链接 Clang 的 LTO 对象，请安装提供 LLVMgold.so 的包\
             （Fedora 为 llvm-libs，Debian 为 llvm），或加 {disable_flag}"
        );
    }
    clang_lto_smoke(cc, &[], disable_flag)?;
    let bytes = fs::read(&path).with_context(|| format!("读不到 LTO 插件 {path}"))?;
    use sha2::Digest;
    let digest = sha2::Sha256::digest(&bytes);
    let hash: String = digest.iter().map(|byte| format!("{byte:02x}")).collect();
    Ok((format!("LLVMgold.so#{hash}"), path))
}

/// 用 thin LTO 编译两个单元并链接，确认插件链路可用；失败时带上编译器输出。
fn clang_lto_smoke(cc: &str, extra: &[&str], disable_flag: &str) -> Result<()> {
    let dir = std::env::temp_dir().join(format!(
        "phprt-clang-lto-smoke-{}-{}",
        std::process::id(),
        std::time::SystemTime::now()
            .duration_since(std::time::UNIX_EPOCH)
            .map(|d| d.as_nanos())
            .unwrap_or(0)
    ));
    let _ = fs::remove_dir_all(&dir);
    fs::create_dir_all(&dir).with_context(|| format!("建不了 {}", dir.display()))?;
    let a = dir.join("a.c");
    let m = dir.join("m.c");
    fs::write(&a, "int phprt_lto_f(int x) { return x * 2; }\n")?;
    fs::write(
        &m,
        "int phprt_lto_f(int);\nint main(void) { return phprt_lto_f(0); }\n",
    )?;
    let out = dir.join("a.out");
    let result = std::process::Command::new(cc)
        .args(["-flto=thin", "-O1"])
        .args(extra)
        .arg(&a)
        .arg(&m)
        .arg("-o")
        .arg(&out)
        .output();
    let detail = match result {
        Ok(output) if output.status.success() && out.is_file() => None,
        Ok(output) => Some(String::from_utf8_lossy(&output.stderr).trim().to_owned()),
        Err(err) => Some(err.to_string()),
    };
    let _ = fs::remove_dir_all(&dir);
    if let Some(detail) = detail {
        bail!(
            "{cc} -flto=thin {} 的编译链接冒烟测试失败：{detail}；请改 --linker 或加 {disable_flag}",
            extra.join(" ")
        );
    }
    Ok(())
}

fn linker_candidates(resolved: &linker::Resolved, disable_flag: &str) -> Result<Vec<String>> {
    match resolved {
        linker::Resolved::System { .. } => Ok(vec!["system".to_owned()]),
        linker::Resolved::Named { name, .. } => Ok(vec![name.clone()]),
        linker::Resolved::Unavailable { request, .. } => {
            let names = request.chain_strings();
            bail!(
                "当前没有可用的 Linker（候选：{}），无法校验 LTO 组合；\
                 请安装或指定 --linker，或加 {disable_flag}",
                names.join(" -> ")
            )
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn parse(text: &str) -> Result<Table> {
        let value: toml::Value = toml::from_str(text).unwrap();
        Table::parse(&value, Path::new("toolchain.toml"))
    }

    #[test]
    fn parses_gcc_recipe_and_rejects_unknown_fields() {
        let table = parse(
            r#"
[compilers.gcc.lto]
compile = ["-flto=auto", "-ffat-lto-objects"]
link = []
archive_tool = "gcc-ar"
allowed_linkers = ["system", "bfd"]
self_static_strip = true
"#,
        )
        .unwrap();
        let recipe = table.recipe_for("gcc").unwrap();
        assert_eq!(recipe.compile, vec!["-flto=auto", "-ffat-lto-objects"]);
        assert!(recipe.link.is_empty());
        assert_eq!(recipe.archive_tool, "gcc-ar");
        assert_eq!(recipe.allowed_linkers, vec!["system", "bfd"]);
        assert!(recipe.self_static_strip);

        let err = parse(
            r#"
[compilers.gcc.lto]
compile = ["-flto"]
archive_tool = "gcc-ar"
allowed_linkers = ["bfd"]
"#,
        )
        .unwrap_err()
        .to_string();
        assert!(err.contains("缺少 self_static_strip"), "{err}");

        let err = parse(
            r#"
[compilers.gcc.lto]
compile = ["-flto"]
link = []
archive_tool = "gcc-ar"
allowed_linkers = ["bfd"]
self_static_strip = true
unknown = 1
"#,
        )
        .unwrap_err()
        .to_string();
        assert!(err.contains("未知字段 unknown"), "{err}");
    }

    #[test]
    fn static_strip_follows_lto_mode_and_family() {
        use crate::strip::StaticMode;
        let with = |self_managed: bool, self_static_strip: bool| Effective {
            enabled: true,
            self_managed,
            recipe: Some(Recipe {
                self_static_strip,
                ..Recipe::default()
            }),
            ..Effective::default()
        };
        assert_eq!(Effective::default().static_strip(), StaticMode::Configured);
        assert_eq!(with(false, false).static_strip(), StaticMode::LtoKeep);
        assert_eq!(with(true, true).static_strip(), StaticMode::LtoKeep);
        assert_eq!(with(true, false).static_strip(), StaticMode::Skip);
        assert!(
            with(true, false)
                .identity_text()
                .contains("self_static_strip=false")
        );
        assert!(
            !with(false, false)
                .identity_text()
                .contains("self_static_strip")
        );
    }

    #[test]
    fn policy_precedence_matches_strip_like_persistence() {
        let table = Table::default();
        let bundle = Bundle {
            build_environment_lto: true,
            build_environment_lto_origin: Some("platform_bundle".to_owned()),
            product_lto: true,
            product_lto_origin: Some("product_bundle".to_owned()),
            ..Bundle::default()
        };
        let mut project = ProjectState::default();
        let (product, build) = resolve(&table, &bundle, &project, Overrides::default(), false);
        assert!(product.enabled);
        assert_eq!(product.source, Source::ProductBundle);
        assert!(build.enabled);
        assert_eq!(build.source, Source::PlatformBundle);

        project.lto = Some(LtoState::from_enabled(false, true));
        let (product, build) = resolve(&table, &bundle, &project, Overrides::default(), false);
        assert!(!product.enabled);
        assert_eq!(product.source, Source::State);
        assert!(build.enabled);
        assert_eq!(build.source, Source::State);

        let cli = Overrides {
            product: Some(true),
            build_environment: Some(false),
        };
        let (product, build) = resolve(&table, &bundle, &project, cli, false);
        assert!(product.enabled);
        assert_eq!(product.source, Source::Cli);
        assert!(!build.enabled);
        assert_eq!(build.source, Source::Cli);

        // --reset 忽略旧 state，重新读取 Bundle。
        let (product, build) = resolve(&table, &bundle, &project, Overrides::default(), true);
        assert!(product.enabled && build.enabled);
        assert_eq!(product.source, Source::ProductBundle);
        assert_eq!(build.source, Source::PlatformBundle);

        // 产品覆盖只改 product 作用域，build_environment 仍沿用平台默认。
        let overridden = Bundle {
            product_lto: false,
            product_lto_origin: Some("product_bundle".to_owned()),
            ..bundle
        };
        let fresh = ProjectState::default();
        let (product, build) = resolve(&table, &overridden, &fresh, Overrides::default(), false);
        assert!(!product.enabled);
        assert_eq!(product.source, Source::ProductBundle);
        assert!(build.enabled);
        assert_eq!(build.source, Source::PlatformBundle);
    }

    #[test]
    fn dep_recipe_lto_modes_only_affect_that_node() {
        let configured = Effective {
            enabled: true,
            family: "gcc".into(),
            ..Effective::default()
        };
        let normal = Target {
            lto: None,
            ..Target::default()
        };
        assert!(Effective::for_dep(&normal, &configured).enabled);
        assert!(!Effective::for_dep(&normal, &configured).self_managed);
        let opted_out = Target {
            lto: Some(RecipeLto::Off),
            ..Target::default()
        };
        assert!(!Effective::for_dep(&opted_out, &configured).enabled);
        let self_managed = Target {
            lto: Some(RecipeLto::SelfManaged),
            ..Target::default()
        };
        let effective = Effective::for_dep(&self_managed, &configured);
        assert!(effective.enabled);
        assert!(effective.self_managed);
        let disabled = Effective::disabled(Source::Cli);
        let effective = Effective::for_dep(&self_managed, &disabled);
        assert!(!effective.enabled);
        assert!(!effective.self_managed);
    }

    #[test]
    fn record_json_is_structured_and_has_no_trailing_newline_text() {
        assert_eq!(
            Effective::default().record_json(),
            serde_json::json!({ "enabled": false })
        );
        let effective = Effective {
            enabled: true,
            family: "gcc".into(),
            recipe: Some(Recipe {
                compile: vec!["-flto=auto".into(), "-ffat-lto-objects".into()],
                link: vec![],
                archive_tool: "gcc-ar".into(),
                ranlib_tool: "gcc-ranlib".into(),
                allowed_linkers: vec!["system".into(), "bfd".into()],
                excluded_arches: vec!["riscv64".into()],
                self_static_strip: true,
            }),
            compiler: Some(Facts {
                cc: "gcc".into(),
                gcc: "15.3.1".into(),
                cxx: "g++".into(),
                gxx: "15.3.1".into(),
                triple: "x86_64-redhat-linux".into(),
                arch: "x86_64".into(),
            }),
            plugin: "liblto_plugin.so#abc".into(),
            ..Effective::default()
        };
        assert_eq!(
            effective.record_json(),
            serde_json::json!({
                "enabled": true,
                "mode": "on",
                "family": "gcc",
                "compiler": "gcc 15.3.1 triple=x86_64-redhat-linux",
                "compile": ["-flto=auto", "-ffat-lto-objects"],
                "link": [],
                "archive_tool": "gcc-ar",
                "ranlib_tool": "gcc-ranlib",
                "plugin": "liblto_plugin.so#abc",
                "allowed_linkers": ["system", "bfd"],
            })
        );
        let mut self_managed = effective.clone();
        self_managed.self_managed = true;
        let record = self_managed.record_json();
        assert_eq!(record["mode"], "self");
        assert_eq!(record["enabled"], true);
        assert!(self_managed.identity_text().contains("mode=self\n"));
    }

    #[test]
    fn old_installed_state_without_lto_is_off() {
        let table = Table::default();
        let bundle = Bundle {
            build_environment_lto: true,
            build_environment_lto_origin: Some("platform_bundle".to_owned()),
            product_lto: true,
            product_lto_origin: Some("product_bundle".to_owned()),
            ..Bundle::default()
        };
        let project = ProjectState {
            installed_version: "1.0".to_owned(),
            ..ProjectState::default()
        };
        let (product, build) = resolve(&table, &bundle, &project, Overrides::default(), false);
        assert!(!product.enabled && !build.enabled);
        assert_eq!(product.source, Source::State);
        assert_eq!(build.source, Source::State);
        let cli = Overrides {
            product: Some(true),
            ..Overrides::default()
        };
        let (product, build) = resolve(&table, &bundle, &project, cli, false);
        assert!(product.enabled);
        assert_eq!(product.source, Source::Cli);
        assert!(!build.enabled);
        assert_eq!(build.source, Source::State);
        let (product, build) = resolve(&table, &bundle, &project, Overrides::default(), true);
        assert!(product.enabled && build.enabled);
        assert_eq!(product.source, Source::ProductBundle);
        assert_eq!(build.source, Source::PlatformBundle);
    }
}
