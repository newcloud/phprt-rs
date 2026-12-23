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

/// state 顶层保存的有效 LTO 策略。
#[derive(Debug, Clone, Default, PartialEq, Eq, Serialize, Deserialize)]
pub struct LtoState {
    #[serde(default)]
    pub enabled: bool,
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

    pub fn identity_text(&self) -> String {
        if !self.enabled {
            return "lto=off\n".to_owned();
        }
        let recipe = self.recipe.as_ref().expect("启用 LTO 时一定有配方");
        let mut text = String::from("lto=on\n");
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
                if key != "lto" {
                    bail!(
                        "{} 的 compilers.{family} 里未知字段 {key}（当前只允许 lto）",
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
        ) {
            bail!(
                "{} 的 {field} 里未知字段 {key}（只允许 compile、link、archive_tool、ranlib_tool、allowed_linkers、excluded_arches）",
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
    Ok(Recipe {
        compile,
        link,
        archive_tool,
        ranlib_tool,
        allowed_linkers,
        excluded_arches,
    })
}

/// 解析是否启用以及来源，规则与 Strip 的持久策略一致。
///
/// 已安装且 state 没有 `lto` 的旧实例按关闭处理；首次安装用 Bundle 默认值。
/// `--reset` 忽略旧 state；`--reinstall` 保留 state。
pub fn resolve(
    table: &Table,
    bundle: &Bundle,
    project: &ProjectState,
    cli: Option<bool>,
    reset: bool,
) -> Policy {
    let (base, source) = if reset {
        match bundle.lto {
            Some(enabled) => (
                enabled,
                bundle
                    .lto_origin
                    .as_deref()
                    .map(bundle_source)
                    .unwrap_or(Source::Default),
            ),
            None => (false, Source::Default),
        }
    } else if let Some(state) = &project.lto {
        (state.enabled, Source::State)
    } else if !project.installed_version.is_empty() {
        (false, Source::State)
    } else {
        match bundle.lto {
            Some(enabled) => (
                enabled,
                bundle
                    .lto_origin
                    .as_deref()
                    .map(bundle_source)
                    .unwrap_or(Source::Default),
            ),
            None => (false, Source::Default),
        }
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
    // 显式 --lto 仍交给 activate 按所选编译器族报错。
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

/// 校验并激活 LTO：需要配方、可用的编译器族和允许的 Linker。
pub fn activate(
    table: &Table,
    policy: &Policy,
    product: &Target,
    resolved_linker: &linker::Resolved,
) -> Result<Effective> {
    if !policy.enabled {
        return Ok(Effective {
            note: policy.note.clone(),
            ..Effective::disabled(policy.source)
        });
    }
    if product
        .toolchain
        .as_ref()
        .and_then(|toolchain| toolchain.lto)
        == Some(false)
    {
        bail!("{} 声明不支持全局 LTO；本次请加 --no-lto", product.id());
    }
    let (family, compiler) = crate::toolchain::family(product)?;
    let Some(recipe) = table.recipe_for(&family) else {
        bail!(
            "编译器 {}（{}，族 {}）没有 LTO 配方（packages/toolchain.toml 的 [compilers.<族>.lto]；可用配方：{}）；\
             本次不能启用 LTO，请加 --no-lto",
            compiler.cc,
            compiler.gcc,
            family,
            table.choices()
        );
    };
    let arch = crate::toolchain::arch();
    if recipe.excluded_arches.iter().any(|item| item == &arch) {
        bail!(
            "LTO 配方 compilers.{family}.lto 不支持当前架构 {arch}；本次不能启用 LTO，请加 --no-lto"
        );
    }
    let allowed = &recipe.allowed_linkers;
    let candidates = linker_candidates(resolved_linker)?;
    if !candidates
        .iter()
        .any(|name| allowed.iter().any(|item| item == name))
    {
        bail!(
            "LTO 配方 compilers.{family}.lto 只允许 Linker {}，当前为 {}；\
             请改 --linker 或加 --no-lto",
            allowed.join(" / "),
            candidates.join(" -> ")
        );
    }
    let (plugin, plugin_path) = if family == "gcc" {
        gcc_lto_plugin(&compiler.cc)?
    } else {
        (String::new(), String::new())
    };
    Ok(Effective {
        enabled: true,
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
fn gcc_lto_plugin(cc: &str) -> Result<(String, String)> {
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
         本次不能启用 LTO，请加 --no-lto"
    )
}

fn linker_candidates(resolved: &linker::Resolved) -> Result<Vec<String>> {
    match resolved {
        linker::Resolved::System { .. } => Ok(vec!["system".to_owned()]),
        linker::Resolved::Named { name, .. } => Ok(vec![name.clone()]),
        linker::Resolved::Unavailable { request, .. } => {
            let names = request.chain_strings();
            bail!(
                "当前没有可用的 Linker（候选：{}），无法校验 LTO 组合；\
                 请安装或指定 --linker，或加 --no-lto",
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
"#,
        )
        .unwrap();
        let recipe = table.recipe_for("gcc").unwrap();
        assert_eq!(recipe.compile, vec!["-flto=auto", "-ffat-lto-objects"]);
        assert!(recipe.link.is_empty());
        assert_eq!(recipe.archive_tool, "gcc-ar");
        assert_eq!(recipe.allowed_linkers, vec!["system", "bfd"]);

        let err = parse(
            r#"
[compilers.gcc.lto]
compile = ["-flto"]
link = []
archive_tool = "gcc-ar"
allowed_linkers = ["bfd"]
unknown = 1
"#,
        )
        .unwrap_err()
        .to_string();
        assert!(err.contains("未知字段 unknown"), "{err}");
    }

    #[test]
    fn policy_precedence_matches_strip_like_persistence() {
        let table = Table::default();
        let mut bundle = Bundle {
            lto: Some(true),
            lto_origin: Some("platform_bundle".to_owned()),
            ..Bundle::default()
        };
        let mut project = ProjectState::default();
        let policy = resolve(&table, &bundle, &project, None, false);
        assert!(policy.enabled);
        assert_eq!(policy.source, Source::PlatformBundle);

        project.lto = Some(LtoState { enabled: false });
        let policy = resolve(&table, &bundle, &project, None, false);
        assert!(!policy.enabled);
        assert_eq!(policy.source, Source::State);

        let policy = resolve(&table, &bundle, &project, Some(true), true);
        assert!(policy.enabled);
        assert_eq!(policy.source, Source::Cli);
        let policy = resolve(&table, &bundle, &project, None, true);
        assert!(policy.enabled);
        assert_eq!(policy.source, Source::PlatformBundle);
        bundle.lto = Some(false);
        let policy = resolve(&table, &bundle, &project, None, false);
        assert!(!policy.enabled);
        assert_eq!(policy.source, Source::State);
    }

    #[test]
    fn old_installed_state_without_lto_is_off() {
        let table = Table::default();
        let bundle = Bundle {
            lto: Some(true),
            lto_origin: Some("platform_bundle".to_owned()),
            ..Bundle::default()
        };
        let project = ProjectState {
            installed_version: "1.0".to_owned(),
            ..ProjectState::default()
        };
        let policy = resolve(&table, &bundle, &project, None, false);
        assert!(!policy.enabled);
        assert_eq!(policy.source, Source::State);
        let policy = resolve(&table, &bundle, &project, Some(true), false);
        assert!(policy.enabled);
        assert_eq!(policy.source, Source::Cli);
        let policy = resolve(&table, &bundle, &project, None, true);
        assert!(policy.enabled);
        assert_eq!(policy.source, Source::PlatformBundle);
    }
}
