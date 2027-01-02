//! 编译器 wrapper：phprt 以 `cc` / `gcc` / `c++` / `g++` / `clang` / `clang++` 的名字被调用时走这里。
//!
//! phprt 在走 wrapper 的节点环境里设好下面的内部变量，wrapper 拼好命令行后 `exec` 真实编译器，
//! 自己不留进程（make 的 jobserver token 照常由 make 取还）。
//!
//! 拼接顺序：依赖的 `-I` → 依赖的 `-L` → 原命令行 → 链接时的 rpath → LTO 参数 → 链接时的链接参数。
//! phprt 的参数放在最后，构建脚本写什么都覆盖不了（clang / gcc 对 `-flto` / `-fno-lto` 都是后出现的生效）。

use std::ffi::OsString;
use std::os::unix::process::CommandExt;
use std::process::Command;

/// 真实 C 编译器；可以带参数（如 `sccache /usr/bin/gcc`），按空白拆分。
pub const ENV_CC: &str = "PHPRT_WRAP_CC";
/// 真实 C++ 编译器；同上。
pub const ENV_CXX: &str = "PHPRT_WRAP_CXX";
/// 编译和链接都加的参数（LTO）。
pub const ENV_COMPILE: &str = "PHPRT_WRAP_COMPILE";
/// 只在链接时加的参数（LTO 链接参数、`-fuse-ld=`）。
pub const ENV_LINK: &str = "PHPRT_WRAP_LINK";
/// 依赖的 include 目录，`:` 分隔。
pub const ENV_INCLUDE: &str = "PHPRT_WRAP_INCLUDE";
/// 依赖的 lib 目录，`:` 分隔。
pub const ENV_LIB: &str = "PHPRT_WRAP_LIB";
/// 链接时写进产物的 rpath 目录，`:` 分隔。
pub const ENV_RPATH: &str = "PHPRT_WRAP_RPATH_DIRS";
/// 审计日志目录（批次目录）；没设就不记录。
pub const ENV_AUDIT_DIR: &str = "PHPRT_WRAP_AUDIT_DIR";
/// 审计允许的路径前缀，`:` 分隔；原命令行里 `-I` / `-isystem` / `-L` 指向别处就记进泄漏日志。
pub const ENV_AUDIT_ALLOW: &str = "PHPRT_WRAP_AUDIT_ALLOW";
/// 审计忽略的目录（工具链默认搜索目录），`:` 分隔；命中的 `-I` / `-isystem` / `-L` 不记泄漏。
pub const ENV_AUDIT_IGNORE: &str = "PHPRT_WRAP_AUDIT_IGNORE";
/// 当前节点的进度标签，写进日志。
pub const ENV_AUDIT_NODE: &str = "PHPRT_WRAP_AUDIT_NODE";
/// 调用日志文件名。
pub const CALL_LOG: &str = "ccwrap.log";
/// 泄漏审计日志文件名。
pub const LEAK_LOG: &str = "ccwrap-leak.log";

const NAMES: &[&str] = &["cc", "gcc", "c++", "g++", "clang", "clang++"];

/// `argv[0]` 的文件名是 wrapper 的名字时返回它。
pub fn wrapper_name(argv0: &str) -> Option<&str> {
    let name = argv0.rsplit('/').next().unwrap_or(argv0);
    NAMES.contains(&name).then_some(name)
}

/// 只问版本 / 配置的调用：不加任何参数（Spack `cc.sh` 的 vcheck 模式）。
fn is_vcheck(args: &[String]) -> bool {
    args.is_empty()
        || (args.len() == 1
            && matches!(
                args[0].as_str(),
                "--version"
                    | "-v"
                    | "-V"
                    | "-qversion"
                    | "-version"
                    | "-dumpversion"
                    | "-dumpfullversion"
                    | "-dumpmachine"
                    | "--help"
            ))
        || args.iter().all(|a| a.starts_with("-print-"))
}

/// 没有 `-c` / `-S` / `-E` / `-M` / `-MM` 就是链接。
fn is_link(args: &[String]) -> bool {
    !args
        .iter()
        .any(|a| matches!(a.as_str(), "-c" | "-S" | "-E" | "-M" | "-MM"))
}

/// 拼好的命令：程序 + 参数。
#[derive(Debug, PartialEq, Eq)]
pub struct Invocation {
    pub program: String,
    pub args: Vec<String>,
}

/// 按 wrapper 名字、原参数和内部变量（`get` 取值）拼出真实命令。
/// 真实编译器变量没设或为空时返回 None。
pub fn build(
    name: &str,
    orig: &[String],
    get: impl Fn(&str) -> Option<String>,
) -> Option<Invocation> {
    let real = get(if name.ends_with("++") {
        ENV_CXX
    } else {
        ENV_CC
    })?;
    let mut real = real.split_whitespace().map(str::to_owned);
    let program = real.next()?;
    let mut args: Vec<String> = real.collect();
    if is_vcheck(orig) {
        args.extend(orig.iter().cloned());
        return Some(Invocation { program, args });
    }
    let link = is_link(orig);
    let dirs = |key: &str| -> Vec<String> {
        get(key)
            .unwrap_or_default()
            .split(':')
            .filter(|d| !d.is_empty())
            .map(str::to_owned)
            .collect()
    };
    let words = |key: &str| -> Vec<String> {
        get(key)
            .unwrap_or_default()
            .split_whitespace()
            .map(str::to_owned)
            .collect()
    };
    args.extend(dirs(ENV_INCLUDE).into_iter().map(|d| format!("-I{d}")));
    if link {
        args.extend(dirs(ENV_LIB).into_iter().map(|d| format!("-L{d}")));
    }
    args.extend(orig.iter().cloned());
    if link {
        let rpath = dirs(ENV_RPATH);
        if !rpath.is_empty() {
            // 拆成两个参数：meson 只把 `-Wl,-rpath` 开头的参数认作用户 rpath（见 build.rs rpath_link_flags）。
            args.push("-Wl,--disable-new-dtags".to_owned());
            args.push(format!("-Wl,-rpath,{}", rpath.join(":")));
        }
    }
    args.extend(words(ENV_COMPILE));
    if link {
        args.extend(words(ENV_LINK));
    }
    Some(Invocation { program, args })
}

/// 目录是不是 Go 构建的临时工作目录（`$TMPDIR/go-build<数字>/...`），cgo 会把它放进 `-I`。
fn is_go_build_tmp(dir: &str) -> bool {
    let tmp = std::env::temp_dir();
    let Some(rest) = Path::new(dir).strip_prefix(&tmp).ok() else {
        return false;
    };
    rest.components().next().is_some_and(|part| {
        part.as_os_str()
            .to_string_lossy()
            .strip_prefix("go-build")
            .is_some_and(|suffix| !suffix.is_empty() && suffix.chars().all(|c| c.is_ascii_digit()))
    })
}

/// 规范化目录：存在时解析软链和 `..`；`-L/usr/lib/gcc/.../../../lib64` 这类等价路径要和默认目录对上。
pub fn canonical_dir(dir: &str) -> String {
    std::fs::canonicalize(dir)
        .map(|p| p.display().to_string())
        .unwrap_or_else(|_| dir.to_owned())
}

/// 探测编译器自己的默认 include / library 目录（不是额外的宿主依赖目录）。
/// 用于泄漏审计：工具链默认目录不记泄漏，`/usr/local`、`/home` 等仍记。
pub fn default_search_dirs(compiler: &str) -> Vec<PathBuf> {
    use std::collections::BTreeSet;
    let tokens: Vec<&str> = compiler.split_whitespace().collect();
    let program = match tokens.as_slice() {
        [first, second, ..]
            if matches!(
                Path::new(first).file_name().and_then(|n| n.to_str()),
                Some("ccache" | "sccache")
            ) =>
        {
            *second
        }
        [first, ..] => *first,
        [] => return Vec::new(),
    };
    let mut dirs = BTreeSet::new();
    let mut add = |dir: &str| {
        let dir = dir.trim();
        if !dir.is_empty() && Path::new(dir).is_absolute() {
            dirs.insert(canonical_dir(dir));
        }
    };
    if let Ok(out) = std::process::Command::new(program)
        .env("LC_ALL", "C")
        .arg("-print-search-dirs")
        .output()
    {
        let text = String::from_utf8_lossy(&out.stdout);
        for line in text.lines() {
            if let Some(rest) = line.strip_prefix("libraries: =") {
                for item in rest.split(':') {
                    add(item);
                }
            }
        }
    }
    let cxx = Path::new(program)
        .file_name()
        .and_then(|n| n.to_str())
        .is_some_and(|n| n.contains("++"));
    let lang = if cxx { "-xc++" } else { "-xc" };
    if let Ok(out) = std::process::Command::new(program)
        .env("LC_ALL", "C")
        .args(["-E", "-Wp,-v", lang, "/dev/null"])
        .output()
    {
        let text = String::from_utf8_lossy(&out.stderr);
        let mut inside = false;
        for line in text.lines() {
            if line.contains("#include <...> search starts here:") {
                inside = true;
                continue;
            }
            if line.contains("End of search list.") {
                break;
            }
            if inside && !line.contains("(framework directory)") {
                add(line);
            }
        }
    }
    dirs.into_iter().map(PathBuf::from).collect()
}

/// 原命令行里指向允许前缀以外的绝对目录：`(参数, 目录)`。相对路径（构建目录里）不算；
/// `-I` / `-isystem` / `-L` 连写和分开写都认。忽略列表是工具链默认搜索目录（规范化后比较）
/// 和 Go 构建临时目录。
pub fn leaks(orig: &[String], allow: &[&str], ignore: &[String]) -> Vec<(String, String)> {
    let allowed = |dir: &str| {
        allow.iter().any(|a| {
            dir == *a
                || dir
                    .strip_prefix(a)
                    .is_some_and(|rest| rest.starts_with('/'))
        })
    };
    let ignored = |dir: &str| {
        if is_go_build_tmp(dir) {
            return true;
        }
        let canon = canonical_dir(dir);
        ignore
            .iter()
            .any(|item| item == dir || item == &canon || canonical_dir(item) == canon)
    };
    let mut out = Vec::new();
    let mut iter = orig.iter();
    while let Some(arg) = iter.next() {
        let (flag, dir) = match ["-isystem", "-I", "-L"]
            .iter()
            .find(|flag| arg.starts_with(**flag))
        {
            Some(flag) if arg.len() == flag.len() => match iter.next() {
                Some(dir) => (*flag, dir.as_str()),
                None => continue,
            },
            Some(flag) => (*flag, &arg[flag.len()..]),
            None => continue,
        };
        if dir.starts_with('/') && !allowed(dir) && !ignored(dir) {
            out.push((flag.to_owned(), dir.to_owned()));
        }
    }
    out
}

/// 写审计日志：每次调用一行进 `ccwrap.log`，有泄漏再写 `ccwrap-leak.log`。
/// 追加写、一行一次 write，多个编译进程同时写不会串行；写失败不影响编译。
fn audit(name: &str, orig: &[String], inv: &Invocation, get: impl Fn(&str) -> Option<String>) {
    use std::io::Write;
    let Some(dir) = get(ENV_AUDIT_DIR).filter(|d| !d.is_empty()) else {
        return;
    };
    let dir = std::path::Path::new(&dir);
    let node = get(ENV_AUDIT_NODE).unwrap_or_default();
    let cwd = std::env::current_dir()
        .map(|d| d.display().to_string())
        .unwrap_or_default();
    let append = |file: &str, line: String| {
        if let Ok(mut f) = std::fs::OpenOptions::new()
            .create(true)
            .append(true)
            .open(dir.join(file))
        {
            let _ = f.write_all(line.as_bytes());
        }
    };
    append(
        CALL_LOG,
        format!(
            "{node}\t{name}\t{cwd}\t{}\t=> {} {}\n",
            orig.join(" "),
            inv.program,
            inv.args.join(" ")
        ),
    );
    let allow = get(ENV_AUDIT_ALLOW).unwrap_or_default();
    let allow: Vec<&str> = allow.split(':').filter(|a| !a.is_empty()).collect();
    let ignore = get(ENV_AUDIT_IGNORE).unwrap_or_default();
    let ignore: Vec<String> = ignore
        .split(':')
        .filter(|a| !a.is_empty())
        .map(str::to_owned)
        .collect();
    let found = leaks(orig, &allow, &ignore);
    if !found.is_empty() {
        let text: String = found
            .iter()
            .map(|(flag, d)| format!("{node}\t{flag}{d}\t{cwd}\n"))
            .collect();
        append(LEAK_LOG, text);
    }
}

/// wrapper 入口：拼好命令后 exec，不返回；失败时打印原因，退出码 127。
pub fn main(name: &str) -> ! {
    let orig: Vec<String> = std::env::args_os()
        .skip(1)
        .map(|a: OsString| a.to_string_lossy().into_owned())
        .collect();
    let Some(inv) = build(name, &orig, |key| std::env::var(key).ok()) else {
        eprintln!(
            "phprt {name}: 没有设置真实编译器（{}）；wrapper 只能在 phprt 构建里使用",
            if name.ends_with("++") {
                ENV_CXX
            } else {
                ENV_CC
            }
        );
        std::process::exit(127);
    };
    audit(name, &orig, &inv, |key| std::env::var(key).ok());
    let err = Command::new(&inv.program).args(&inv.args).exec();
    eprintln!("phprt {name}: 跑不起来 {}: {err}", inv.program);
    std::process::exit(127);
}

// ---- 构建侧：建软链接、改走 wrapper 的节点环境（只在执行期，签名已经算完） ----

use std::collections::BTreeMap;
use std::fs;
use std::path::{Path, PathBuf};

use anyhow::{Context, Result};

/// 软链接布局（照 Spack compiler_wrapper）：根目录通用名，子目录按工具链。
///
/// 子目录不能叫 `gcc` / `clang`：根目录在 PATH 里，make 4.3 及以下按 PATH 找 `gcc` 时会先命中同名
/// 目录，exec 得到 EACCES 就报「gcc: 权限不够」，不接着往后找（make 4.4 会跳过目录）。
const LINKS: &[(&str, &str)] = &[
    ("", "cc"),
    ("", "c++"),
    ("tc-gcc", "gcc"),
    ("tc-gcc", "g++"),
    ("tc-clang", "clang"),
    ("tc-clang", "clang++"),
];

/// `<build-dir>/ccwrap/`：建好全部软链接，指向 `exe`（当前 phprt）。已经指向它的不动。
pub fn ensure_links(dir: &Path, exe: &Path) -> Result<()> {
    for (sub, name) in LINKS {
        let parent = dir.join(sub);
        fs::create_dir_all(&parent).with_context(|| format!("建不了 {}", parent.display()))?;
        let link = parent.join(name);
        if fs::read_link(&link).is_ok_and(|target| target == exe) {
            continue;
        }
        let tmp = parent.join(format!(".{name}.{}", std::process::id()));
        let _ = fs::remove_file(&tmp);
        std::os::unix::fs::symlink(exe, &tmp)
            .with_context(|| format!("建不了软链接 {}", tmp.display()))?;
        fs::rename(&tmp, &link).with_context(|| format!("换不了 {}", link.display()))?;
    }
    Ok(())
}

/// 本次构建的 wrapper 目录 `<build-dir>/ccwrap`，软链接指向当前 phprt。
pub fn prepare(build_dir: &Path) -> Result<PathBuf> {
    let exe = std::env::current_exe().context("读不到当前 phprt 可执行文件")?;
    let dir = build_dir.join("ccwrap");
    ensure_links(&dir, &exe)?;
    Ok(dir)
}

/// 编译器名字属于哪个工具链子目录（见 [`LINKS`]）。
fn family(program: &str) -> &'static str {
    let name = Path::new(program)
        .file_name()
        .map(|n| n.to_string_lossy().into_owned())
        .unwrap_or_default();
    if name.contains("clang") {
        "tc-clang"
    } else {
        "tc-gcc"
    }
}

/// wrapper 的绝对路径：名字本身是 wrapper 名就用同名链接，否则用工具链子目录里的 gcc / clang 系。
fn wrapper_path(dir: &Path, program: &str, cxx: bool) -> PathBuf {
    let fam = family(program);
    let name = Path::new(program)
        .file_name()
        .map(|n| n.to_string_lossy().into_owned())
        .unwrap_or_default();
    match name.as_str() {
        "cc" | "c++" => dir.join(&name),
        "gcc" | "g++" | "clang" | "clang++" => dir.join(fam).join(&name),
        _ => {
            let base = match (fam, cxx) {
                ("tc-clang", false) => "clang",
                ("tc-clang", true) => "clang++",
                (_, false) => "gcc",
                (_, true) => "g++",
            };
            dir.join(fam).join(base)
        }
    }
}

fn is_sccache(word: &str) -> bool {
    Path::new(word).file_name().is_some_and(|n| n == "sccache")
}

/// 在 PATH 里找程序的绝对路径，跳过 wrapper 目录；找不到返回 None。
fn resolve(program: &str, path: &str, skip: &Path) -> Option<String> {
    if program.contains('/') {
        return Path::new(program).is_file().then(|| program.to_owned());
    }
    path.split(':')
        .filter(|d| !d.is_empty() && !Path::new(d).starts_with(skip))
        .map(|d| Path::new(d).join(program))
        .find(|cand| cand.is_file())
        .map(|cand| cand.display().to_string())
}

fn is_lto(tok: &str) -> bool {
    tok.starts_with("-flto") || tok == "-ffat-lto-objects" || tok == "-fno-fat-lto-objects"
}

/// 从 `key` 里拿走满足 `pick` 的参数，其余留下。
fn take(env: &mut BTreeMap<String, String>, key: &str, pick: impl Fn(&str) -> bool) -> Vec<String> {
    let Some(value) = env.get(key).cloned() else {
        return Vec::new();
    };
    let (taken, kept): (Vec<&str>, Vec<&str>) = value.split_whitespace().partition(|t| pick(t));
    env.insert(key.to_owned(), kept.join(" "));
    taken.into_iter().map(str::to_owned).collect()
}

/// bundle 给的 wrapper 默认：`build_environment` 管依赖库（Platform `[toolchain.ccwrap]`），
/// `product` 管产品和组件（Product `[product_build.ccwrap]`）。不写都是开。
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Defaults {
    pub build_environment: bool,
    pub product: bool,
    /// `packages/toolchain.toml` 的 Build Flow 规则；没配置 meson 规则时 meson 节点只走环境变量。
    pub flows: FlowRules,
}

impl Default for Defaults {
    fn default() -> Self {
        Self {
            build_environment: true,
            product: true,
            flows: FlowRules::default(),
        }
    }
}

impl Defaults {
    /// 节点用哪个作用域的默认：依赖库用构建环境，产品 / 组件用产品。
    pub fn for_kind(&self, kind: crate::recipe::Kind) -> bool {
        match kind {
            crate::recipe::Kind::Dep => self.build_environment,
            _ => self.product,
        }
    }
}

/// `packages/toolchain.toml` 里 Build Flow 对 wrapper 的要求。现在只有 meson 一条：
/// `[flow.meson.ccwrap] tool_feature = "keep_rpath"`，即 meson 节点走 wrapper 时，
/// 用到的 meson 必须带这个 tool feature。autoconf / cmake / script 能走 wrapper 是事实，不配置。
#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub struct FlowRules {
    pub meson_tool_feature: Option<String>,
}

impl FlowRules {
    pub fn load(path: &Path) -> Result<Self> {
        let text = match fs::read_to_string(path) {
            Ok(text) => text,
            Err(err) if err.kind() == std::io::ErrorKind::NotFound => return Ok(Self::default()),
            Err(err) => return Err(err).with_context(|| format!("读不到 {}", path.display())),
        };
        let table: toml::Table =
            toml::from_str(&text).with_context(|| format!("{} 不是合法 TOML", path.display()))?;
        let mut out = Self::default();
        let Some(flows) = table.get("flow").and_then(|v| v.as_table()) else {
            return Ok(out);
        };
        for (name, flow) in flows {
            let Some(rule) = flow.get("ccwrap") else {
                continue;
            };
            if name != "meson" {
                anyhow::bail!(
                    "{} 的 flow.{name}.ccwrap 不允许；只有 meson 需要声明（其他 Flow 能走 wrapper 是事实）",
                    path.display()
                );
            }
            let rule = rule
                .as_table()
                .with_context(|| format!("{} 的 flow.meson.ccwrap 必须是表", path.display()))?;
            for key in rule.keys() {
                if key != "tool_feature" {
                    anyhow::bail!(
                        "{} 的 flow.meson.ccwrap 里未知字段 {key}（只允许 tool_feature）",
                        path.display()
                    );
                }
            }
            let feature = rule
                .get("tool_feature")
                .and_then(|v| v.as_str())
                .map(str::trim)
                .filter(|v| !v.is_empty())
                .with_context(|| {
                    format!(
                        "{} 的 flow.meson.ccwrap.tool_feature 必须是非空字符串",
                        path.display()
                    )
                })?;
            out.meson_tool_feature = Some(feature.to_owned());
        }
        Ok(out)
    }
}

/// recipe 顶层 `ccwrap` 声明：`"required"` 只能走 wrapper，`"forbidden"` 只能走环境变量；
/// 不写表示两种都行。
#[derive(Debug, Clone, Copy, PartialEq, Eq, serde::Serialize, serde::Deserialize)]
pub enum RecipeCcwrap {
    #[serde(rename = "required")]
    Required,
    #[serde(rename = "forbidden")]
    Forbidden,
}

/// 一个节点推导出的传参方式。`note` 是默认被约束推翻时的提示（info，不影响退出码）。
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Decision {
    pub wrapper: bool,
    pub note: Option<String>,
}

impl Decision {
    pub fn label(&self) -> &'static str {
        if self.wrapper { "wrapper" } else { "env" }
    }
}

/// 推导：约束优先，默认让步。工具节点、预编译包始终走环境变量。meson 节点要
/// `[flow.meson.ccwrap]` 规则才能走 wrapper（走 wrapper 时它用的 meson 带该 tool feature，
/// 见 [`meson_tool_feature`]）。`constraint` 对产品节点是产品和 fold 组件合并后的声明。
pub fn decide(
    target: &crate::recipe::Target,
    default_on: bool,
    constraint: Option<RecipeCcwrap>,
    flows: &FlowRules,
) -> Result<Decision> {
    use crate::recipe::Kind;
    let plain = |note: Option<String>| Decision {
        wrapper: false,
        note,
    };
    if target.kind == Kind::Tool || target.prebuilt {
        return Ok(plain(None));
    }
    if is_meson(target) && flows.meson_tool_feature.is_none() {
        if constraint == Some(RecipeCcwrap::Required) {
            anyhow::bail!(
                "{} 声明 ccwrap = \"required\"，但 packages/buildflow.toml 没有 [flow.meson.ccwrap]，\
                 meson 构建的节点不能走 wrapper",
                target.id()
            );
        }
        return Ok(plain(None));
    }
    Ok(match (constraint, default_on) {
        (None, on) => Decision {
            wrapper: on,
            note: None,
        },
        (Some(RecipeCcwrap::Required), on) => Decision {
            wrapper: true,
            note: (!on).then(|| {
                format!(
                    "{}：bundle 默认不走 wrapper，recipe 要求 wrapper",
                    target.id()
                )
            }),
        },
        (Some(RecipeCcwrap::Forbidden), on) => plain(on.then(|| {
            format!(
                "{}：bundle 默认走 wrapper，recipe 禁止，改走环境变量",
                target.id()
            )
        })),
    })
}

fn is_meson(target: &crate::recipe::Target) -> bool {
    matches!(target.build, Some(crate::flow::BuildFlow::Meson(_)))
}

/// meson 节点走 wrapper 时，它的 meson 要带的 tool feature；其他情况 None。
pub fn meson_tool_feature<'a>(
    target: &crate::recipe::Target,
    decision: &Decision,
    flows: &'a FlowRules,
) -> Option<&'a str> {
    (decision.wrapper && is_meson(target))
        .then_some(flows.meson_tool_feature.as_deref())
        .flatten()
}

/// 产品节点的约束：产品 recipe 和同一次编译的 fold 组件合并；「必须」和「禁止」同时出现报错。
pub fn merge_constraints(
    items: impl IntoIterator<Item = (String, Option<RecipeCcwrap>)>,
) -> Result<Option<RecipeCcwrap>> {
    let mut required: Option<String> = None;
    let mut forbidden: Option<String> = None;
    for (id, value) in items {
        match value {
            Some(RecipeCcwrap::Required) => required = required.or(Some(id)),
            Some(RecipeCcwrap::Forbidden) => forbidden = forbidden.or(Some(id)),
            None => {}
        }
    }
    match (required, forbidden) {
        (Some(a), Some(b)) => anyhow::bail!(
            "{a} 声明 ccwrap = \"required\"，{b} 声明 ccwrap = \"forbidden\"；它们在同一次编译里，不能同时满足"
        ),
        (Some(_), None) => Ok(Some(RecipeCcwrap::Required)),
        (None, Some(_)) => Ok(Some(RecipeCcwrap::Forbidden)),
        (None, None) => Ok(None),
    }
}

fn is_rpath(tok: &str) -> bool {
    tok.starts_with("-Wl,-rpath,") || tok == "-Wl,--disable-new-dtags"
}

/// 接宿主环境之前调用：把 phprt 生成的 `-I`（`CPPFLAGS`）、`-L` 和 rpath（`LDFLAGS`）拿出来交给
/// wrapper，cmake 的 `-DCMAKE_*_LINKER_FLAGS` 里的 rpath 一并去掉。宿主的值之后才接上，不受影响。
pub fn take_paths(env: &mut BTreeMap<String, String>, commands: &mut [phprt_build::Cmd]) {
    let include: Vec<String> = take(env, "CPPFLAGS", |t| t.starts_with("-I") && t.len() > 2)
        .into_iter()
        .map(|t| t[2..].to_owned())
        .collect();
    let mut lib = Vec::new();
    let mut rpath = Vec::new();
    for tok in take(env, "LDFLAGS", |t| {
        (t.starts_with("-L") && t.len() > 2) || is_rpath(t)
    }) {
        if let Some(dirs) = tok.strip_prefix("-Wl,-rpath,") {
            rpath.extend(dirs.split(':').filter(|d| !d.is_empty()).map(str::to_owned));
        } else if let Some(dir) = tok.strip_prefix("-L") {
            lib.push(dir.to_owned());
        }
    }
    let dedupe = |list: Vec<String>| {
        let mut seen = std::collections::BTreeSet::new();
        list.into_iter()
            .filter(|d| seen.insert(d.clone()))
            .collect::<Vec<_>>()
            .join(":")
    };
    env.insert(ENV_INCLUDE.to_owned(), dedupe(include));
    env.insert(ENV_LIB.to_owned(), dedupe(lib));
    env.insert(ENV_RPATH.to_owned(), dedupe(rpath));
    if let Some(phprt_build::Cmd::Program { program, args }) = commands.first_mut()
        && program == "cmake"
    {
        for arg in args.iter_mut() {
            for var in [
                "CMAKE_EXE_LINKER_FLAGS",
                "CMAKE_SHARED_LINKER_FLAGS",
                "CMAKE_MODULE_LINKER_FLAGS",
            ] {
                let prefix = format!("-D{var}=");
                if let Some(value) = arg.strip_prefix(&prefix) {
                    let kept: Vec<&str> =
                        value.split_whitespace().filter(|t| !is_rpath(t)).collect();
                    *arg = format!("{prefix}{}", kept.join(" "));
                }
            }
        }
    }
}

/// 节点走 wrapper 时的执行期改动。`cc` / `cxx` 是节点没写 `CC` / `CXX` 时用的默认名；
/// `sccache` 为 true 时 sccache 放进 wrapper 里（wrapper → sccache → 真实编译器）。
pub struct Apply<'a> {
    pub dir: &'a Path,
    pub cc: &'a str,
    pub cxx: &'a str,
    pub sccache: bool,
    /// 审计：批次目录和允许的路径前缀；None 表示不记录（`ccwrap_audit = false` 或没开批次）。
    pub audit: Option<Audit>,
}

/// wrapper 审计的设置：日志写到 `dir`，`allow` 以外的 `-I` / `-L` 目录算泄漏。
pub struct Audit {
    pub dir: PathBuf,
    pub allow: Vec<PathBuf>,
    /// 工具链默认的 include / library 搜索目录；这些路径不记泄漏。
    pub ignore: Vec<PathBuf>,
}

impl Apply<'_> {
    /// 走 wrapper 的节点：开了审计就把日志目录、允许前缀和节点标签放进环境。
    pub fn audit_env(&self, env: &mut BTreeMap<String, String>, node: &str) {
        let Some(audit) = &self.audit else {
            return;
        };
        let allow: Vec<String> = audit
            .allow
            .iter()
            .map(|p| p.display().to_string())
            .collect();
        let ignore: Vec<String> = audit
            .ignore
            .iter()
            .map(|p| p.display().to_string())
            .collect();
        env.insert(ENV_AUDIT_DIR.to_owned(), audit.dir.display().to_string());
        env.insert(ENV_AUDIT_ALLOW.to_owned(), allow.join(":"));
        env.insert(ENV_AUDIT_IGNORE.to_owned(), ignore.join(":"));
        env.insert(ENV_AUDIT_NODE.to_owned(), node.to_owned());
    }

    /// 改环境：拿走 LTO / `-fuse-ld=`，`CC` / `CXX` 换成 wrapper 绝对路径，PATH 前置链接目录。
    /// cmake 的 `-DCMAKE_{C,CXX}_COMPILER=<名字>` 换成同一个绝对路径（写了绝对路径的不动）。
    pub fn apply(&self, env: &mut BTreeMap<String, String>, commands: &mut [phprt_build::Cmd]) {
        let path = env.get("PATH").cloned().unwrap_or_default();
        let mut compile = take(env, "CFLAGS", is_lto);
        for tok in take(env, "CXXFLAGS", is_lto) {
            if !compile.contains(&tok) {
                compile.push(tok);
            }
        }
        let link = take(env, "LDFLAGS", |t| is_lto(t) || t.starts_with("-fuse-ld="));
        env.insert(ENV_COMPILE.to_owned(), compile.join(" "));
        env.insert(ENV_LINK.to_owned(), link.join(" "));

        let mut wrappers = BTreeMap::new();
        let mut families = Vec::new();
        for (key, real_key, fallback, cxx) in [
            ("CC", ENV_CC, self.cc, false),
            ("CXX", ENV_CXX, self.cxx, true),
        ] {
            let current = env
                .get(key)
                .map(|v| v.trim().to_owned())
                .filter(|v| !v.is_empty())
                .unwrap_or_else(|| fallback.to_owned());
            let mut words: Vec<&str> = current.split_whitespace().collect();
            // 节点自己写了 `sccache gcc`：sccache 也放进 wrapper 里。
            let launcher = !words.is_empty() && is_sccache(words[0]);
            if launcher {
                words.remove(0);
            }
            let Some(program) = words.first().copied() else {
                continue;
            };
            let Some(real) = resolve(program, &path, self.dir) else {
                // 这台机器没有这个编译器（比如没装 g++）：不接 wrapper，照原样交给构建系统报错。
                continue;
            };
            let mut value = vec![real];
            value.extend(words[1..].iter().map(|w| w.to_string()));
            if self.sccache || launcher {
                value.insert(0, "sccache".to_owned());
            }
            env.insert(real_key.to_owned(), value.join(" "));
            let wrapper = wrapper_path(self.dir, program, cxx);
            env.insert(key.to_owned(), wrapper.display().to_string());
            wrappers.insert(key, wrapper);
            let fam = family(program);
            if !families.contains(&fam) {
                families.push(fam);
            }
        }
        let mut front: Vec<String> = vec![self.dir.display().to_string()];
        front.extend(
            families
                .iter()
                .map(|f| self.dir.join(f).display().to_string()),
        );
        let value = if path.is_empty() {
            front.join(":")
        } else {
            format!("{}:{path}", front.join(":"))
        };
        env.insert("PATH".to_owned(), value);

        if let Some(phprt_build::Cmd::Program { program, args }) = commands.first_mut()
            && program == "cmake"
        {
            for (key, var) in [("CC", "CMAKE_C_COMPILER"), ("CXX", "CMAKE_CXX_COMPILER")] {
                let Some(wrapper) = wrappers.get(key) else {
                    continue;
                };
                let prefix = format!("-D{var}=");
                for arg in args.iter_mut() {
                    if let Some(value) = arg.strip_prefix(&prefix)
                        && !value.contains('/')
                    {
                        *arg = format!("{prefix}{}", wrapper.display());
                    }
                }
            }
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::collections::BTreeMap;

    fn env(pairs: &[(&str, &str)]) -> impl Fn(&str) -> Option<String> + use<> {
        let map: BTreeMap<String, String> = pairs
            .iter()
            .map(|(k, v)| (k.to_string(), v.to_string()))
            .collect();
        move |key| map.get(key).cloned()
    }

    fn args(line: &str) -> Vec<String> {
        line.split_whitespace().map(str::to_owned).collect()
    }

    fn full() -> impl Fn(&str) -> Option<String> {
        env(&[
            (ENV_CC, "/usr/bin/gcc"),
            (ENV_CXX, "/usr/bin/g++"),
            (ENV_COMPILE, "-flto=auto -ffat-lto-objects"),
            (ENV_LINK, "-fuse-ld=bfd"),
            (ENV_INCLUDE, "/opt/a/include:/opt/b/include"),
            (ENV_LIB, "/opt/a/lib"),
            (ENV_RPATH, "/opt/a/lib:/opt/b/lib"),
        ])
    }

    #[test]
    fn leaks_only_outside_allowed_prefixes() {
        let allow = ["/p/.phprt/opt", "/p/.phprt/build"];
        let found = leaks(
            &args(
                "-c x.c -I/usr/include/libnl3 -I /p/.phprt/opt/a/include -Iinclude \
                 -isystem /usr/local/include -L/p/.phprt/build/x -L /usr/lib64 \
                 -I/p/.phprt/optx/include -I/p/.phprt/opt",
            ),
            &allow,
            &[],
        );
        assert_eq!(
            found,
            [
                ("-I".to_owned(), "/usr/include/libnl3".to_owned()),
                ("-isystem".to_owned(), "/usr/local/include".to_owned()),
                ("-L".to_owned(), "/usr/lib64".to_owned()),
                ("-I".to_owned(), "/p/.phprt/optx/include".to_owned()),
            ]
        );
    }

    #[test]
    fn leaks_ignore_toolchain_defaults_and_go_build_tmp() {
        let allow = ["/p/.phprt/opt"];
        let ignore = vec![
            "/usr/lib".to_owned(),
            "/usr/lib/gcc/x86_64-redhat-linux/15".to_owned(),
        ];
        let go_tmp = std::env::temp_dir().join("go-build123/b001");
        let orig = args(&format!(
            "-c x.c -L/usr/lib/../lib -L/usr/lib/gcc/x86_64-redhat-linux/15/../../.. \
             -I/usr/local/include -L/usr/lib/foo -I{} -I{}/b177/",
            go_tmp.display(),
            go_tmp.display()
        ));
        let found = leaks(&orig, &allow, &ignore);
        let got: Vec<&str> = found.iter().map(|(_, d)| d.as_str()).collect();
        assert_eq!(got, ["/usr/local/include", "/usr/lib/foo"], "{found:?}");
        // 默认目录探测在宿主可用编译器上返回非空（没有编译器时不强制）。
        let compiler = std::env::var("CC").unwrap_or_else(|_| "gcc".into());
        if std::process::Command::new(&compiler)
            .arg("--version")
            .output()
            .is_ok()
        {
            let dirs = default_search_dirs(&compiler);
            assert!(!dirs.is_empty(), "{compiler}: {dirs:?}");
        }
    }

    #[test]
    fn audit_writes_call_and_leak_logs() {
        let dir = std::env::temp_dir().join(format!("ccwrap-audit-{}", std::process::id()));
        let _ = fs::remove_dir_all(&dir);
        fs::create_dir_all(&dir).unwrap();
        let d = dir.display().to_string();
        let get = env(&[
            (ENV_CC, "/usr/bin/gcc"),
            (ENV_AUDIT_DIR, &d),
            (ENV_AUDIT_ALLOW, "/opt/a"),
            (ENV_AUDIT_NODE, "[deps] x 1"),
        ]);
        let orig = args("-c a.c -I/usr/include/foo");
        let inv = build("gcc", &orig, &get).unwrap();
        audit("gcc", &orig, &inv, &get);
        let clean = args("-c b.c -I/opt/a/include");
        let inv = build("gcc", &clean, &get).unwrap();
        audit("gcc", &clean, &inv, &get);
        let calls = fs::read_to_string(dir.join(CALL_LOG)).unwrap();
        assert_eq!(calls.lines().count(), 2, "{calls}");
        assert!(calls.starts_with("[deps] x 1\tgcc\t"), "{calls}");
        assert!(calls.contains("=> /usr/bin/gcc"), "{calls}");
        let leak = fs::read_to_string(dir.join(LEAK_LOG)).unwrap();
        assert_eq!(leak.lines().count(), 1, "{leak}");
        assert!(
            leak.starts_with("[deps] x 1\t-I/usr/include/foo\t"),
            "{leak}"
        );
        // 没设日志目录：什么都不写。
        let quiet = env(&[(ENV_CC, "/usr/bin/gcc")]);
        let inv = build("gcc", &orig, &quiet).unwrap();
        audit("gcc", &orig, &inv, &quiet);
        let _ = fs::remove_dir_all(&dir);
    }

    #[test]
    fn audit_env_only_when_enabled() {
        let dir = PathBuf::from("/x/ccwrap");
        let mut apply = Apply {
            dir: &dir,
            cc: "gcc",
            cxx: "g++",
            sccache: false,
            audit: None,
        };
        let mut env = BTreeMap::new();
        apply.audit_env(&mut env, "n");
        assert!(env.is_empty());
        apply.audit = Some(Audit {
            dir: "/b/logs/1".into(),
            allow: vec!["/p/opt".into(), "/p/build".into()],
            ignore: vec!["/usr/lib".into()],
        });
        apply.audit_env(&mut env, "[deps] x 1");
        assert_eq!(env[ENV_AUDIT_DIR], "/b/logs/1");
        assert_eq!(env[ENV_AUDIT_ALLOW], "/p/opt:/p/build");
        assert_eq!(env[ENV_AUDIT_IGNORE], "/usr/lib");
        assert_eq!(env[ENV_AUDIT_NODE], "[deps] x 1");
    }

    /// make 4.3 按 PATH 找 `gcc` 时会命中同名目录报 EACCES：PATH 里的 ccwrap 根目录下不能有叫编译器名的子目录。
    #[test]
    fn no_subdir_named_like_a_compiler() {
        for (sub, _) in LINKS {
            assert!(!NAMES.contains(sub), "子目录 {sub} 和编译器同名");
        }
    }

    #[test]
    fn names() {
        assert_eq!(wrapper_name("/x/ccwrap/g++"), Some("g++"));
        assert_eq!(wrapper_name("clang"), Some("clang"));
        assert_eq!(wrapper_name("/usr/bin/phprt"), None);
        assert_eq!(wrapper_name("x86_64-linux-gnu-gcc"), None);
    }

    #[test]
    fn compile_adds_include_and_lto_only() {
        let inv = build("cc", &args("-c foo.c -o foo.o"), full()).unwrap();
        assert_eq!(inv.program, "/usr/bin/gcc");
        assert_eq!(
            inv.args,
            args(
                "-I/opt/a/include -I/opt/b/include -c foo.c -o foo.o -flto=auto -ffat-lto-objects"
            )
        );
    }

    #[test]
    fn link_adds_lib_rpath_and_link_flags_last() {
        let inv = build("c++", &args("-shared a.o -o liba.so"), full()).unwrap();
        assert_eq!(inv.program, "/usr/bin/g++");
        assert_eq!(
            inv.args,
            args(
                "-I/opt/a/include -I/opt/b/include -L/opt/a/lib -shared a.o -o liba.so \
                 -Wl,--disable-new-dtags -Wl,-rpath,/opt/a/lib:/opt/b/lib \
                 -flto=auto -ffat-lto-objects -fuse-ld=bfd"
            )
        );
    }

    #[test]
    fn vcheck_passes_through() {
        for line in [
            "--version",
            "-dumpversion",
            "-print-search-dirs",
            "-print-prog-name=ld -print-libgcc-file-name",
            "",
        ] {
            let inv = build("gcc", &args(line), full()).unwrap();
            assert_eq!(inv.args, args(line), "{line}");
        }
    }

    #[test]
    fn preprocess_and_depfile_are_not_links() {
        for line in ["-E foo.c", "-M foo.c", "-MM foo.c", "-S foo.c"] {
            let inv = build("cc", &args(line), full()).unwrap();
            assert!(
                !inv.args
                    .iter()
                    .any(|a| a.starts_with("-L") || a.contains("rpath")),
                "{line}"
            );
        }
    }

    #[test]
    fn real_compiler_with_launcher() {
        let get = env(&[(ENV_CC, "sccache /usr/bin/clang")]);
        let inv = build("clang", &args("-c x.c"), get).unwrap();
        assert_eq!(inv.program, "sccache");
        assert_eq!(inv.args, args("/usr/bin/clang -c x.c"));
    }

    #[test]
    fn empty_lists_add_nothing() {
        let get = env(&[(ENV_CC, "gcc"), (ENV_RPATH, ""), (ENV_INCLUDE, "")]);
        let inv = build("cc", &args("a.o -o a"), get).unwrap();
        assert_eq!(inv.args, args("a.o -o a"));
    }

    #[test]
    fn missing_real_compiler() {
        assert!(build("cc", &args("-c x.c"), env(&[])).is_none());
        assert!(build("c++", &args("-c x.c"), env(&[(ENV_CC, "gcc")])).is_none());
        assert!(build("cc", &args("-c x.c"), env(&[(ENV_CC, "  ")])).is_none());
    }

    fn fake_bin(root: &Path, names: &[&str]) -> PathBuf {
        let bin = root.join("bin");
        fs::create_dir_all(&bin).unwrap();
        for name in names {
            fs::write(bin.join(name), "").unwrap();
        }
        bin
    }

    #[test]
    fn links_are_laid_out_by_toolchain_and_idempotent() {
        let root = std::env::temp_dir().join(format!("phprt-ccwrap-links-{}", std::process::id()));
        let _ = fs::remove_dir_all(&root);
        let exe = root.join("phprt");
        fs::create_dir_all(&root).unwrap();
        fs::write(&exe, "").unwrap();
        let dir = root.join("ccwrap");
        ensure_links(&dir, &exe).unwrap();
        ensure_links(&dir, &exe).unwrap();
        for rel in [
            "cc",
            "c++",
            "tc-gcc/gcc",
            "tc-gcc/g++",
            "tc-clang/clang",
            "tc-clang/clang++",
        ] {
            assert_eq!(fs::read_link(dir.join(rel)).unwrap(), exe, "{rel}");
        }
        assert!(!dir.join("tc-gcc/clang").exists());
        let _ = fs::remove_dir_all(&root);
    }

    #[test]
    fn apply_moves_lto_and_points_cc_at_wrapper() {
        let root = std::env::temp_dir().join(format!("phprt-ccwrap-apply-{}", std::process::id()));
        let _ = fs::remove_dir_all(&root);
        let bin = fake_bin(&root, &["gcc", "g++", "clang", "clang++"]);
        let dir = root.join("ccwrap");
        let mut env: BTreeMap<String, String> = [
            ("CFLAGS", "-O2 -flto=auto -ffat-lto-objects"),
            ("CXXFLAGS", "-O2 -flto=auto -ffat-lto-objects"),
            ("LDFLAGS", "-L/opt/x/lib -Wl,-rpath,/opt/x/lib -fuse-ld=bfd"),
            ("PATH", &format!("{}:{}", dir.display(), bin.display())),
        ]
        .into_iter()
        .map(|(k, v)| (k.to_owned(), v.to_owned()))
        .collect();
        let apply = Apply {
            dir: &dir,
            cc: "gcc",
            cxx: "g++",
            sccache: false,
            audit: None,
        };
        let mut commands = vec![phprt_build::Cmd::Program {
            program: "cmake".into(),
            args: vec![
                "-DCMAKE_C_COMPILER=gcc".into(),
                "-DCMAKE_CXX_COMPILER=/abs/g++".into(),
            ],
        }];
        apply.apply(&mut env, &mut commands);
        assert_eq!(env["CFLAGS"], "-O2");
        assert_eq!(env["CXXFLAGS"], "-O2");
        assert_eq!(env["LDFLAGS"], "-L/opt/x/lib -Wl,-rpath,/opt/x/lib");
        assert_eq!(env[ENV_COMPILE], "-flto=auto -ffat-lto-objects");
        assert_eq!(env[ENV_LINK], "-fuse-ld=bfd");
        assert_eq!(env[ENV_CC], bin.join("gcc").display().to_string());
        assert_eq!(env["CC"], dir.join("tc-gcc/gcc").display().to_string());
        assert_eq!(env["CXX"], dir.join("tc-gcc/g++").display().to_string());
        assert!(env["PATH"].starts_with(&format!(
            "{}:{}:",
            dir.display(),
            dir.join("tc-gcc").display()
        )));
        let phprt_build::Cmd::Program { args, .. } = &commands[0] else {
            unreachable!()
        };
        assert_eq!(
            args[0],
            format!("-DCMAKE_C_COMPILER={}", dir.join("tc-gcc/gcc").display())
        );
        assert_eq!(args[1], "-DCMAKE_CXX_COMPILER=/abs/g++");
        let _ = fs::remove_dir_all(&root);
    }

    #[test]
    fn apply_puts_sccache_inside_and_keeps_clang_family() {
        let root =
            std::env::temp_dir().join(format!("phprt-ccwrap-sccache-{}", std::process::id()));
        let _ = fs::remove_dir_all(&root);
        let bin = fake_bin(&root, &["clang", "clang++"]);
        let dir = root.join("ccwrap");
        let mut env: BTreeMap<String, String> = [
            ("CC", "sccache clang"),
            ("PATH", &bin.display().to_string()),
        ]
        .into_iter()
        .map(|(k, v)| (k.to_owned(), v.to_owned()))
        .collect();
        let apply = Apply {
            dir: &dir,
            cc: "gcc",
            cxx: "clang++",
            sccache: false,
            audit: None,
        };
        apply.apply(&mut env, &mut []);
        assert_eq!(
            env[ENV_CC],
            format!("sccache {}", bin.join("clang").display())
        );
        assert_eq!(env["CC"], dir.join("tc-clang/clang").display().to_string());
        assert_eq!(env[ENV_CXX], bin.join("clang++").display().to_string());
        assert!(!env["PATH"].contains("/gcc"));
        let _ = fs::remove_dir_all(&root);
    }

    #[test]
    fn apply_skips_missing_compiler() {
        let root = std::env::temp_dir().join(format!("phprt-ccwrap-miss-{}", std::process::id()));
        let _ = fs::remove_dir_all(&root);
        let bin = fake_bin(&root, &["gcc"]);
        let dir = root.join("ccwrap");
        let mut env: BTreeMap<String, String> = [("PATH".to_owned(), bin.display().to_string())]
            .into_iter()
            .collect();
        let apply = Apply {
            dir: &dir,
            cc: "gcc",
            cxx: "g++",
            sccache: true,
            audit: None,
        };
        apply.apply(&mut env, &mut []);
        assert_eq!(
            env[ENV_CC],
            format!("sccache {}", bin.join("gcc").display())
        );
        assert!(!env.contains_key("CXX"));
        assert!(!env.contains_key(ENV_CXX));
        let _ = fs::remove_dir_all(&root);
    }

    #[test]
    fn take_paths_moves_phprt_dirs_and_cmake_rpath() {
        let mut env: BTreeMap<String, String> = [
            ("CPPFLAGS", "-I/opt/a/include -DX -I/opt/b/include"),
            (
                "LDFLAGS",
                "-L/opt/a/lib -L/opt/b/lib -Wl,--disable-new-dtags -Wl,-rpath,/opt/a/lib:/opt/b/lib -Wl,-z,now",
            ),
        ]
        .into_iter()
        .map(|(k, v)| (k.to_owned(), v.to_owned()))
        .collect();
        let mut commands = vec![phprt_build::Cmd::Program {
            program: "cmake".into(),
            args: vec![
                "-DCMAKE_SHARED_LINKER_FLAGS=-fuse-ld=bfd -Wl,--disable-new-dtags -Wl,-rpath,/opt/a/lib".into(),
                "-DFOO=1".into(),
            ],
        }];
        take_paths(&mut env, &mut commands);
        assert_eq!(env["CPPFLAGS"], "-DX");
        assert_eq!(env["LDFLAGS"], "-Wl,-z,now");
        assert_eq!(env[ENV_INCLUDE], "/opt/a/include:/opt/b/include");
        assert_eq!(env[ENV_LIB], "/opt/a/lib:/opt/b/lib");
        assert_eq!(env[ENV_RPATH], "/opt/a/lib:/opt/b/lib");
        let phprt_build::Cmd::Program { args, .. } = &commands[0] else {
            unreachable!()
        };
        assert_eq!(args[0], "-DCMAKE_SHARED_LINKER_FLAGS=-fuse-ld=bfd");
        assert_eq!(args[1], "-DFOO=1");
    }

    fn node(kind: crate::recipe::Kind) -> crate::recipe::Target {
        crate::recipe::Target {
            name: "x".into(),
            kind,
            ..Default::default()
        }
    }

    #[test]
    fn decide_table() {
        use crate::recipe::Kind;
        let t = node(Kind::Dep);
        let r = Some(RecipeCcwrap::Required);
        let f = Some(RecipeCcwrap::Forbidden);
        let got = |c, on| {
            let d = decide(&t, on, c, &FlowRules::default()).unwrap();
            (d.wrapper, d.note.is_some())
        };
        assert_eq!(got(None, true), (true, false));
        assert_eq!(got(None, false), (false, false));
        assert_eq!(got(r, true), (true, false));
        assert_eq!(got(r, false), (true, true));
        assert_eq!(got(f, true), (false, true));
        assert_eq!(got(f, false), (false, false));
    }

    #[test]
    fn decide_tool_prebuilt_and_meson() {
        use crate::recipe::Kind;
        let none = FlowRules::default();
        assert!(
            !decide(&node(Kind::Tool), true, None, &none)
                .unwrap()
                .wrapper
        );
        let mut pre = node(Kind::Dep);
        pre.prebuilt = true;
        assert!(!decide(&pre, true, None, &none).unwrap().wrapper);
        let mut meson = node(Kind::Dep);
        meson.build = Some(crate::flow::BuildFlow::Meson(
            serde_json::from_str("{}").unwrap(),
        ));
        // 没有 [flow.meson.ccwrap]：meson 节点只走环境变量，required 报错。
        let d = decide(&meson, true, None, &none).unwrap();
        assert!(!d.wrapper && d.note.is_none());
        assert!(decide(&meson, true, Some(RecipeCcwrap::Required), &none).is_err());
        assert_eq!(meson_tool_feature(&meson, &d, &none), None);
        // 有规则：和其他 Flow 一样按默认 / 约束推导；走 wrapper 时要 meson 带 keep_rpath。
        let rules = FlowRules {
            meson_tool_feature: Some("keep_rpath".into()),
        };
        let d = decide(&meson, true, None, &rules).unwrap();
        assert!(d.wrapper);
        assert_eq!(meson_tool_feature(&meson, &d, &rules), Some("keep_rpath"));
        let d = decide(&meson, true, Some(RecipeCcwrap::Forbidden), &rules).unwrap();
        assert!(!d.wrapper);
        assert_eq!(meson_tool_feature(&meson, &d, &rules), None);
        let d = decide(&node(Kind::Dep), true, None, &rules).unwrap();
        assert_eq!(meson_tool_feature(&node(Kind::Dep), &d, &rules), None);
    }

    #[test]
    fn defaults_scope_by_kind() {
        use crate::recipe::Kind;
        let d = Defaults {
            build_environment: false,
            product: true,
            flows: FlowRules::default(),
        };
        assert!(!d.for_kind(Kind::Dep));
        assert!(d.for_kind(Kind::Product));
        assert!(d.for_kind(Kind::Component));
        assert!(Defaults::default().build_environment && Defaults::default().product);
    }

    #[test]
    fn merge_constraints_conflict() {
        let r = Some(RecipeCcwrap::Required);
        let f = Some(RecipeCcwrap::Forbidden);
        assert_eq!(
            merge_constraints([("a".into(), None), ("b".into(), r)]).unwrap(),
            r
        );
        assert_eq!(
            merge_constraints([("a".into(), f), ("b".into(), None)]).unwrap(),
            f
        );
        assert_eq!(merge_constraints([("a".into(), None)]).unwrap(), None);
        let err = merge_constraints([("product:php".into(), r), ("component:x".into(), f)])
            .unwrap_err()
            .to_string();
        assert!(
            err.contains("product:php") && err.contains("component:x"),
            "{err}"
        );
    }
}
