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
    for file in ["defs.star", "toolchain.toml", "images.toml"] {
        fs::copy(
            repo().join("packages").join(file),
            root.join("packages").join(file),
        )
        .unwrap();
    }
    write(
        &root,
        "bundles/platform/fedora43.toml",
        &format!(
            "name = \"fedora43\"\ndefault = true\n\n[toolchain]\nlinker = \"system\"\n{toolchain}\n\n[toolchain.lto]\nenabled = {platform_lto}\n"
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
        "[product]\nproduct = \"demo\"\nseries = \"1.0\"\npackage_name = \"demo\"\ntag = \"default\"\n",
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
    fn run(&self, args: &[&str]) -> std::process::Output {
        let path = format!(
            "{}:{}",
            self.root.join("bin").display(),
            std::env::var("PATH").unwrap_or_default()
        );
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
fn clang_lto_without_recipe_is_rejected() {
    let f = fixture("lto", "", true);
    let err = f.fail(&["plan", "demo@1.0", "--toolchain", "clang"]);
    assert!(
        err.contains("族 clang") && err.contains("没有 LTO 配方"),
        "{err}"
    );
    assert!(err.contains("--no-lto-build-environment"), "{err}");
    let plan = f.plan_json(&["--toolchain", "clang", "--no-lto-build-environment"]);
    assert_eq!(plan["toolchain"]["family"], "clang", "{plan}");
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
fn missing_clang_with_lto_keeps_missing_command_and_disable_guidance() {
    let f = fixture("missing-lto", "", true);
    let path = f.root.join("packages/toolchain.toml");
    let text = fs::read_to_string(&path).unwrap();
    fs::write(
        &path,
        text.replace("cc       = \"clang\"", "cc       = \"missing-clang\"")
            .replace("cxx      = \"clang++\"", "cxx      = \"missing-clangxx\""),
    )
    .unwrap();
    let err = f.fail(&["plan", "demo@1.0", "--toolchain", "clang"]);
    assert!(err.contains("选定编译器当前不可用"), "{err}");
    assert!(err.contains("missing-clang"), "{err}");
    assert!(err.contains("missing-clangxx"), "{err}");
    assert!(err.contains("--no-lto-build-environment"), "{err}");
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
    let decl = r#"compiler_conflicts = [compiler_conflict("clang", reason = "上游只用 GCC 验证")],"#;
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
    fs::write(&star, text.replace("tools = [\"sh\"],", "tools = [\"sh\", \"demotool\"],")).unwrap();
    // 只保留 sh 等基础命令，去掉 fixture 的 gcc / g++，模拟只装了 clang 的构建环境。
    fs::remove_file(f.root.join("bin/gcc")).unwrap();
    fs::remove_file(f.root.join("bin/g++")).unwrap();
    let sys = f.root.join("sysbin");
    fs::create_dir_all(&sys).unwrap();
    for name in ["sh", "uname", "llvm-ar", "llvm-ranlib", "llvm-nm", "llvm-strip"] {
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
    assert!(out.status.success(), "{text}\n{}", String::from_utf8_lossy(&out.stderr));
    let plan: Value = serde_json::from_str(&text).unwrap();
    let missing = plan["host_commands"]["missing"].as_array().unwrap();
    assert!(missing.iter().any(|item| item == "gcc"), "{plan}");
}
