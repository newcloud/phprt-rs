//! Clang 编译器族选择、Bundle 偏好、状态持久化与构建注入的端到端回归。

use std::fs;
use std::os::unix::fs::PermissionsExt;
use std::path::{Path, PathBuf};
use std::process::Command;

use serde_json::Value;

fn repo() -> PathBuf {
    PathBuf::from(env!("CARGO_MANIFEST_DIR"))
}

fn write(root: &Path, rel: &str, content: &str) {
    let path = root.join(rel);
    fs::create_dir_all(path.parent().unwrap()).unwrap();
    fs::write(path, content).unwrap();
}

fn fake_compiler(path: &Path, family: &str) {
    let script = format!(
        r#"#!/bin/sh
case "$(basename "$0")" in
  *++*) name_cxx=1 ;;
  *) name_cxx=0 ;;
esac
case "$1" in
  --version)
    if [ "{family}" = "clang" ]; then echo "clang version 21.1.8"; else echo "gcc (GCC) 15.3.1"; fi
    exit 0
    ;;
  -dumpmachine) echo "x86_64-test-linux-gnu"; exit 0 ;;
esac
out=""
while [ "$#" -gt 0 ]; do
  if [ "$1" = "-o" ]; then shift; out="$1"; fi
  shift
done
[ -n "$out" ] && : > "$out"
exit 0
"#,
        family = family
    );
    fs::write(path, script).unwrap();
    fs::set_permissions(path, fs::Permissions::from_mode(0o755)).unwrap();
}

fn fixture(name: &str, toolchain: &str, platform_lto: bool) -> Fixture {
    fixture_with(
        name,
        toolchain,
        platform_lto,
        r#"toolchain = toolchain(gcc = [toolchain_range(min = "1")], gxx = [toolchain_range(min = "1")]),"#,
    )
}

fn fixture_with(name: &str, toolchain: &str, platform_lto: bool, decl: &str) -> Fixture {
    let root = std::env::temp_dir().join(format!(
        "phprt-compiler-policy-{name}-{}",
        std::process::id()
    ));
    let _ = fs::remove_dir_all(&root);
    fs::create_dir_all(root.join("packages")).unwrap();
    for file in [
        "defs.star",
        "toolchain.toml",
        "buildflow.toml",
        "images.toml",
    ] {
        fs::copy(
            repo().join("packages").join(file),
            root.join("packages").join(file),
        )
        .unwrap();
    }
    // 这些用例只测编译器 / LTO，不测 rpath：安装期工具为空，不要求宿主有 patchelf。
    write(&root, "packages/install-tools.toml", "tools = []\n");
    write(
        &root,
        "bundles/platform/fedora43.toml",
        &format!(
            "name = \"fedora43\"\ndefault = true\n\n[toolchain]\n{toolchain}\n\n[toolchain.lto]\nenabled = {platform_lto}\n"
        ),
    );
    write(
        &root,
        "packages/product/demo-1-0/package.toml",
        "schema = 1\nkind = \"product\"\nname = \"demo\"\nseries = \"1.0\"\nversion = \"1.0.0\"\nrecipe = \"demo.star\"\n\n[component_recipes]\nextra = \"extra.star\"\n",
    );
    write(
        &root,
        "packages/product/demo-1-0/extra.star",
        r#"def target(ctx):
    return component(
        modes = ["shared"],
        desc = "compiler fixture extra component",
    )
TARGET = target
"#,
    );
    write(
        &root,
        "packages/product/demo-1-0/demo.star",
        &r#"PROFILE = product_profile(
    tools = ["sh"],
    audit = "none",
    modes = {
        "shared": mode(strategy = "standalone", steps = ["true"], artifacts = ["lib/{name}.so"]),
    },
    defaults = {"bundled": "shared", "external": "shared"},
)
TARGET = product(
    @DECL@
    build = script(
        make = [
            "mkdir -p {prefix}/bin",
            "printf '%s' \"$CC\" > {prefix}/cc",
            "printf '%s' \"$CXX\" > {prefix}/cxx",
            "printf '%s' \"$CFLAGS\" > {prefix}/cflags",
            "printf '%s' \"$AR $RANLIB $NM\" > {prefix}/binutils",
            "printf '%s' \"$LDFLAGS\" > {prefix}/ldflags",
            "touch {prefix}/bin/demo",
        ],
    ),
    artifacts = ["bin/demo"],
    profile = PROFILE,
    desc = "compiler fixture",
)
"#
        .replace("@DECL@", decl),
    );
    write(
        &root,
        "bundles/product/demo/demo@1.0.toml",
        // 这里测环境变量路径（CC / CFLAGS / LDFLAGS 里看得到注入）；wrapper 路径见 tests/ccwrap_policy.rs。
        "[product]\nproduct = \"demo\"\nseries = \"1.0\"\npackage_name = \"demo\"\ntag = \"default\"\n\n[product_build.ccwrap]\nenabled = false\n",
    );
    let bin = root.join("bin");
    fs::create_dir_all(&bin).unwrap();
    for (name, family) in [
        ("clang", "clang"),
        ("clang++", "clang"),
        ("gcc", "gcc"),
        ("g++", "gcc"),
    ] {
        fake_compiler(&bin.join(name), family);
    }
    // --toolchain clang 自带 lld：假 ld.lld 只需能跑 --version。
    let lld = bin.join("ld.lld");
    fs::write(
        &lld,
        "#!/bin/sh\necho 'LLD 21.1.8 (compatible with GNU linkers)'\n",
    )
    .unwrap();
    fs::set_permissions(&lld, fs::Permissions::from_mode(0o755)).unwrap();
    Fixture { root }
}

struct Fixture {
    root: PathBuf,
}

impl Drop for Fixture {
    fn drop(&mut self) {
        let _ = fs::remove_dir_all(&self.root);
    }
}

impl Fixture {
    /// 宿主 PATH 换成一个目录：里面是宿主 PATH 上除 `hide` 以外所有命令的软链接。
    /// 用来模拟「宿主没有某条命令」，不受本机装没装它影响。
    fn hide_host_commands(&self, hide: &[&str]) {
        let dir = self.root.join("hostbin");
        fs::create_dir_all(&dir).unwrap();
        for entry in std::env::var("PATH")
            .unwrap_or_default()
            .split(':')
            .filter_map(|d| fs::read_dir(d).ok())
            .flatten()
            .flatten()
        {
            let name = entry.file_name();
            if hide.iter().any(|h| name == *h) {
                continue;
            }
            let _ = std::os::unix::fs::symlink(entry.path(), dir.join(&name));
        }
        fs::write(self.root.join("host-path"), dir.display().to_string()).unwrap();
    }

    fn run(&self, args: &[&str]) -> std::process::Output {
        let host = fs::read_to_string(self.root.join("host-path"))
            .unwrap_or_else(|_| std::env::var("PATH").unwrap_or_default());
        let path = format!("{}:{host}", self.root.join("bin").display());
        Command::new(env!("CARGO_BIN_EXE_phprt"))
            .arg("--root")
            .arg(&self.root)
            .args(args)
            .env("PATH", path)
            .output()
            .expect("启动 phprt")
    }

    fn ok(&self, args: &[&str]) -> String {
        let out = self.run(args);
        assert!(
            out.status.success(),
            "phprt {} 失败：\n{}\n{}",
            args.join(" "),
            String::from_utf8_lossy(&out.stdout),
            String::from_utf8_lossy(&out.stderr)
        );
        format!(
            "{}{}",
            String::from_utf8_lossy(&out.stdout),
            String::from_utf8_lossy(&out.stderr)
        )
    }

    fn fail(&self, args: &[&str]) -> String {
        let out = self.run(args);
        assert!(
            !out.status.success(),
            "phprt {} 应该失败：\n{}",
            args.join(" "),
            String::from_utf8_lossy(&out.stdout)
        );
        String::from_utf8_lossy(&out.stderr).into_owned()
    }

    fn plan_json(&self, extra: &[&str]) -> Value {
        let mut args = vec!["plan", "demo@1.0", "--json"];
        args.extend_from_slice(extra);
        serde_json::from_str(&self.ok(&args)).unwrap()
    }

    fn install(&self, extra: &[&str]) -> String {
        let mut args = vec![
            "install",
            "demo@1.0",
            "--offline",
            "--ui",
            "plain",
            "--no-lto",
            "--no-lto-build-environment",
        ];
        args.extend_from_slice(extra);
        self.ok(&args)
    }

    fn state(&self) -> Value {
        let text = fs::read_to_string(self.root.join(".phprt/demo-1.0/state.json")).unwrap();
        serde_json::from_str(&text).unwrap()
    }

    fn artifact(&self, name: &str) -> String {
        fs::read_to_string(self.root.join(".phprt/demo-1.0.0").join(name)).unwrap()
    }
}

#[test]
fn cli_toolchain_selects_clang_and_injects_cc_cxx() {
    let f = fixture("cli", "", false);
    let plan = f.plan_json(&["--toolchain", "clang"]);
    assert_eq!(plan["toolchain"]["family"], "clang", "{plan}");
    assert_eq!(plan["toolchain"]["source"], "cli", "{plan}");
    assert_eq!(plan["toolchain"]["cc"], "clang", "{plan}");
    assert_eq!(plan["toolchain"]["cxx"], "clang++", "{plan}");
    assert_eq!(plan["toolchain"]["gcc"], "21.1.8", "{plan}");

    f.install(&["--toolchain", "clang"]);
    assert_eq!(f.artifact("cc"), "clang");
    assert_eq!(f.artifact("cxx"), "clang++");
    assert_eq!(f.state()["compiler"]["family"], "clang");
    assert_eq!(f.state()["compiler"]["source"], "cli");

    // 后续命令沿用 state 中记录的编译器族。
    let scheme = f.ok(&["scheme", "demo@1.0"]);
    assert!(scheme.contains("--toolchain clang"), "{scheme}");
    let plan = f.plan_json(&[]);
    assert_eq!(plan["toolchain"]["family"], "clang", "{plan}");
    assert_eq!(plan["toolchain"]["source"], "state", "{plan}");

    // 已安装实例切换编译器族必须显式重装。
    let err = f.fail(&["install", "demo@1.0", "--toolchain", "gcc", "--offline"]);
    assert!(
        err.contains("--reinstall") || err.contains("--reset"),
        "{err}"
    );
    f.install(&["--toolchain", "gcc", "--reinstall"]);
    assert_eq!(f.artifact("cc"), "gcc");
    assert_eq!(f.state()["compiler"]["family"], "gcc");
    let scheme = f.ok(&["scheme", "demo@1.0"]);
    assert!(scheme.contains("--toolchain gcc"), "{scheme}");
}

#[test]
fn bundle_compiler_preference_and_host_missing_report() {
    let f = fixture(
        "bundle",
        "compiler = \"clang\"\ncompiler_fallback = [\"gcc\"]\n",
        false,
    );
    let plan = f.plan_json(&["--no-lto", "--no-lto-build-environment"]);
    assert_eq!(plan["toolchain"]["family"], "clang", "{plan}");
    assert_eq!(plan["toolchain"]["source"], "bundle", "{plan}");
    // 未知族给出可用族清单。
    let unknown = fixture("unknown", "", false);
    let err = unknown.fail(&["plan", "demo@1.0", "--toolchain", "bogus"]);
    assert!(err.contains("未知编译器族 bogus"), "{err}");
    assert!(err.contains("clang") && err.contains("gcc"), "{err}");

    f.install(&[]);
    assert_eq!(f.artifact("cc"), "clang");
    assert_eq!(f.state()["compiler"]["family"], "clang");
    assert_eq!(f.state()["compiler"]["source"], "bundle");
}

#[test]
fn clang_lto_without_llvmgold_is_rejected() {
    // 用户显式选 bfd 时才走 LLVMgold；缺插件报错。
    let f = fixture("lto", "", true);
    let err = f.fail(&[
        "plan",
        "demo@1.0",
        "--toolchain",
        "clang",
        "--linker",
        "bfd",
    ]);
    assert!(err.contains("LLVMgold.so"), "{err}");
    assert!(err.contains("--no-lto-build-environment"), "{err}");
    let plan = f.plan_json(&[
        "--toolchain",
        "clang",
        "--linker",
        "bfd",
        "--no-lto-build-environment",
    ]);
    assert_eq!(plan["toolchain"]["family"], "clang", "{plan}");
}

#[test]
fn clang_lto_injects_thin_flags_into_compile_and_link() {
    let f = fixture("clang-lto", "", true);
    // 假 clang 能给出 LLVMgold.so 路径；冒烟测试由脚本的 -o 分支产出文件。
    let plugin = f.root.join("LLVMgold.so");
    fs::write(&plugin, "plugin").unwrap();
    let clang = f.root.join("bin/clang");
    let text = fs::read_to_string(&clang).unwrap();
    fs::write(
        &clang,
        text.replace(
            "  -dumpmachine)",
            &format!(
                "  -print-file-name=LLVMgold.so) echo \"{}\"; exit 0 ;;\n  -dumpmachine)",
                plugin.display()
            ),
        ),
    )
    .unwrap();
    let plan = f.plan_json(&["--toolchain", "clang", "--linker", "bfd", "--lto"]);
    let lto = &plan["lto"]["product"];
    assert_eq!(lto["family"], "clang", "{plan}");
    assert!(
        lto["plugin"].as_str().unwrap().starts_with("LLVMgold.so#"),
        "{plan}"
    );
    f.ok(&[
        "install",
        "demo@1.0",
        "--offline",
        "--ui",
        "plain",
        "--toolchain",
        "clang",
        "--linker",
        "bfd",
        "--lto",
    ]);
    let cflags = f.artifact("cflags");
    assert!(cflags.contains("-flto=thin"), "{cflags}");
    let ldflags = f.artifact("ldflags");
    assert!(ldflags.contains("-flto=thin"), "{ldflags}");
    assert!(ldflags.contains("-fuse-ld=bfd"), "{ldflags}");
    assert_eq!(f.artifact("binutils"), "llvm-ar llvm-ranlib llvm-nm");
}

#[test]
fn missing_clang_commands_are_reported_for_install_hint() {
    let f = fixture("missing", "", false);
    let path = f.root.join("packages/toolchain.toml");
    let text = fs::read_to_string(&path).unwrap();
    fs::write(
        &path,
        text.replace("cc       = \"clang\"", "cc       = \"missing-clang\"")
            .replace("cxx      = \"clang++\"", "cxx      = \"missing-clangxx\""),
    )
    .unwrap();
    let plan = f.plan_json(&[
        "--toolchain",
        "clang",
        "--no-lto",
        "--no-lto-build-environment",
    ]);
    let missing = plan["host_commands"]["missing"].as_array().unwrap();
    assert!(missing.iter().any(|item| item == "missing-clang"), "{plan}");
    assert!(
        missing.iter().any(|item| item == "missing-clangxx"),
        "{plan}"
    );
    let err = f.fail(&[
        "install",
        "demo@1.0",
        "--offline",
        "--toolchain",
        "clang",
        "--no-lto",
        "--no-lto-build-environment",
    ]);
    assert!(err.contains("missing-clang"), "{err}");
    assert!(err.contains("missing-clangxx"), "{err}");
}

#[test]
fn missing_clang_with_lto_reports_missing_command_not_disable_guidance() {
    let f = fixture("missing-lto", "", true);
    let path = f.root.join("packages/toolchain.toml");
    let text = fs::read_to_string(&path).unwrap();
    fs::write(
        &path,
        text.replace("cc       = \"clang\"", "cc       = \"missing-clang\"")
            .replace("cxx      = \"clang++\"", "cxx      = \"missing-clangxx\""),
    )
    .unwrap();
    // 缺的是编译器命令：报缺命令，不提示关 LTO。
    let err = f.fail(&["plan", "demo@1.0", "--toolchain", "clang"]);
    assert!(err.contains("宿主缺少构建命令"), "{err}");
    assert!(err.contains("missing-clang"), "{err}");
    assert!(err.contains("missing-clangxx"), "{err}");
    assert!(!err.contains("--no-lto"), "{err}");
}

#[test]
fn clang_smoke_failure_is_not_hidden_by_lto_error() {
    let f = fixture("smoke-failure-lto", "", true);
    let path = f.root.join("bin/clang");
    fs::write(
        &path,
        r#"#!/bin/sh
case "$1" in
  --version) echo "clang version 21.1.8"; exit 0 ;;
  -dumpmachine) echo "x86_64-test-linux-gnu"; exit 0 ;;
esac
echo "fatal: missing libstdc++ headers" >&2
exit 1
"#,
    )
    .unwrap();
    fs::set_permissions(&path, fs::Permissions::from_mode(0o755)).unwrap();
    let err = f.fail(&["plan", "demo@1.0", "--toolchain", "clang"]);
    assert!(err.contains("选定编译器当前不可用"), "{err}");
    assert!(err.contains("missing libstdc++ headers"), "{err}");
}

#[test]
fn add_before_install_persists_selected_toolchain() {
    let f = fixture("add-toolchain", "", false);
    let err = f.fail(&[
        "add",
        "demo@1.0",
        "extra=mode:shared",
        "--offline",
        "--toolchain",
        "bogus",
    ]);
    assert!(err.contains("未知编译器族 bogus"), "{err}");
    f.ok(&[
        "add",
        "demo@1.0",
        "extra=mode:shared",
        "--offline",
        "--toolchain",
        "gcc",
    ]);
    assert_eq!(f.state()["compiler"]["family"], "gcc");
    // 方案已存在时的提前返回也要保存本次编译器选择变化。
    f.ok(&[
        "add",
        "demo@1.0",
        "extra=mode:shared",
        "--offline",
        "--toolchain",
        "clang",
    ]);
    assert_eq!(f.state()["compiler"]["family"], "clang");
    assert_eq!(f.state()["compiler"]["source"], "cli");
    let scheme = f.ok(&["scheme", "demo@1.0"]);
    assert!(scheme.contains("--toolchain clang"), "{scheme}");
}

#[test]
fn clang_injects_llvm_binutils_and_clang_band_flags() {
    let f = fixture_with(
        "llvm-binutils",
        "",
        false,
        r#"toolchain = toolchain(
        gcc = [toolchain_range(min = "1", cflags = "-DGCC_BAND")],
        gxx = [toolchain_range(min = "1")],
        clang = [toolchain_range(min = "15", cflags = "-DCLANG_BAND")],
    ),"#,
    );
    f.install(&["--toolchain", "clang"]);
    assert_eq!(f.artifact("binutils"), "llvm-ar llvm-ranlib llvm-nm");
    let cflags = f.artifact("cflags");
    assert!(cflags.contains("-DCLANG_BAND"), "{cflags}");
    assert!(!cflags.contains("-DGCC_BAND"), "{cflags}");
    assert_eq!(f.state()["compiler"]["binutils"], "llvm");
    assert_eq!(f.state()["strip"]["product"]["tool"], "llvm");

    f.install(&["--toolchain", "gcc", "--reinstall"]);
    assert_eq!(f.artifact("binutils"), "ar ranlib nm");
    let cflags = f.artifact("cflags");
    assert!(cflags.contains("-DGCC_BAND"), "{cflags}");
    assert!(!cflags.contains("-DCLANG_BAND"), "{cflags}");
    assert_eq!(f.state()["strip"]["product"]["tool"], "gnu");
}

#[test]
fn clang_band_outside_range_is_rejected() {
    let f = fixture_with(
        "clang-band",
        "",
        false,
        r#"toolchain = toolchain(gcc = [toolchain_range(min = "1")], clang = [toolchain_range(min = "99")]),"#,
    );
    let err = f.fail(&["plan", "demo@1.0", "--toolchain", "clang"]);
    assert!(err.contains("clang 档位"), "{err}");
}

#[test]
fn compiler_conflict_rejects_cli_and_skips_bundle_candidate() {
    let decl =
        r#"compiler_conflicts = [compiler_conflict("clang", reason = "上游只用 GCC 验证")],"#;
    let f = fixture_with("conflict-cli", "", false, decl);
    let err = f.fail(&["plan", "demo@1.0", "--toolchain", "clang"]);
    assert!(err.contains("product:demo"), "{err}");
    assert!(err.contains("不兼容 clang"), "{err}");
    assert!(err.contains("上游只用 GCC 验证"), "{err}");
    let plan = f.plan_json(&["--toolchain", "gcc"]);
    assert_eq!(plan["toolchain"]["family"], "gcc", "{plan}");

    let b = fixture_with(
        "conflict-bundle",
        "compiler = \"clang\"\ncompiler_fallback = [\"gcc\"]\n",
        false,
        decl,
    );
    let plan = b.plan_json(&[]);
    assert_eq!(plan["toolchain"]["family"], "gcc", "{plan}");
    assert_eq!(plan["toolchain"]["source"], "bundle", "{plan}");

    let only = fixture_with(
        "conflict-bundle-only",
        "compiler = \"clang\"\n",
        false,
        decl,
    );
    let err = only.fail(&["plan", "demo@1.0"]);
    assert!(err.contains("不兼容 clang"), "{err}");
}

#[test]
fn compiler_conflict_requires_reason() {
    let f = fixture_with(
        "conflict-reason",
        "",
        false,
        r#"compiler_conflicts = [compiler_conflict("clang")],"#,
    );
    let err = f.fail(&["plan", "demo@1.0"]);
    assert!(err.contains("必须写 reason"), "{err}");
}

#[test]
fn tool_build_without_host_gcc_is_reported_as_missing() {
    let f = fixture_with(
        "no-host-gcc",
        "",
        false,
        r#"toolchain = toolchain(gcc = [toolchain_range(min = "1")]),"#,
    );
    // 一个要从源码构建的工具；产品要求它，宿主没有同名命令。
    write(
        &f.root,
        "packages/tools/demotool/package.toml",
        "schema = 1\nkind = \"tool\"\nname = \"demotool\"\nrecipe = \"demotool.star\"\n",
    );
    write(
        &f.root,
        "packages/tools/demotool/source.toml",
        "[versions.\"1.0\"]\nartifacts = [{ version = \"1.0.0\", url = \"https://example.invalid/demotool-1.0.0.tar.gz\", sha256 = \"0000000000000000000000000000000000000000000000000000000000000000\" }]\n",
    );
    write(
        &f.root,
        "packages/tools/demotool/demotool.star",
        "TARGET = tool_target(build = script(make = [\"true\"]), artifacts = [\"bin/demotool\"], desc = \"fixture tool\")\n",
    );
    let star = f.root.join("packages/product/demo-1-0/demo.star");
    let text = fs::read_to_string(&star).unwrap();
    fs::write(
        &star,
        text.replace("tools = [\"sh\"],", "tools = [\"sh\", \"demotool\"],"),
    )
    .unwrap();
    // 只保留 sh 等基础命令，去掉 fixture 的 gcc / g++，模拟只装了 clang 的构建环境。
    fs::remove_file(f.root.join("bin/gcc")).unwrap();
    fs::remove_file(f.root.join("bin/g++")).unwrap();
    let sys = f.root.join("sysbin");
    fs::create_dir_all(&sys).unwrap();
    for name in [
        "sh",
        "uname",
        "llvm-ar",
        "llvm-ranlib",
        "llvm-nm",
        "llvm-strip",
    ] {
        for dir in ["/usr/bin", "/bin"] {
            let src = Path::new(dir).join(name);
            if src.exists() {
                let _ = std::os::unix::fs::symlink(&src, sys.join(name));
                break;
            }
        }
    }
    let path = format!("{}:{}", f.root.join("bin").display(), sys.display());
    let out = Command::new(env!("CARGO_BIN_EXE_phprt"))
        .arg("--root")
        .arg(&f.root)
        .args(["plan", "demo@1.0", "--json", "--toolchain", "clang"])
        .env("PATH", path)
        .env_remove("CC")
        .output()
        .unwrap();
    let text = String::from_utf8_lossy(&out.stdout);
    assert!(
        out.status.success(),
        "{text}\n{}",
        String::from_utf8_lossy(&out.stderr)
    );
    let plan: Value = serde_json::from_str(&text).unwrap();
    let missing = plan["host_commands"]["missing"].as_array().unwrap();
    assert!(missing.iter().any(|item| item == "gcc"), "{plan}");
}

#[test]
fn recipe_ctx_compiler_follows_selected_family_and_bundle_fallback() {
    let decl = r#"profile = extend_profile(PROFILE, env = {"CFLAGS": "-DCTX_" + ctx["compiler"].upper()}),"#;
    let f = fixture_with("ctx-compiler", "", false, decl);
    let star = f.root.join("packages/product/demo-1-0/demo.star");
    let text = fs::read_to_string(&star).unwrap();
    // fixture 的 TARGET 是常量；改成 target(ctx) 才能读 ctx，同时去掉重复的 profile。
    let text = text
        .replace("TARGET = product(", "def target(ctx):\n  return product(")
        .replace("    profile = PROFILE,\n", "")
        + "TARGET = target\n";
    fs::write(&star, text).unwrap();
    f.install(&["--toolchain", "clang"]);
    assert!(
        f.artifact("cflags").contains("-DCTX_CLANG"),
        "{}",
        f.artifact("cflags")
    );
    f.install(&["--toolchain", "gcc", "--reinstall"]);
    assert!(
        f.artifact("cflags").contains("-DCTX_GCC"),
        "{}",
        f.artifact("cflags")
    );

    // Bundle 首选 clang 与冲突声明冲突，回退到 gcc：recipe 按实际族 gcc 重新求值。
    let b = fixture_with(
        "ctx-compiler-fallback",
        "compiler = \"clang\"\ncompiler_fallback = [\"gcc\"]\n",
        false,
        &format!(
            r#"{decl} compiler_conflicts = [compiler_conflict("clang", reason = "fixture")],"#
        ),
    );
    let star = b.root.join("packages/product/demo-1-0/demo.star");
    let text = fs::read_to_string(&star).unwrap();
    let text = text
        .replace("TARGET = product(", "def target(ctx):\n  return product(")
        .replace("    profile = PROFILE,\n", "")
        + "TARGET = target\n";
    fs::write(&star, text).unwrap();
    b.install(&[]);
    assert!(
        b.artifact("cflags").contains("-DCTX_GCC"),
        "{}",
        b.artifact("cflags")
    );
    assert_eq!(b.state()["compiler"]["family"], "gcc");
}

#[test]
fn clang_lto_with_lld_does_not_need_llvmgold() {
    // --toolchain clang 不写 --linker 就用自带的 lld；假 clang 不提供 LLVMgold.so。
    let f = fixture("clang-lto-lld", "", true);
    let plan = f.plan_json(&["--toolchain", "clang", "--lto"]);
    assert_eq!(plan["linker"]["value"], "lld", "{plan}");
    assert_eq!(plan["linker"]["source"], "toolchain", "{plan}");
    assert_eq!(plan["linker"]["strength"], "requirement", "{plan}");
    assert_eq!(plan["lto"]["product"]["family"], "clang", "{plan}");
    assert_eq!(plan["lto"]["product"]["plugin"], "lld", "{plan}");
    f.ok(&[
        "install",
        "demo@1.0",
        "--offline",
        "--ui",
        "plain",
        "--toolchain",
        "clang",
        "--lto",
    ]);
    let ldflags = f.artifact("ldflags");
    assert!(ldflags.contains("-fuse-ld=lld"), "{ldflags}");
    assert!(ldflags.contains("-flto=thin"), "{ldflags}");
}

#[test]
fn clang_toolchain_requires_lld_and_does_not_fall_back() {
    // bundle 偏好 system，也不能让 clang 退回 GNU ld；缺 ld.lld 报缺命令。
    let f = fixture("clang-no-lld", "", false);
    fs::remove_file(f.root.join("bin/ld.lld")).unwrap();
    f.hide_host_commands(&["ld.lld"]);
    let err = f.fail(&[
        "install",
        "demo@1.0",
        "--offline",
        "--ui",
        "plain",
        "--no-lto",
        "--no-lto-build-environment",
        "--toolchain",
        "clang",
    ]);
    assert!(err.contains("ld.lld"), "{err}");
    // 开 LTO 时同样报缺命令和装包方法，不提示「指定 --linker / 关闭 LTO」。
    let lto = fixture("clang-no-lld-lto", "", true);
    fs::remove_file(lto.root.join("bin/ld.lld")).unwrap();
    lto.hide_host_commands(&["ld.lld"]);
    let err = lto.fail(&["plan", "demo@1.0", "--toolchain", "clang", "--lto"]);
    assert!(err.contains("宿主缺少构建命令：ld.lld"), "{err}");
    assert!(!err.contains("--no-lto"), "{err}");
    // gcc 自带 bfd；--linker 可以强制换组合。
    let plan = f.plan_json(&[
        "--toolchain",
        "gcc",
        "--no-lto",
        "--no-lto-build-environment",
    ]);
    assert_eq!(plan["linker"]["value"], "bfd", "{plan}");
    assert_eq!(plan["linker"]["source"], "toolchain", "{plan}");
    let plan = f.plan_json(&[
        "--toolchain",
        "gcc",
        "--linker",
        "system",
        "--no-lto",
        "--no-lto-build-environment",
    ]);
    assert_eq!(plan["linker"]["value"], "system", "{plan}");
    assert_eq!(plan["linker"]["source"], "cli", "{plan}");
}
