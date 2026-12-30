//! 编译器族能力表、宿主探测与本次选择。
//!
//! 这里是首期宿主 Clang 支持的骨架：`packages/toolchain.toml` 的
//! `[compilers.<族>]` 声明命令名；本次通过 CLI / state / Bundle 选中一个族后，
//! 只做宿主命令检查、版本 / triple 探测和 C / C++ 编译链接冒烟测试。
//! 受管下载、Clang LTO 配方与 recipe 的族专属版本档位后续接入。

use std::collections::BTreeMap;
use std::fs;
use std::path::Path;
use std::sync::atomic::{AtomicU64, Ordering};

use anyhow::{Context, Result, anyhow, bail};
use serde::{Deserialize, Serialize};

use crate::toolchain::Facts;

static SMOKE_SEQUENCE: AtomicU64 = AtomicU64::new(0);

/// `packages/toolchain.toml` 里的编译器族表。
#[derive(Debug, Clone, Default)]
pub struct Table {
    pub families: BTreeMap<String, Family>,
}

/// 一个编译器族的命令声明。
#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub struct Family {
    pub cc: String,
    pub cxx: String,
    /// 归档 / 符号 / Strip 工具组：`gnu` 或 `llvm`。
    pub binutils: String,
    pub ar: String,
    pub ranlib: String,
    pub nm: String,
    pub strip: String,
    /// 这套工具链自带的 Linker（能力表 `[linkers.*]` 的名字）；None 表示不自带，
    /// 由 bundle / `system` 决定。
    pub linker: Option<String>,
}

impl Table {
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
        let mut families = BTreeMap::new();
        for (name, value) in compilers {
            validate_family_name(name, path)?;
            let family = value
                .as_table()
                .ok_or_else(|| anyhow!("{} 的 compilers.{name} 必须是表", path.display()))?;
            for key in family.keys() {
                if !matches!(
                    key.as_str(),
                    "cc" | "cxx" | "binutils" | "ar" | "ranlib" | "nm" | "strip" | "linker" | "lto"
                ) {
                    bail!(
                        "{} 的 compilers.{name} 里未知字段 {key}（只允许 cc、cxx、binutils、ar、ranlib、nm、strip、linker、lto）",
                        path.display()
                    );
                }
            }
            let field = |key: &str| -> Result<String> {
                let value = family
                    .get(key)
                    .and_then(toml::Value::as_str)
                    .map(str::trim)
                    .filter(|text| !text.is_empty())
                    .ok_or_else(|| {
                        anyhow!(
                            "{} 的 compilers.{name}.{key} 必须是非空字符串",
                            path.display()
                        )
                    })?
                    .to_owned();
                if key != "binutils" {
                    check_command_name(&value, path, &format!("compilers.{name}.{key}"))?;
                }
                Ok(value)
            };
            let binutils = field("binutils")?;
            let linker = match family.get("linker") {
                None => None,
                Some(value) => Some(
                    value
                        .as_str()
                        .map(str::trim)
                        .filter(|text| !text.is_empty() && *text != "system")
                        .ok_or_else(|| {
                            anyhow!(
                                "{} 的 compilers.{name}.linker 必须是 [linkers.*] 里的名字（不能为空或 system）",
                                path.display()
                            )
                        })?
                        .to_owned(),
                ),
            };
            if !matches!(binutils.as_str(), "gnu" | "llvm") {
                bail!(
                    "{} 的 compilers.{name}.binutils={binutils} 不受支持（只允许 gnu、llvm）",
                    path.display()
                );
            }
            families.insert(
                name.clone(),
                Family {
                    cc: field("cc")?,
                    cxx: field("cxx")?,
                    binutils,
                    ar: field("ar")?,
                    ranlib: field("ranlib")?,
                    nm: field("nm")?,
                    strip: field("strip")?,
                    linker,
                },
            );
        }
        Ok(Self { families })
    }

    pub fn choices(&self) -> String {
        if self.families.is_empty() {
            "无".to_owned()
        } else {
            self.families.keys().cloned().collect::<Vec<_>>().join("、")
        }
    }
}

fn validate_family_name(name: &str, path: &Path) -> Result<()> {
    if name.is_empty()
        || !name
            .chars()
            .all(|ch| ch.is_ascii_lowercase() || ch.is_ascii_digit() || ch == '-' || ch == '_')
    {
        bail!("{} 的 compilers 族名 {name} 不合法", path.display());
    }
    Ok(())
}

fn check_command_name(command: &str, path: &Path, label: &str) -> Result<()> {
    if command.contains('/') || command.chars().any(char::is_whitespace) {
        bail!(
            "{} 的 {label} 只能是命令名，不能带路径或空白",
            path.display()
        );
    }
    Ok(())
}

/// 本次的编译器选择请求；CLI / state / Bundle 都没给时是默认族 gcc（source = default）。
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Request {
    pub candidates: Vec<String>,
    /// `cli` / `state` / `bundle`
    pub source: String,
}

impl Request {
    pub fn hard(&self) -> bool {
        self.source != "bundle" || self.candidates.len() == 1
    }
}

/// 选择一个编译器族的请求；优先级：CLI > state（非 reset）> Bundle 偏好与回退。
pub fn request(
    cli: Option<&str>,
    state: Option<&str>,
    bundle_compiler: Option<&str>,
    bundle_fallback: &[String],
    reset: bool,
) -> Result<Request> {
    if let Some(name) = cli {
        let name = name.trim();
        if name.is_empty() {
            bail!("--toolchain 不能为空");
        }
        return Ok(Request {
            candidates: vec![name.to_owned()],
            source: "cli".to_owned(),
        });
    }
    if !reset && let Some(name) = state.map(str::trim).filter(|name| !name.is_empty()) {
        return Ok(Request {
            candidates: vec![name.to_owned()],
            source: "state".to_owned(),
        });
    }
    if let Some(name) = bundle_compiler
        .map(str::trim)
        .filter(|name| !name.is_empty())
    {
        let mut candidates = vec![name.to_owned()];
        for item in bundle_fallback {
            let item = item.trim();
            if item.is_empty() {
                bail!("toolchain.compiler_fallback 里有空值");
            }
            if !candidates.iter().any(|other| other == item) {
                candidates.push(item.to_owned());
            }
        }
        return Ok(Request {
            candidates,
            source: "bundle".to_owned(),
        });
    }
    Ok(Request {
        candidates: vec![DEFAULT_FAMILY.to_owned()],
        source: "default".to_owned(),
    })
}

/// CLI、state、Platform Bundle 都没选时的编译器族。
pub const DEFAULT_FAMILY: &str = "gcc";

/// 实际选中的编译器。
#[derive(Debug, Clone, Serialize, Deserialize, PartialEq, Eq)]
pub struct Selected {
    pub family: String,
    pub cc: String,
    pub cxx: String,
    pub version: String,
    pub cxx_version: String,
    pub triple: String,
    pub arch: String,
    /// 归档 / 符号 / Strip 工具组（`gnu` / `llvm`）与对应命令。
    pub binutils: String,
    pub ar: String,
    pub ranlib: String,
    pub nm: String,
    pub strip: String,
    /// `cli` / `state` / `bundle`
    pub source: String,
    /// Bundle 回退或选择说明；空表示没有。
    #[serde(default, skip_serializing_if = "String::is_empty")]
    pub note: String,
}

impl Selected {
    pub fn facts(&self) -> Facts {
        Facts {
            cc: self.cc.clone(),
            gcc: self.version.clone(),
            cxx: self.cxx.clone(),
            gxx: self.cxx_version.clone(),
            triple: self.triple.clone(),
            arch: self.arch.clone(),
        }
    }

    pub fn identity_text(&self) -> String {
        format!(
            "compiler.family={}\ncompiler.cc={}\ncompiler.cxx={}\ncompiler.version={}\ncompiler.cxx_version={}\ncompiler.triple={}\ncompiler.arch={}\ncompiler.binutils={} ar={} ranlib={} nm={} strip={}\n",
            self.family,
            self.cc,
            self.cxx,
            self.version,
            self.cxx_version,
            self.triple,
            self.arch,
            self.binutils,
            self.ar,
            self.ranlib,
            self.nm,
            self.strip
        )
    }
}

/// state 中记录的编译器身份。
#[derive(Debug, Clone, Serialize, Deserialize, PartialEq, Eq, Default)]
pub struct CompilerState {
    #[serde(default)]
    pub family: String,
    #[serde(default)]
    pub cc: String,
    #[serde(default)]
    pub cxx: String,
    #[serde(default)]
    pub version: String,
    #[serde(default)]
    pub cxx_version: String,
    #[serde(default)]
    pub triple: String,
    #[serde(default)]
    pub arch: String,
    #[serde(default, skip_serializing_if = "String::is_empty")]
    pub binutils: String,
    #[serde(default)]
    pub source: String,
}

impl From<&Selected> for CompilerState {
    fn from(selected: &Selected) -> Self {
        Self {
            family: selected.family.clone(),
            cc: selected.cc.clone(),
            cxx: selected.cxx.clone(),
            version: selected.version.clone(),
            cxx_version: selected.cxx_version.clone(),
            triple: selected.triple.clone(),
            arch: selected.arch.clone(),
            binutils: selected.binutils.clone(),
            source: selected.source.clone(),
        }
    }
}

/// 宿主解析结果。
#[derive(Debug, Clone)]
pub enum Resolved {
    Selected(Box<Selected>),
    /// 显式选择的候选不可用；保留缺失命令给统一宿主提示 / 容器自动装包。
    Unavailable {
        missing: Vec<String>,
        blocked: Vec<String>,
        notes: Vec<String>,
    },
}

impl Resolved {
    pub fn selected(&self) -> Option<&Selected> {
        match self {
            Resolved::Selected(selected) => Some(selected),
            _ => None,
        }
    }

    pub fn missing(&self) -> &[String] {
        match self {
            Resolved::Unavailable { missing, .. } => missing,
            _ => &[],
        }
    }

    pub fn blocked(&self) -> &[String] {
        match self {
            Resolved::Unavailable { blocked, .. } => blocked,
            _ => &[],
        }
    }

    pub fn notes(&self) -> &[String] {
        match self {
            Resolved::Unavailable { notes, .. } => notes,
            _ => &[],
        }
    }
}

/// 宿主探测：按候选顺序选第一个命令齐全且通过版本 / triple / C-C++ 冒烟测试的族。
/// `reject` 对探测通过的候选做全图兼容校验：返回 Some(原因) 时
/// 该候选被拒；单值硬要求直接报错，Bundle 回退链记录原因后继续下一个。
pub fn resolve_with(
    table: &Table,
    request: &Request,
    reject: &dyn Fn(&Selected) -> Option<String>,
) -> Result<Resolved> {
    let mut missing_all = Vec::new();
    let mut blocked = Vec::new();
    let mut notes = Vec::new();
    let total = request.candidates.len();
    for (index, family) in request.candidates.iter().enumerate() {
        let Some(entry) = table.families.get(family) else {
            let message = format!(
                "未知编译器族 {family}（packages/toolchain.toml 的 [compilers] 可用：{}）",
                table.choices()
            );
            if request.hard() && total == 1 {
                bail!("{message}");
            }
            notes.push(message);
            continue;
        };
        let mut missing: Vec<String> = Vec::new();
        for command in [
            &entry.cc,
            &entry.cxx,
            &entry.ar,
            &entry.ranlib,
            &entry.nm,
            &entry.strip,
        ] {
            if !crate::tools::on_path(command) && !missing.iter().any(|item| item == command) {
                missing.push(command.clone());
            }
        }
        if !missing.is_empty() {
            if request.hard() && total == 1 {
                return Ok(Resolved::Unavailable {
                    missing,
                    blocked,
                    notes,
                });
            }
            notes.push(format!("编译器族 {family} 缺少命令 {}", missing.join("、")));
            missing_all.extend(missing);
            if index + 1 == total {
                return Ok(Resolved::Unavailable {
                    missing: missing_all,
                    blocked,
                    notes,
                });
            }
            continue;
        }
        match probe(family, entry, &request.source, &notes) {
            Ok(selected) => {
                let Some(reason) = reject(&selected) else {
                    return Ok(Resolved::Selected(Box::new(selected)));
                };
                if request.hard() && total == 1 {
                    bail!("{reason}");
                }
                notes.push(format!("跳过编译器族 {family}：{reason}"));
                if index + 1 == total {
                    bail!("Bundle 的编译器候选全部不成立：\n  {}", notes.join("\n  "));
                }
            }
            Err(err) => {
                let message = format!("编译器族 {family} 探测失败：{err}");
                if request.hard() && total == 1 {
                    blocked.push(message);
                    return Ok(Resolved::Unavailable {
                        missing,
                        blocked,
                        notes,
                    });
                }
                notes.push(message.clone());
                blocked.push(message);
                if index + 1 == total {
                    return Ok(Resolved::Unavailable {
                        missing: missing_all,
                        blocked,
                        notes,
                    });
                }
            }
        }
    }
    Ok(Resolved::Unavailable {
        missing: missing_all,
        blocked,
        notes,
    })
}

fn probe(family: &str, entry: &Family, source: &str, prior_notes: &[String]) -> Result<Selected> {
    let version = crate::tools::probe_program(&entry.cc, &["--version"])
        .with_context(|| format!("探测编译器 {} 失败", entry.cc))?;
    let cxx_version = crate::tools::probe_program(&entry.cxx, &["--version"])
        .with_context(|| format!("探测 C++ 编译器 {} 失败", entry.cxx))?;
    let triple = crate::tools::run_program(&entry.cc, &["-dumpmachine"])
        .with_context(|| format!("探测编译器 {} 的 triple 失败", entry.cc))?
        .trim()
        .to_owned();
    if triple.is_empty() {
        bail!("编译器 {} 的 -dumpmachine 输出为空", entry.cc);
    }
    smoke_test(&entry.cc, false)?;
    smoke_test(&entry.cxx, true)?;
    Ok(Selected {
        family: family.to_owned(),
        cc: entry.cc.clone(),
        cxx: entry.cxx.clone(),
        version,
        cxx_version,
        triple,
        arch: crate::toolchain::arch(),
        binutils: entry.binutils.clone(),
        ar: entry.ar.clone(),
        ranlib: entry.ranlib.clone(),
        nm: entry.nm.clone(),
        strip: entry.strip.clone(),
        source: source.to_owned(),
        note: prior_notes.join("；"),
    })
}

fn smoke_test(command: &str, cxx: bool) -> Result<()> {
    let seq = SMOKE_SEQUENCE.fetch_add(1, Ordering::Relaxed);
    let dir = std::env::temp_dir().join(format!(
        "phprt-compiler-smoke-{}-{}",
        std::process::id(),
        seq
    ));
    let _ = fs::remove_dir_all(&dir);
    fs::create_dir_all(&dir).with_context(|| format!("建不了 {} ", dir.display()))?;
    let source = dir.join(if cxx { "main.cpp" } else { "main.c" });
    let body = if cxx {
        "#include <iostream>\nint main() { std::cout << \"ok\\n\"; return 0; }\n"
    } else {
        "#include <stdio.h>\nint main(void) { puts(\"ok\"); return 0; }\n"
    };
    fs::write(&source, body).with_context(|| format!("写不了 {}", source.display()))?;
    let program = dir.join("a.out");
    let output = std::process::Command::new(command)
        .arg(&source)
        .arg("-o")
        .arg(&program)
        .output()
        .with_context(|| format!("运行编译器冒烟测试失败：{command}"))?;
    let ok = output.status.success() && program.is_file();
    if !ok {
        let stderr = String::from_utf8_lossy(&output.stderr);
        let stdout = String::from_utf8_lossy(&output.stdout);
        let detail = format!("{}{}", stdout.trim(), stderr.trim());
        let _ = fs::remove_dir_all(&dir);
        let kind = if cxx { "C++" } else { "C" };
        if detail.is_empty() {
            bail!("编译器 {command} 的 {kind} 编译链接冒烟测试失败");
        }
        bail!("编译器 {command} 的 {kind} 编译链接冒烟测试失败：{detail}");
    }
    let _ = fs::remove_dir_all(&dir);
    Ok(())
}

/// 目标节点对选中编译器的冲突声明；返回第一条命中的说明。
///
/// 工具节点按宿主工具链构建，不参与校验。
pub fn conflict_reason(nodes: &[&crate::recipe::Target], selected: &Selected) -> Option<String> {
    let mut hits = Vec::new();
    for node in nodes {
        if node.kind == crate::recipe::Kind::Tool {
            continue;
        }
        for item in &node.compiler_conflicts {
            if item.matches(&selected.family, &selected.version) {
                hits.push(format!(
                    "{} 声明不兼容 {}（{}），本次选择 {} {}",
                    node.id(),
                    item.describe(),
                    item.reason,
                    selected.family,
                    selected.version
                ));
            }
        }
    }
    if hits.is_empty() {
        None
    } else {
        Some(format!(
            "{}；不会按节点换编译器，请用 --toolchain 换族或修改 Bundle [toolchain].compiler",
            hits.join("；")
        ))
    }
}
