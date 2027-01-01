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
    let err = Command::new(&inv.program).args(&inv.args).exec();
    eprintln!("phprt {name}: 跑不起来 {}: {err}", inv.program);
    std::process::exit(127);
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::collections::BTreeMap;

    fn env(pairs: &[(&str, &str)]) -> impl Fn(&str) -> Option<String> {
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
}
