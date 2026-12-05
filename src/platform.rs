//! 统一的平台事实与平台条件匹配。
//!
//! - 编译目标常量来自根 `build.rs` 生成的 `OUT_DIR/phprt_target.rs`；
//! - 发行版事实来自 `/etc/os-release`（镜像 rootfs 读同名文件）；
//! - bundle、recipe、bind、plan、audit 都通过 [`PlatformContext`] 匹配条件，
//!   各模块不自行读取发行版文件；
//! - 平台诊断（第 13 节的三种模板）统一在这里构造。

use std::fs;
use std::path::Path;
use std::str::FromStr;

use anyhow::{Context, Result, bail};
use cargo_platform::{Cfg, CfgExpr, Ident, Platform};

include!(concat!(env!("OUT_DIR"), "/phprt_target.rs"));

/// Recipe 作用域允许的 cfg 键：只描述上游软件的原生目标，不含发行版。
const RECIPE_KEYS: &[&str] = &[
    "target_arch",
    "target_os",
    "target_family",
    "target_pointer_width",
    "target_endian",
    "unix",
    "windows",
];

/// Bundle `[target...]` 作用域允许的 cfg 键：Target 键加发行版键。
const BUNDLE_KEYS: &[&str] = &[
    "target_arch",
    "target_os",
    "target_family",
    "target_pointer_width",
    "target_endian",
    "unix",
    "windows",
    "distro",
    "distro_version",
    "distro_like",
];

/// 平台条件的作用域：决定表达式里允许出现哪些 cfg 键。
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Scope {
    /// Recipe 的 `PLATFORM` / `LINES.<line>.platform` / `requires.platform`。
    Recipe,
    /// Bundle 的 `[target...]` 表。
    Bundle,
}

impl Scope {
    pub fn allowed_keys(self) -> &'static [&'static str] {
        match self {
            Scope::Recipe => RECIPE_KEYS,
            Scope::Bundle => BUNDLE_KEYS,
        }
    }
}

/// 一条平台声明的来源，用于第 13 节诊断。
#[derive(Debug, Clone)]
pub struct PlatformDecl {
    /// 来源文件，如 `recipes/components/swoole.star`。
    pub source: String,
    /// 声明字段，如 `PLATFORM`、`LINES.1.0.platform`、`requires.platform`、`target`。
    pub field: String,
    /// Bundle 的 target 表名，如 `[target.'cfg(distro = "fedora")']`；Recipe 声明为空。
    pub table: String,
    /// 表达式原文。
    pub expr: String,
}

impl PlatformDecl {
    pub fn new(
        source: impl Into<String>,
        field: impl Into<String>,
        expr: impl Into<String>,
    ) -> Self {
        Self {
            source: source.into(),
            field: field.into(),
            table: String::new(),
            expr: expr.into(),
        }
    }

    /// Bundle target 表用：补上表名，诊断的「来源」会带上它。
    pub fn table(mut self, table: impl Into<String>) -> Self {
        self.table = table.into();
        self
    }

    fn head(&self) -> String {
        if self.table.is_empty() {
            self.source.clone()
        } else {
            format!("{} {}", self.source, self.table)
        }
    }
}

/// phprt 编译时的目标：triple 加白名单内的 cfg 项。
///
/// 只承诺 phprt 当前原生执行平台的 CPU / OS 标识，不承诺最终产物的完整 ABI。
#[derive(Debug, Clone)]
pub struct TargetPlatform {
    /// phprt 编译时的 target triple；第一版只支持原生构建。
    pub triple: String,
    /// 只包含本方案白名单允许暴露的 cfg 项。
    pub cfgs: Vec<Cfg>,
}

impl TargetPlatform {
    /// 从 `build.rs` 生成的常量构造当前原生平台。
    pub fn native() -> Self {
        let mut cfgs = Vec::new();
        for (key, value) in TARGET_CFGS {
            let ident = Ident {
                name: (*key).to_owned(),
                raw: false,
            };
            cfgs.push(match value {
                Some(value) => Cfg::KeyPair(ident, (*value).to_owned()),
                None => Cfg::Name(ident),
            });
        }
        Self {
            triple: TARGET_TRIPLE.to_owned(),
            cfgs,
        }
    }

    fn value_of(&self, key: &str) -> Option<&str> {
        self.cfgs.iter().find_map(|cfg| match cfg {
            Cfg::KeyPair(name, value) if name.name == key => Some(value.as_str()),
            _ => None,
        })
    }

    /// 诊断里的「当前平台」摘要：`target_os=linux，target_arch=x86_64`。
    fn summary(&self) -> String {
        let mut parts = Vec::new();
        for key in ["target_os", "target_arch"] {
            if let Some(value) = self.value_of(key) {
                parts.push(format!("{key}={value}"));
            }
        }
        if parts.is_empty() {
            return self
                .cfgs
                .iter()
                .map(Cfg::to_string)
                .collect::<Vec<_>>()
                .join("，");
        }
        parts.join("，")
    }
}

/// 当前 phprt 进程所在 rootfs 的发行版事实。
#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub struct OsEnvironment {
    /// `ID`，小写，如 `fedora`、`debian`。
    pub id: Option<String>,
    /// `VERSION_ID` 原字符串，如 `43`、`12`。
    pub version_id: Option<String>,
    /// `ID_LIKE` 按空白拆分的小写 token，如 `rhel`、`debian`。
    pub id_like: Vec<String>,
    /// `NAME`；只用于 host_commands 的人类可读标签，不参与 cfg 匹配。
    pub name: Option<String>,
    /// `PRETTY_NAME`；同上。
    pub pretty_name: Option<String>,
}

impl From<OsRelease> for OsEnvironment {
    fn from(release: OsRelease) -> Self {
        Self {
            id: release.id,
            version_id: release.version_id,
            id_like: release.id_like,
            name: release.name,
            pretty_name: release.pretty_name,
        }
    }
}

impl OsEnvironment {
    /// 诊断里的「发行版」摘要：`ID=debian VERSION_ID=13 ID_LIKE=debian`。
    fn summary(&self) -> String {
        let mut parts = Vec::new();
        if let Some(id) = self.id.as_deref().filter(|value| !value.is_empty()) {
            parts.push(format!("ID={id}"));
        }
        if let Some(value) = self.version_id.as_deref().filter(|value| !value.is_empty()) {
            parts.push(format!("VERSION_ID={value}"));
        }
        if !self.id_like.is_empty() {
            parts.push(format!("ID_LIKE={}", self.id_like.join(" ")));
        }
        if parts.is_empty() {
            return "未知".to_owned();
        }
        parts.join(" ")
    }
}

/// 从指定 os-release 文本解析出的原始发行版事实。
#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub struct OsRelease {
    pub id: Option<String>,
    pub version_id: Option<String>,
    pub id_like: Vec<String>,
    /// `NAME` 显示字段，不参与 cfg 匹配。
    pub name: Option<String>,
    /// `PRETTY_NAME` 显示字段，不参与 cfg 匹配。
    pub pretty_name: Option<String>,
}

impl OsRelease {
    /// 纯解析：`ID` 小写，`ID_LIKE` 拆成小写 token，`VERSION_ID` 保留原字符串。
    pub fn parse(text: &str) -> Self {
        let fields = parse_fields(text);
        let id = fields
            .get("ID")
            .map(|value| value.trim().to_lowercase())
            .filter(|value| !value.is_empty());
        let version_id = fields
            .get("VERSION_ID")
            .map(|value| value.trim().to_owned())
            .filter(|value| !value.is_empty());
        let id_like = fields
            .get("ID_LIKE")
            .map(|value| {
                value
                    .split_whitespace()
                    .map(|token| token.to_lowercase())
                    .filter(|token| !token.is_empty())
                    .collect::<Vec<_>>()
            })
            .unwrap_or_default();
        Self {
            id,
            version_id,
            id_like,
            name: fields
                .get("NAME")
                .cloned()
                .filter(|value| !value.is_empty()),
            pretty_name: fields
                .get("PRETTY_NAME")
                .cloned()
                .filter(|value| !value.is_empty()),
        }
    }

    /// 读当前进程的 `/etc/os-release`，不存在时回退 `/usr/lib/os-release`。
    ///
    /// 两个文件都不存在返回 `Ok(None)`；其他读取错误向上传递，不降级为空环境。
    pub fn read_current() -> Result<Option<Self>> {
        read_release(
            Path::new("/etc/os-release"),
            Path::new("/usr/lib/os-release"),
        )
    }

    /// 读指定 rootfs 里的 os-release；文件都不存在返回 `Ok(None)`。
    pub fn read_rootfs(rootfs: &Path) -> Result<Option<Self>> {
        read_release(
            &rootfs.join("etc/os-release"),
            &rootfs.join("usr/lib/os-release"),
        )
    }
}

fn read_release(primary: &Path, fallback: &Path) -> Result<Option<OsRelease>> {
    match fs::read_to_string(primary) {
        Ok(text) => Ok(Some(OsRelease::parse(&text))),
        Err(err) if err.kind() == std::io::ErrorKind::NotFound => {
            match fs::read_to_string(fallback) {
                Ok(text) => Ok(Some(OsRelease::parse(&text))),
                Err(err) if err.kind() == std::io::ErrorKind::NotFound => Ok(None),
                Err(err) => Err(err).with_context(|| format!("读不到 {}", fallback.display())),
            }
        }
        Err(err) => Err(err).with_context(|| format!("读不到 {}", primary.display())),
    }
}

fn parse_fields(text: &str) -> std::collections::BTreeMap<String, String> {
    let mut out = std::collections::BTreeMap::new();
    for line in text.lines() {
        let line = line.trim();
        if line.is_empty() || line.starts_with('#') {
            continue;
        }
        let Some((key, value)) = line.split_once('=') else {
            continue;
        };
        let value = value.trim();
        let value = value
            .strip_prefix('"')
            .and_then(|value| value.strip_suffix('"'))
            .or_else(|| {
                value
                    .strip_prefix('\'')
                    .and_then(|value| value.strip_suffix('\''))
            })
            .unwrap_or(value);
        out.insert(key.trim().to_owned(), value.to_owned());
    }
    out
}

/// 当前实际执行环境的平台事实；Bundle / Recipe / Feature 共用同一份。
#[derive(Debug, Clone)]
pub struct PlatformContext {
    pub target: TargetPlatform,
    pub os: OsEnvironment,
}

impl Default for PlatformContext {
    /// 测试和静态构造用：当前编译目标 + 空发行版事实。
    fn default() -> Self {
        Self {
            target: TargetPlatform::native(),
            os: OsEnvironment::default(),
        }
    }
}

impl PlatformContext {
    /// 在真正执行 phprt 的进程里创建：编译目标 + 当前进程的发行版事实。
    pub fn current() -> Result<Self> {
        let release = OsRelease::read_current()?;
        Ok(Self {
            target: TargetPlatform::native(),
            os: release.map(OsEnvironment::from).unwrap_or_default(),
        })
    }

    pub fn new(target: TargetPlatform, os: OsEnvironment) -> Self {
        Self { target, os }
    }

    /// 解析并校验一条平台表达式。
    ///
    /// 语法错误或 cfg key 越界都用第 13 节模板报错；白名单递归检查整个
    /// `CfgExpr`，不允许通过 `not()` / `any()` / `all()` 绕过。
    pub fn parse(&self, decl: &PlatformDecl, scope: Scope) -> Result<Platform> {
        let platform = Platform::from_str(&decl.expr).map_err(|err| {
            anyhow::anyhow!(expr_error(decl, &format!("表达式语法错误：{err}"), scope))
        })?;
        if let Platform::Cfg(expr) = &platform
            && let Some(key) = first_bad_key(expr, scope)
        {
            bail!(expr_error(decl, &format!("未知 cfg key `{key}`"), scope));
        }
        Ok(platform)
    }

    /// 当前平台是否命中该表达式。
    ///
    /// 表达式引用 `distro` 时必须有有效 `ID`，否则按模板二报错；
    /// `distro_version` / `distro_like` 缺失按普通 cfg 项不存在处理。
    pub fn matches(&self, platform: &Platform, decl: &PlatformDecl) -> Result<bool> {
        if let Platform::Cfg(expr) = platform
            && let Some(fragment) = distro_fragment(expr)
            && self.os.id.as_deref().is_none_or(|id| id.is_empty())
        {
            bail!(missing_distro_id(&fragment, decl, self));
        }
        Ok(platform.matches(&self.target.triple, &self.current_cfgs()))
    }

    /// 解析 + 匹配一条平台声明，返回当前平台是否命中。
    pub fn eval(&self, decl: &PlatformDecl, scope: Scope) -> Result<bool> {
        let platform = self.parse(decl, scope)?;
        self.matches(&platform, decl)
    }

    /// 当前平台参与匹配的全部 cfg 项：编译目标白名单项 + 发行版项。
    fn current_cfgs(&self) -> Vec<Cfg> {
        let mut cfgs = self.target.cfgs.clone();
        if let Some(id) = self.os.id.as_deref().filter(|value| !value.is_empty()) {
            cfgs.push(key_pair("distro", id));
        }
        if let Some(value) = self
            .os
            .version_id
            .as_deref()
            .filter(|value| !value.is_empty())
        {
            cfgs.push(key_pair("distro_version", value));
        }
        for token in &self.os.id_like {
            cfgs.push(key_pair("distro_like", token));
        }
        cfgs
    }
}

fn key_pair(key: &str, value: &str) -> Cfg {
    Cfg::KeyPair(
        Ident {
            name: key.to_owned(),
            raw: false,
        },
        value.to_owned(),
    )
}

/// 递归找第一个越界 cfg key；`not` / `any` / `all` 内部同样检查。
fn first_bad_key(expr: &CfgExpr, scope: Scope) -> Option<String> {
    match expr {
        CfgExpr::Not(inner) => first_bad_key(inner, scope),
        CfgExpr::All(list) | CfgExpr::Any(list) => {
            list.iter().find_map(|inner| first_bad_key(inner, scope))
        }
        CfgExpr::Value(cfg) => {
            let name = match cfg {
                Cfg::Name(ident) => &ident.name,
                Cfg::KeyPair(ident, _) => &ident.name,
            };
            (!scope.allowed_keys().contains(&name.as_str())).then(|| name.clone())
        }
        CfgExpr::True | CfgExpr::False => None,
    }
}

/// 表达式里出现的 `distro = "..."` 片段；任意嵌套位置都找。
fn distro_fragment(expr: &CfgExpr) -> Option<String> {
    match expr {
        CfgExpr::Not(inner) => distro_fragment(inner),
        CfgExpr::All(list) | CfgExpr::Any(list) => list.iter().find_map(distro_fragment),
        CfgExpr::Value(Cfg::KeyPair(ident, value)) if ident.name == "distro" => {
            Some(format!("distro = \"{value}\""))
        }
        _ => None,
    }
}

/// 第 13 节模板一：平台条件为 false。
pub fn platform_false(target: &str, decl: &PlatformDecl, ctx: &PlatformContext) -> String {
    format!(
        "{target} 不支持当前平台：\n  \
         声明：{} = `{}`\n  \
         当前平台：{}（{}）\n  \
         发行版：{}\n  \
         来源：{}",
        decl.field,
        decl.expr,
        ctx.target.triple,
        ctx.target.summary(),
        ctx.os.summary(),
        decl.head()
    )
}

/// 第 13 节模板二：条件引用发行版身份但当前环境没有 `ID`。
pub fn missing_distro_id(fragment: &str, decl: &PlatformDecl, ctx: &PlatformContext) -> String {
    format!(
        "无法识别当前发行版：`/etc/os-release`（或 `/usr/lib/os-release`）缺失有效 `ID`。\n  \
         无法判断平台条件：`{fragment}`\n  \
         已检查：/etc/os-release、/usr/lib/os-release\n  \
         当前 Target：{}\n  \
         来源：{}",
        ctx.target.triple,
        decl.head()
    )
}

/// 第 13 节模板三：表达式语法错误或 cfg key 不在当前作用域白名单。
pub fn expr_error(decl: &PlatformDecl, reason: &str, scope: Scope) -> String {
    format!(
        "{}: {} 平台表达式不合法：{}\n  表达式：`{}`\n  当前作用域允许：{}",
        decl.head(),
        decl.field,
        reason,
        decl.expr,
        scope.allowed_keys().join("、")
    )
}

#[cfg(test)]
mod tests {
    use super::*;

    fn ctx_with(os: OsEnvironment) -> PlatformContext {
        PlatformContext::new(TargetPlatform::native(), os)
    }

    fn linux_os() -> OsEnvironment {
        OsEnvironment {
            id: Some("debian".to_owned()),
            version_id: Some("13".to_owned()),
            id_like: vec!["debian".to_owned()],
            name: Some("Debian GNU/Linux".to_owned()),
            pretty_name: Some("Debian GNU/Linux 13".to_owned()),
        }
    }

    fn eval(ctx: &PlatformContext, expr: &str, scope: Scope) -> Result<bool> {
        let decl = PlatformDecl::new("recipes/demo.star", "PLATFORM", expr);
        ctx.eval(&decl, scope)
    }

    #[test]
    fn build_script_only_exports_whitelisted_cfgs() {
        let target = TargetPlatform::native();
        assert_eq!(target.triple, TARGET_TRIPLE);
        assert!(!target.triple.is_empty());

        // 每个生成的键值 cfg 都进了 TargetPlatform。
        for (key, value) in TARGET_CFGS.iter().copied() {
            let found = target.cfgs.iter().any(|cfg| match (cfg, value) {
                (Cfg::KeyPair(name, cfg_value), Some(wanted)) => {
                    name.name == key && cfg_value == wanted
                }
                (Cfg::Name(name), None) => name.name == key,
                _ => false,
            });
            assert!(found, "缺少生成的 cfg {key}={value:?}");
        }

        // name cfg：unix / windows 按生成结果存在。
        let has_name = |key: &str| {
            target
                .cfgs
                .iter()
                .any(|cfg| matches!(cfg, Cfg::Name(name) if name.name == key))
        };
        if TARGET_CFGS
            .iter()
            .any(|(key, value)| *key == "unix" && value.is_none())
        {
            assert!(has_name("unix"));
        }
        if TARGET_CFGS
            .iter()
            .any(|(key, value)| *key == "windows" && value.is_none())
        {
            assert!(has_name("windows"));
        }

        // 白名单之外的键不导出。
        for banned in ["target_env", "target_vendor", "target_feature", "test"] {
            assert!(!target.cfgs.iter().any(|cfg| match cfg {
                Cfg::KeyPair(name, _) => name.name == banned,
                Cfg::Name(name) => name.name == banned,
            }));
        }
    }

    #[test]
    fn build_script_does_not_read_os_release() {
        let source = std::fs::read_to_string(
            std::path::Path::new(env!("CARGO_MANIFEST_DIR")).join("build.rs"),
        )
        .unwrap();
        assert!(!source.contains("os-release"), "build.rs 不读发行版文件");
        assert!(source.contains("CARGO_CFG_TARGET_ARCH"));
    }

    #[test]
    fn triple_and_target_cfg_match() {
        let ctx = ctx_with(linux_os());
        assert!(eval(&ctx, &ctx.target.triple, Scope::Recipe).unwrap());
        assert!(eval(&ctx, "cfg(target_os = \"linux\")", Scope::Recipe).unwrap());
        assert!(!eval(&ctx, "cfg(target_os = \"macos\")", Scope::Recipe).unwrap());
        assert!(eval(&ctx, "cfg(unix)", Scope::Recipe).unwrap());
        assert!(
            eval(
                &ctx,
                "cfg(all(target_os = \"linux\", target_arch = \"x86_64\"))",
                Scope::Recipe
            )
            .unwrap()
        );
        assert!(
            eval(
                &ctx,
                "cfg(any(target_os = \"macos\", target_os = \"linux\"))",
                Scope::Recipe
            )
            .unwrap()
        );
        assert!(!eval(&ctx, "cfg(not(target_os = \"linux\"))", Scope::Recipe).unwrap());
        // 精确 triple 只和编译 triple 相等。
        assert!(!eval(&ctx, "aarch64-unknown-linux-gnu", Scope::Recipe).unwrap());
    }

    #[test]
    fn distro_keys_match_by_id_and_tokens() {
        let ctx = ctx_with(linux_os());
        assert!(eval(&ctx, "cfg(distro = \"debian\")", Scope::Bundle).unwrap());
        assert!(!eval(&ctx, "cfg(distro = \"fedora\")", Scope::Bundle).unwrap());
        assert!(eval(&ctx, "cfg(distro_version = \"13\")", Scope::Bundle).unwrap());
        assert!(eval(&ctx, "cfg(distro_like = \"debian\")", Scope::Bundle).unwrap());
        // ID_LIKE 只按 token 匹配，不做字符串包含。
        assert!(!eval(&ctx, "cfg(distro_like = \"de\")", Scope::Bundle).unwrap());
        // ID 不混进 ID_LIKE。
        let mut os = linux_os();
        os.id_like.clear();
        let ctx = ctx_with(os);
        assert!(!eval(&ctx, "cfg(distro_like = \"debian\")", Scope::Bundle).unwrap());
        assert!(eval(&ctx, "cfg(distro = \"debian\")", Scope::Bundle).unwrap());
    }

    #[test]
    fn missing_optional_os_fields_are_plain_cfg_false() {
        let ctx = ctx_with(OsEnvironment::default());
        // 没有 distro 引用时不报错，纯 Target 条件照常工作。
        assert!(eval(&ctx, "cfg(target_os = \"linux\")", Scope::Recipe).unwrap());
        // 可选字段缺失按 cfg 项不存在处理，外层 not 正常取反。
        assert!(!eval(&ctx, "cfg(distro_version = \"13\")", Scope::Bundle).unwrap());
        assert!(eval(&ctx, "cfg(not(distro_version = \"13\"))", Scope::Bundle).unwrap());
        assert!(eval(&ctx, "cfg(not(distro_like = \"rhel\"))", Scope::Bundle).unwrap());
    }

    #[test]
    fn distro_without_id_is_an_error_at_any_position() {
        let ctx = ctx_with(OsEnvironment::default());
        for expr in [
            "cfg(distro = \"fedora\")",
            "cfg(not(distro = \"fedora\"))",
            "cfg(any(distro = \"fedora\", target_os = \"linux\"))",
            "cfg(all(target_os = \"linux\", distro = \"fedora\"))",
        ] {
            let err = eval(&ctx, expr, Scope::Bundle).unwrap_err().to_string();
            assert!(err.contains("无法识别当前发行版"), "{expr}: {err}");
            assert!(
                err.contains(&format!("`{expr}`")) || err.contains("distro = \"fedora\""),
                "{expr}: {err}"
            );
            assert!(
                err.contains(&format!("当前 Target：{}", ctx.target.triple)),
                "{expr}: {err}"
            );
        }
    }

    #[test]
    fn scope_whitelist_is_recursive() {
        let ctx = ctx_with(linux_os());
        // Recipe 作用域不允许 distro。
        let err = eval(&ctx, "cfg(distro = \"debian\")", Scope::Recipe)
            .unwrap_err()
            .to_string();
        assert!(err.contains("未知 cfg key `distro`"), "{err}");
        assert!(
            err.contains("当前作用域允许：target_arch、target_os"),
            "{err}"
        );

        // not() / any() 内部也不能绕过白名单。
        let err = eval(&ctx, "cfg(not(target_env = \"gnu\"))", Scope::Recipe)
            .unwrap_err()
            .to_string();
        assert!(err.contains("未知 cfg key `target_env`"), "{err}");
        let err = eval(
            &ctx,
            "cfg(any(target_os = \"linux\", target_vendor = \"unknown\"))",
            Scope::Recipe,
        )
        .unwrap_err()
        .to_string();
        assert!(err.contains("未知 cfg key `target_vendor`"), "{err}");

        // Bundle 作用域允许 distro 键。
        assert!(eval(&ctx, "cfg(distro = \"debian\")", Scope::Bundle).unwrap());
        let err = eval(&ctx, "cfg(target_abi = \"eabi\")", Scope::Bundle)
            .unwrap_err()
            .to_string();
        assert!(err.contains("未知 cfg key `target_abi`"), "{err}");
    }

    #[test]
    fn syntax_error_uses_the_same_template() {
        let ctx = ctx_with(linux_os());
        let err = eval(&ctx, "cfg(target_os = \"linux\"", Scope::Bundle)
            .unwrap_err()
            .to_string();
        assert!(
            err.starts_with("recipes/demo.star: PLATFORM 平台表达式不合法：表达式语法错误"),
            "{err}"
        );
        assert!(err.contains("当前作用域允许："), "{err}");
    }

    #[test]
    fn platform_false_template_lists_target_os_and_source() {
        let ctx = ctx_with(linux_os());
        let decl = PlatformDecl::new(
            "recipes/components/swoole.star",
            "PLATFORM",
            "cfg(target_os = \"macos\")",
        );
        let text = platform_false("component:swoole", &decl, &ctx);
        assert!(
            text.starts_with("component:swoole 不支持当前平台："),
            "{text}"
        );
        assert!(
            text.contains(&format!(
                "当前平台：{}（target_os=linux，target_arch={}）",
                ctx.target.triple,
                ctx.target.value_of("target_arch").unwrap_or("unknown")
            )),
            "{text}"
        );
        assert!(
            text.contains("发行版：ID=debian VERSION_ID=13 ID_LIKE=debian"),
            "{text}"
        );
        assert!(
            text.contains("来源：recipes/components/swoole.star"),
            "{text}"
        );
        assert!(
            text.contains("声明：PLATFORM = `cfg(target_os = \"macos\")`"),
            "{text}"
        );
    }

    #[test]
    fn bundle_decl_diagnostic_carries_the_table_name() {
        let ctx = ctx_with(linux_os());
        let decl = PlatformDecl::new(
            "recipes/bundles/php/8.5.toml",
            "target",
            "cfg(distro = \"fedora\")",
        )
        .table("[target.'cfg(distro = \"fedora\")']");
        let err = missing_distro_id("distro = \"fedora\"", &decl, &ctx);
        assert!(
            err.contains("来源：recipes/bundles/php/8.5.toml [target.'cfg(distro = \"fedora\")']"),
            "{err}"
        );

        let decl = PlatformDecl::new(
            "recipes/bundles/defaults.toml",
            "target",
            "cfg(target_env = \"gnu\")",
        )
        .table("[target.'cfg(target_env = \"gnu\")']");
        let err = expr_error(&decl, "未知 cfg key `target_env`", Scope::Bundle);
        assert!(
            err.starts_with(
                "recipes/bundles/defaults.toml [target.'cfg(target_env = \"gnu\")']: target 平台表达式不合法"
            ),
            "{err}"
        );
    }

    #[test]
    fn os_release_parses_standard_fields() {
        let release = OsRelease::parse(
            "NAME=\"Fedora Linux\"\nVERSION_ID=\"43\"\nID=fedora\nID_LIKE=\"rhel centos\"\nPRETTY_NAME=\"Fedora Linux 43\"\n",
        );
        assert_eq!(release.id.as_deref(), Some("fedora"));
        assert_eq!(release.version_id.as_deref(), Some("43"));
        assert_eq!(release.id_like, vec!["rhel", "centos"]);
        assert_eq!(release.name.as_deref(), Some("Fedora Linux"));
        assert_eq!(release.pretty_name.as_deref(), Some("Fedora Linux 43"));

        // 单引号、空行和注释都按 os-release 惯例处理。
        let release = OsRelease::parse("# c\n\nID='debian'\nID_LIKE=\n");
        assert_eq!(release.id.as_deref(), Some("debian"));
        assert_eq!(release.version_id, None);
        assert!(release.id_like.is_empty());
    }

    #[test]
    fn missing_os_release_file_is_none_not_error() {
        let root = std::env::temp_dir().join(format!("phprt-platform-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&root);
        std::fs::create_dir_all(&root).unwrap();
        assert!(OsRelease::read_rootfs(&root).unwrap().is_none());

        std::fs::create_dir_all(root.join("etc")).unwrap();
        std::fs::write(root.join("etc/os-release"), "ID=debian\n").unwrap();
        let release = OsRelease::read_rootfs(&root).unwrap().unwrap();
        assert_eq!(release.id.as_deref(), Some("debian"));
        let _ = std::fs::remove_dir_all(&root);
    }
}
