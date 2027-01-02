use std::collections::BTreeSet;
use std::fs;
use std::path::{Path, PathBuf};
use std::process::Command;

use anyhow::Result;
use serde::Serialize;

use crate::bundle::Bundle;
use crate::layout;
use crate::recipe::{FeatureAvailability, Kind, Registry, Target, feature_available};

/// 一个上游选项在当前 recipe 里的处置。
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum Disposal {
    /// 写在 `configure` 或 `dep_configure` 里。
    Configure,
    /// 做成组件自己的 feature。
    Feature(String),
    /// 明确不暴露，并给出理由。
    Ignored(String),
    /// recipe 里没有任何处置。
    Missing,
}

#[derive(Debug, Clone)]
pub struct OptionRow {
    pub option: String,
    pub disposal: Disposal,
}

impl Serialize for OptionRow {
    fn serialize<S: serde::Serializer>(&self, serializer: S) -> Result<S::Ok, S::Error> {
        use serde::ser::SerializeMap;
        let mut map = serializer.serialize_map(None)?;
        map.serialize_entry("option", &self.option)?;
        match &self.disposal {
            Disposal::Configure => map.serialize_entry("state", "configure")?,
            Disposal::Feature(name) => {
                map.serialize_entry("state", "feature")?;
                map.serialize_entry("detail", name)?;
            }
            Disposal::Ignored(reason) => {
                map.serialize_entry("state", "ignored")?;
                map.serialize_entry("detail", reason)?;
            }
            Disposal::Missing => map.serialize_entry("state", "missing")?,
        }
        map.end()
    }
}

#[derive(Debug, Clone, Serialize)]
pub struct FeatureRow {
    pub name: String,
    pub flags: Vec<String>,
    /// 形如 `product 8.5/8.6，dep:openssl 3.5/4.0`；无条件下为空。
    pub requires: String,
    /// 当前系列 bundle 里是否默认安装时开启。
    pub default_on: bool,
    /// 当前系列 bundle 里是否作为“选中组件时”的预设开启。
    pub preset_on: bool,
    /// 当前产品系列 / 依赖线是否满足 requires。
    pub available: bool,
    /// 不可用原因；`available` 为 true 时为空。
    pub unavailable: String,
}

#[derive(Debug, Clone, Serialize)]
pub struct Component {
    pub id: String,
    /// 源码目录；相对项目根。
    pub source: String,
    /// 上游选项清单；拿不到时为空，并在 note 里说明。
    pub options: Vec<OptionRow>,
    /// ignored 里写了、但上游没有这个选项（多半是拼错）。
    pub stale: Vec<(String, String)>,
    pub features: Vec<FeatureRow>,
    pub note: String,
    /// 当前产品 profile 是否要求盘点这个组件的上游选项。
    pub audited: bool,
}

#[derive(Debug, Clone, Serialize)]
pub struct Report {
    pub product: String,
    pub series: String,
    pub components: Vec<Component>,
    /// 上次构建实际用到的工具，来自 state；只用于展示。
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub tools: Vec<ToolRow>,
    /// 节点的编译器族声明（档位与冲突）；离选校验，和本次选中哪个族无关。
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub compilers: Vec<CompilerRow>,
}

#[derive(Debug, Clone, Serialize)]
pub struct CompilerRow {
    pub id: String,
    /// `band` 或 `conflict`。
    pub kind: String,
    pub text: String,
}

/// 收集产品 toolchain 档位与各节点 compiler_conflicts，供 audit 展示。
fn compiler_rows(reg: &Registry) -> Vec<CompilerRow> {
    let mut rows = Vec::new();
    for target in reg.targets.values() {
        if target.kind == Kind::Tool {
            continue;
        }
        if let Some(toolchain) = &target.toolchain {
            for (family, ranges) in [
                ("gcc", &toolchain.gcc),
                ("gxx", &toolchain.gxx),
                ("clang", &toolchain.clang),
            ] {
                for range in ranges {
                    let bound = match (range.min.is_empty(), range.max.is_empty()) {
                        (false, false) => format!(">= {} <= {}", range.min, range.max),
                        (false, true) => format!(">= {}", range.min),
                        (true, false) => format!("<= {}", range.max),
                        (true, true) => "任意版本".to_owned(),
                    };
                    let flags = format!("{} {}", range.cflags.trim(), range.cxxflags.trim());
                    let flags = flags.trim();
                    rows.push(CompilerRow {
                        id: target.id(),
                        kind: "band".to_owned(),
                        text: if flags.is_empty() {
                            format!("{family} {bound}")
                        } else {
                            format!("{family} {bound}: {flags}")
                        },
                    });
                }
            }
        }
        for item in &target.compiler_conflicts {
            rows.push(CompilerRow {
                id: target.id(),
                kind: "conflict".to_owned(),
                text: format!("不兼容 {}：{}", item.describe(), item.reason),
            });
        }
    }
    rows
}

#[derive(Debug, Clone, Serialize)]
pub struct ToolRow {
    pub name: String,
    pub version: String,
    pub provider: String,
}

pub struct Options<'a> {
    pub root: &'a Path,
    pub target: &'a str,
    pub product: &'a Target,
    pub series: &'a str,
    pub bundle: &'a Bundle,
    pub tools: &'a [crate::state::ToolState],
}

impl Report {
    /// 需要处置但没有处置的上游选项；依赖库只提示，不算失败。
    pub fn missing(&self) -> Vec<(&Component, &OptionRow)> {
        self.components
            .iter()
            .filter(|component| component.audited)
            .flat_map(|component| {
                component
                    .options
                    .iter()
                    .filter(|row| row.disposal == Disposal::Missing)
                    .map(move |row| (component, row))
            })
            .collect()
    }
}

pub fn run(reg: &Registry, opts: &Options<'_>) -> Result<Report> {
    let audit = opts.product.profile.audit.as_str();
    let mut components = Vec::new();
    for target in reg.targets.values() {
        if matches!(target.kind, Kind::Product | Kind::Tool) {
            continue;
        }
        let audited = target.kind == Kind::Component && audit != "none" && !audit.is_empty();
        let (source, note, upstream) = if audited {
            upstream_options(reg, opts.target, target, opts.root, audit)
        } else {
            let source = if target.kind == Kind::Dep {
                dep_workspace_source(opts.root, opts.target, opts.product, target)
            } else {
                String::new()
            };
            (source, String::new(), Vec::new())
        };
        let upstream_names: BTreeSet<String> = upstream
            .iter()
            .filter_map(|option| option_name(option))
            .collect();

        let mut options = Vec::new();
        for option in &upstream {
            let Some(name) = option_name(option) else {
                continue;
            };
            let disposal = dispose(target, &name);
            options.push(OptionRow {
                option: option.clone(),
                disposal,
            });
        }
        options.sort_by(|a, b| a.option.cmp(&b.option));

        let mut stale = Vec::new();
        if !upstream_names.is_empty() {
            for (flag, reason) in &target.ignored {
                let known = option_name(flag)
                    .map(|name| upstream_names.contains(&name))
                    .unwrap_or(false);
                if !known {
                    stale.push((flag.clone(), reason.clone()));
                }
            }
        }
        stale.sort();

        let mut features = Vec::new();
        let component_scope = (target.kind == Kind::Component).then(|| {
            if target.source == "bundled" {
                opts.series.to_owned()
            } else {
                target.line.clone()
            }
        });
        let component_options = component_scope
            .as_deref()
            .and_then(|scope| opts.bundle.component_options_for(&target.name, scope));
        for (name, def) in &target.features {
            let preset_on = component_options
                .map(|options| options.features.contains_key(name))
                .unwrap_or(false);
            features.push(FeatureRow {
                name: name.clone(),
                flags: def.configure.clone(),
                requires: describe_requires(def),
                default_on: preset_on && opts.bundle.default_components.contains(&target.name),
                preset_on,
                available: feature_available(reg, target, name)
                    .map(|availability| availability == FeatureAvailability::Available)
                    .unwrap_or(false),
                unavailable: match feature_available(reg, target, name) {
                    Ok(FeatureAvailability::Unavailable { reason }) => reason,
                    Err(err) => err.to_string(),
                    Ok(FeatureAvailability::Available) => String::new(),
                },
            });
        }

        components.push(Component {
            id: target.id(),
            source,
            options,
            stale,
            features,
            note,
            audited,
        });
    }
    components.sort_by(|a, b| a.id.cmp(&b.id));

    Ok(Report {
        product: opts.product.name.clone(),
        series: opts.series.to_owned(),
        components,
        compilers: compiler_rows(reg),
        tools: opts
            .tools
            .iter()
            .map(|tool| ToolRow {
                name: tool.name.clone(),
                version: tool.version.clone(),
                provider: tool.provider.clone(),
            })
            .collect(),
    })
}

/// 已解压的依赖工作区源码根；还没有工作区时显示占位路径。
fn dep_workspace_source(
    root: &Path,
    requested_target: &str,
    product: &Target,
    target: &Target,
) -> String {
    let base = layout::deps_src_dir();
    let package = target.build_key();
    let opt = layout::opt_dir(root);
    let scope = layout::opt_scope(&opt);
    let dir = root.join(&base).join(package);
    if let Ok(entries) = fs::read_dir(&dir) {
        let mut names: Vec<String> = entries
            .filter_map(|entry| entry.ok())
            .filter(|entry| entry.path().is_dir())
            .filter_map(|entry| entry.file_name().into_string().ok())
            .filter(|name| name.ends_with(&format!("-{scope}")))
            .collect();
        names.sort();
        if let Some(name) = names.first() {
            return format!("{base}/{package}/{name}/src");
        }
    }
    layout::build_dir_of(requested_target, product, target, &opt)
}

/// 找上游源码里的 configure 选项。
///
/// `php-config-m4` 读组件的 `config.m4` / `config0.m4`；
/// `configure-help` 能跑 `./configure --help` 就用它，否则退回解析 `configure.ac`。
fn upstream_options(
    reg: &Registry,
    requested_target: &str,
    target: &Target,
    root: &Path,
    audit: &str,
) -> (String, String, Vec<String>) {
    let product = reg.product_any().expect("registry 一定有产品");
    let (dir, relative) = if target.kind == Kind::Component && target.source == "bundled" {
        let source_path = if target.source_path.is_empty() {
            product.profile.bundled_path.replace("{name}", &target.name)
        } else {
            target.source_path.clone()
        };
        let relative = PathBuf::from(layout::build_dir_of(
            requested_target,
            product,
            product,
            Path::new(""),
        ))
        .join(source_path);
        (
            PathBuf::from(root).join(&relative),
            relative.display().to_string(),
        )
    } else {
        let relative = layout::build_dir_of(requested_target, product, target, Path::new(""));
        (PathBuf::from(root).join(&relative), relative)
    };
    if !dir.exists() {
        return (
            relative,
            "源码还没解压，先安装一次再跑 audit".to_owned(),
            Vec::new(),
        );
    }
    if audit == "php-config-m4" {
        for name in ["config.m4", "config0.m4"] {
            if let Ok(text) = fs::read_to_string(dir.join(name)) {
                return (relative, String::new(), m4_options(&text));
            }
        }
        return (
            relative,
            "源码里没有 config.m4 / config0.m4，先安装一次再跑 audit".to_owned(),
            Vec::new(),
        );
    }
    if dir.join("configure").is_file()
        && let Some(options) = help_options(&dir)
    {
        return (relative, String::new(), options);
    }
    if let Ok(text) = fs::read_to_string(dir.join("configure.ac"))
        && !text.is_empty()
    {
        return (relative, String::new(), m4_options(&text));
    }
    (
        relative,
        "拿不到上游选项清单（没有 ./configure --help，也没有 configure.ac）".to_owned(),
        Vec::new(),
    )
}

fn help_options(dir: &Path) -> Option<Vec<String>> {
    let output = Command::new("./configure")
        .arg("--help")
        .current_dir(dir)
        .output()
        .ok()?;
    if !output.status.success() {
        return None;
    }
    Some(help_options_from_text(&String::from_utf8_lossy(
        &output.stdout,
    )))
}

pub fn help_options_from_text(text: &str) -> Vec<String> {
    let mut names = BTreeSet::new();
    for line in text.lines() {
        let line = line.trim_start();
        let Some(token) = line.split_whitespace().next() else {
            continue;
        };
        let Some(rest) = token.strip_prefix("--") else {
            continue;
        };
        let rest = rest.split(['[', '=']).next().unwrap_or(rest);
        if rest.is_empty()
            || !rest
                .chars()
                .all(|c| c.is_ascii_lowercase() || c.is_ascii_digit() || c == '-')
        {
            continue;
        }
        names.insert(format!("--{rest}"));
    }
    names.into_iter().collect()
}

/// 解析 `PHP_ARG_ENABLE(name, ...)`、`PHP_ARG_WITH([name], ...)`、`AC_ARG_*`。
pub fn m4_options(text: &str) -> Vec<String> {
    let mut names = BTreeSet::new();
    for (index, _) in text.match_indices("ARG_") {
        let rest = &text[index..];
        let (kind, rest) = if let Some(rest) = rest.strip_prefix("ARG_ENABLE(") {
            ("enable", rest)
        } else if let Some(rest) = rest.strip_prefix("ARG_WITH(") {
            ("with", rest)
        } else {
            continue;
        };
        let rest = rest.strip_prefix('[').unwrap_or(rest);
        let name: String = rest
            .chars()
            .take_while(|c| c.is_ascii_alphanumeric() || *c == '_' || *c == '-')
            .collect();
        if name.is_empty() || name.chars().any(|c| c.is_ascii_uppercase()) {
            continue;
        }
        names.insert(format!("--{kind}-{}", name.replace('_', "-")));
    }
    names.into_iter().collect()
}

fn option_name(option: &str) -> Option<String> {
    let option = option.trim();
    let option = option.split(['=', '[']).next().unwrap_or(option);
    let rest = option.strip_prefix("--")?;
    for prefix in ["enable-", "disable-", "with-", "without-"] {
        if let Some(name) = rest.strip_prefix(prefix) {
            return Some(name.replace('_', "-"));
        }
    }
    None
}

/// 一个上游选项（已经归一化成名字）在 recipe 里的处置。
fn dispose(target: &Target, name: &str) -> Disposal {
    if let Some(feature) = feature_using(target, name) {
        return Disposal::Feature(feature);
    }
    if let Some(reason) = ignored_reason(target, name) {
        return Disposal::Ignored(reason);
    }
    if declared(target).contains(name) {
        return Disposal::Configure;
    }
    Disposal::Missing
}

/// recipe 里写死的 configure 参数，含 shared / static 形态的 on / off。
fn declared(target: &Target) -> BTreeSet<String> {
    let mut out: BTreeSet<String> = target
        .declared_configure()
        .iter()
        .filter_map(|flag| option_name(flag))
        .collect();
    if let Some(flow) = &target.build {
        for name in ["shared", "static"] {
            if let Some(kind) = flow.build_type(name) {
                for flag in kind.on.iter().chain(kind.off.iter()) {
                    if let Some(name) = option_name(flag) {
                        out.insert(name);
                    }
                }
            }
        }
    }
    out
}

fn feature_using(target: &Target, name: &str) -> Option<String> {
    for (feature, def) in &target.features {
        for flag in def.configure.iter().chain(def.disable.iter()) {
            if option_name(flag).as_deref() == Some(name) {
                return Some(feature.clone());
            }
        }
    }
    for (dep, flags) in &target.dep_configure {
        for flag in flags {
            if option_name(flag).as_deref() == Some(name) {
                return Some(dep.clone());
            }
        }
    }
    for (component, flags) in &target.component_configure {
        for flag in flags {
            if option_name(flag).as_deref() == Some(name) {
                return Some(format!("component:{component}"));
            }
        }
    }
    None
}

fn ignored_reason(target: &Target, name: &str) -> Option<String> {
    target
        .ignored
        .iter()
        .find(|(flag, _)| option_name(flag).as_deref() == Some(name))
        .map(|(_, reason)| reason.clone())
}

fn describe_requires(def: &crate::recipe::Feature) -> String {
    let mut parts = Vec::new();
    if !def.requires.product.is_empty() {
        parts.push(format!("product {}", def.requires.product.join("/")));
    }
    for (dep, lines) in &def.requires.dep {
        parts.push(format!("dep:{dep} {}", lines.join("/")));
    }
    for command in &def.requires.commands {
        parts.push(format!("命令 {command}"));
    }
    if let Some(platform) = &def.requires.platform {
        parts.push(format!("平台 {platform}"));
    }
    if let Some(thread_safety) = &def.requires.thread_safety {
        parts.push(format!("thread_safety {thread_safety}"));
    }
    parts.join("，")
}

pub fn text(report: &Report) -> String {
    let mut out = format!("audit {}@{}\n", report.product, report.series);
    if !report.tools.is_empty() {
        out.push_str("\nbuild tools\n");
        for tool in &report.tools {
            if tool.version.is_empty() {
                out.push_str(&format!("  {} ({})\n", tool.name, tool.provider));
            } else {
                out.push_str(&format!(
                    "  {} {} ({})\n",
                    tool.name, tool.version, tool.provider
                ));
            }
        }
    }
    if !report.compilers.is_empty() {
        out.push_str("\ncompilers\n");
        for row in &report.compilers {
            out.push_str(&format!("  {:<28} {}\n", row.id, row.text));
        }
    }
    for component in &report.components {
        out.push_str(&format!("\n{}\n", component.id));
        if !component.source.is_empty() {
            out.push_str(&format!("  source  {}\n", component.source));
        }
        if !component.note.is_empty() {
            out.push_str(&format!("  note    {}\n", component.note));
        }

        if component.audited {
            for row in &component.options {
                let text = match &row.disposal {
                    Disposal::Configure => "configure".to_owned(),
                    Disposal::Feature(name) => format!("feature {name}"),
                    Disposal::Ignored(reason) => format!("ignored: {reason}"),
                    Disposal::Missing => "未处理".to_owned(),
                };
                out.push_str(&format!("  {:<34} {}\n", row.option, text));
            }
        } else if !component.options.is_empty() {
            let fixed = component
                .options
                .iter()
                .filter(|row| row.disposal == Disposal::Missing)
                .count();
            out.push_str(&format!(
                "  上游 {} 个选项，其中 {fixed} 个没做成 feature（依赖库的其余选项由 recipe 固定）\n",
                component.options.len()
            ));
        }

        for (flag, reason) in &component.stale {
            out.push_str(&format!(
                "  {flag:<34} ignored 但上游没有这个选项：{reason}\n"
            ));
        }
        for feature in &component.features {
            let status = if !feature.available {
                if feature.unavailable.is_empty() {
                    "不可用".to_owned()
                } else {
                    format!("不可用（{}）", feature.unavailable)
                }
            } else if feature.default_on {
                "默认开".to_owned()
            } else if feature.preset_on {
                "预设开".to_owned()
            } else {
                "未默认".to_owned()
            };
            let flags = if feature.flags.is_empty() {
                String::new()
            } else {
                format!("  {}", feature.flags.join(" "))
            };
            let requires = if feature.requires.is_empty() {
                String::new()
            } else {
                format!("  requires {}", feature.requires)
            };
            out.push_str(&format!(
                "  feature {:<24} {status}{requires}{flags}\n",
                feature.name
            ));
        }
    }
    out
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn m4_options_reads_bracketed_and_bare_php_args() {
        let text = "PHP_ARG_WITH([openssl-legacy-provider], ...)\n\
                    PHP_ARG_ENABLE(xdebug, ...)\n\
                    PHP_ARG_WITH([system-ciphers], ...)";
        assert_eq!(
            m4_options(text),
            vec![
                "--enable-xdebug",
                "--with-openssl-legacy-provider",
                "--with-system-ciphers"
            ]
        );
    }

    #[test]
    fn m4_options_skips_uppercase_placeholders() {
        assert!(m4_options("AC_ARG_ENABLE(FEATURE, ...)").is_empty());
        assert!(m4_options("AC_ARG_WITH([ARG], ...)").is_empty());
    }

    #[test]
    fn help_options_reads_autotools_output() {
        let text = "  --enable-debug          turn on debugging\n\
                      --with-ssl[=DIR]        use OpenSSL\n\
                      --disable-something\n\
                      --enable-FEATURE[=ARG]\n\
                    Some text --not-an-option\n";
        assert_eq!(
            help_options_from_text(text),
            vec!["--disable-something", "--enable-debug", "--with-ssl"]
        );
    }

    fn target() -> Target {
        let mut target = Target {
            prebuilt: false,
            kind: Kind::Component,
            name: "openssl".into(),
            ..blank()
        };
        target.configure = vec!["--with-openssl={dep:openssl}".into()];
        target.features.insert(
            "argon2".into(),
            crate::recipe::Feature {
                configure: vec!["--with-openssl-argon2".into()],
                ..Default::default()
            },
        );
        target.ignored.insert(
            "--with-openssl-legacy-provider".into(),
            "会改变默认 TLS 行为".into(),
        );
        target
    }

    fn blank() -> Target {
        Target {
            prebuilt: false,
            kind: Kind::Dep,
            name: String::new(),
            version: String::new(),
            url: String::new(),
            sha256: String::new(),
            needs: vec![],
            component_needs: vec![],
            tools: vec![],
            toolchain: None,
            compiler_conflicts: Vec::new(),
            bundled: vec![],
            bundled_disable: Default::default(),
            components: vec![],
            deps: Default::default(),
            profile: Default::default(),
            domain: Default::default(),
            selected_sections: Default::default(),
            selected_features: Vec::new(),
            feature_verify: Vec::new(),
            selected_thread_safety: String::new(),
            entry_override: String::new(),
            extra_configure: Vec::new(),
            inputs: Default::default(),
            product: String::new(),
            source: String::new(),
            modes: vec![],
            default_mode: String::new(),
            source_path: String::new(),
            modules: vec![],
            ini: String::new(),
            ini_lines: vec![],
            env: Default::default(),
            constraints: Default::default(),
            dep_configure: Default::default(),
            component_configure: Default::default(),
            prepare: vec![],
            feature_checks: Default::default(),
            features: Default::default(),
            ignored: Default::default(),
            runtime_ignore: Default::default(),
            runtime_libs: Default::default(),
            configure: vec![],
            configure_options: Default::default(),
            build: None,
            variant: None,
            artifacts: vec![],
            runtime_dirs: vec![],
            rebuild: None,
            lto: None,
            ccwrap: None,
            desc: String::new(),
            line: String::new(),
            series: String::new(),
            package: String::new(),
            catalog: String::new(),
            platform: String::new(),
            recipe: String::new(),
            definition: None,
            slot_line: String::new(),
        }
    }

    #[test]
    fn dispose_covers_configure_feature_ignored_and_missing() {
        let target = target();
        assert_eq!(dispose(&target, "openssl"), Disposal::Configure);
        assert_eq!(
            dispose(&target, "openssl-argon2"),
            Disposal::Feature("argon2".into())
        );
        assert_eq!(
            dispose(&target, "openssl-legacy-provider"),
            Disposal::Ignored("会改变默认 TLS 行为".into())
        );
        assert_eq!(dispose(&target, "system-ciphers"), Disposal::Missing);
    }

    #[test]
    fn option_names_drop_prefix_and_value() {
        assert_eq!(option_name("--with-openssl=/x").as_deref(), Some("openssl"));
        assert_eq!(option_name("--disable-brotli").as_deref(), Some("brotli"));
        assert_eq!(
            option_name("--enable-swoole-curl").as_deref(),
            Some("swoole-curl")
        );
        assert_eq!(
            option_name("--with-mysqlnd_ed25519").as_deref(),
            Some("mysqlnd-ed25519")
        );
        assert_eq!(option_name("--prefix=/x"), None);
        assert_eq!(option_name("./configure"), None);
    }
}
