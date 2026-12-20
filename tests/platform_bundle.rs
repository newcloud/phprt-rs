//! Platform Bundle 的 CLI 选择、state 持久化、scheme 导出和错误回归。

use std::fs;
use std::path::{Path, PathBuf};
use std::process::{Command, Output};

use serde_json::Value;

fn repo() -> PathBuf {
    PathBuf::from(env!("CARGO_MANIFEST_DIR"))
}

fn temp_root(name: &str) -> PathBuf {
    let root = std::env::temp_dir().join(format!(
        "phprt-platform-bundle-{name}-{}",
        std::process::id()
    ));
    let _ = fs::remove_dir_all(&root);
    fs::create_dir_all(&root).unwrap();
    root
}

fn write(root: &Path, rel: &str, content: &str) {
    let path = root.join(rel);
    fs::create_dir_all(path.parent().unwrap()).unwrap();
    fs::write(path, content).unwrap();
}

fn copy_dir(from: &Path, to: &Path) {
    fs::create_dir_all(to).unwrap();
    for entry in fs::read_dir(from).unwrap() {
        let entry = entry.unwrap();
        let target = to.join(entry.file_name());
        if entry.file_type().unwrap().is_dir() {
            copy_dir(&entry.path(), &target);
        } else {
            fs::copy(entry.path(), target).unwrap();
        }
    }
}

fn run(root: &Path, args: &[&str]) -> Output {
    Command::new(env!("CARGO_BIN_EXE_phprt"))
        .arg("--root")
        .arg(root)
        .args(args)
        .output()
        .expect("启动 phprt")
}

fn ok(root: &Path, args: &[&str]) -> String {
    let out = run(root, args);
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

fn fail(root: &Path, args: &[&str]) -> String {
    let out = run(root, args);
    assert!(
        !out.status.success(),
        "phprt {} 应该失败：\n{}\n{}",
        args.join(" "),
        String::from_utf8_lossy(&out.stdout),
        String::from_utf8_lossy(&out.stderr)
    );
    String::from_utf8_lossy(&out.stderr).into_owned()
}

fn fixture(name: &str) -> PathBuf {
    let root = temp_root(name);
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
        "name = \"fedora43\"\ndefault = true\n\n[toolchain]\nlinker = \"system\"\n",
    );
    write(
        &root,
        "bundles/platform/debian13.toml",
        "name = \"debian13\"\ndefault = false\n\n[toolchain]\nlinker = \"system\"\n",
    );
    write(
        &root,
        "packages/product/demo-1-0/package.toml",
        "schema = 1\nkind = \"product\"\nname = \"demo\"\nid = \"demo-1.0\"\nseries = [\"1.0\"]\nversion = \"1.0.0\"\nrecipe = \"demo.star\"\n",
    );
    write(
        &root,
        "packages/product/demo-1-0/demo.star",
        r#"PROFILE = product_profile(
    tools = ["sh"],
    audit = "none",
    modes = {
        "shared": mode(strategy = "standalone", steps = ["true"], artifacts = ["lib/{name}.so"]),
    },
    defaults = {"bundled": "shared", "external": "shared"},
)
TARGET = product(
    build = script(
        make = ["mkdir -p {prefix}/bin && printf 'one\n' > {prefix}/bin/demo"],
    ),
    artifacts = ["bin/demo"],
    profile = PROFILE,
    desc = "demo one",
)
"#,
    );
    write(
        &root,
        "bundles/product/demo/demo@1.0.toml",
        "[product]\nproduct = \"demo\"\nseries = \"1.0\"\npackage_name = \"demo-1.0\"\ntag = \"default\"\n",
    );
    write(
        &root,
        "packages/components/demo/plugin/package.toml",
        "schema = 1\nkind = \"component\"\nname = \"plugin\"\nid = \"demo-plugin\"\nproduct = \"demo\"\nrecipe = \"plugin.star\"\n\n[compat.\"1.0\"]\nseries = [\"1.0\"]\n",
    );
    write(
        &root,
        "packages/components/demo/plugin/source.toml",
        "[versions.\"1.0\"]\nartifacts = [\n  { version = \"1.0.0\", url = \"https://example.invalid/plugin-1.0.0.tar.gz\", sha256 = \"aa\" },\n]\n",
    );
    write(
        &root,
        "packages/components/demo/plugin/plugin.star",
        r#"def target(ctx):
    return component(
        modes = ["shared"],
        configure = ["--enable-plugin"],
        artifacts = ["lib/demo-plugin.so"],
        desc = "plugin",
    )
TARGET = target
"#,
    );
    root
}

fn install(root: &Path, target: &str, extra: &[&str]) {
    let mut args = vec!["install", target, "--offline", "--ui", "plain"];
    args.extend_from_slice(extra);
    ok(root, &args);
}

fn read_state(root: &Path, target: &str, series: &str) -> Value {
    let text =
        fs::read_to_string(root.join(format!(".phprt/{target}-{series}/state.json"))).unwrap();
    serde_json::from_str(&text).unwrap()
}

fn node<'a>(sim: &'a Value, id: &str) -> &'a Value {
    sim["order"]
        .as_array()
        .unwrap()
        .iter()
        .find(|node| node["id"] == id)
        .unwrap_or_else(|| panic!("计划里没有 {id}"))
}

#[test]
fn platform_bundle_selection_changes_plan_defaults() {
    let root = temp_root("plan");
    copy_dir(&repo().join("packages"), &root.join("packages"));
    copy_dir(&repo().join("bundles"), &root.join("bundles"));

    let default = ok(&root, &["plan", "php@8.5", "--json"]);
    let default: Value = serde_json::from_str(&default).unwrap();
    assert_eq!(default["platform_bundle"], "fedora43");
    assert_eq!(node(&default, "dep:zlib")["version"], "2.3.3");
    assert_eq!(node(&default, "dep:zlib")["package"], "zlib-ng-compat");

    let selected = ok(
        &root,
        &["plan", "php@8.5", "--platform-bundle", "debian13", "--json"],
    );
    let selected: Value = serde_json::from_str(&selected).unwrap();
    assert_eq!(selected["platform_bundle"], "debian13");
    assert_eq!(node(&selected, "dep:zlib")["version"], "1.3.2");
    assert!(node(&selected, "dep:zlib")["package"].is_null());

    // 全局参数也接受写在子命令前面。
    let text = ok(&root, &["--platform-bundle", "debian13", "plan", "php@8.5"]);
    assert!(text.contains("platform-bundle debian13"), "{text}");
    assert!(!root.join(".phprt/php-8.5/state.json").exists());
}

#[test]
fn platform_bundle_selection_and_errors_are_explicit() {
    let root = fixture("errors");
    let err = fail(
        &root,
        &["plan", "demo@1.0", "--platform-bundle", "debian14"],
    );
    assert!(err.contains("找不到 Platform Bundle \"debian14\""), "{err}");
    assert!(err.contains("fedora43（默认）"), "{err}");
    assert!(err.contains("debian13"), "{err}");

    write(
        &root,
        "bundles/platform/duplicate.toml",
        "name = \"fedora43\"\ndefault = false\n",
    );
    let err = fail(&root, &["plan", "demo@1.0"]);
    assert!(err.contains("name=\"fedora43\" 重复"), "{err}");
    fs::remove_file(root.join("bundles/platform/duplicate.toml")).unwrap();

    write(
        &root,
        "bundles/platform/debian13.toml",
        "name = \"debian13\"\ndefault = true\n\n[toolchain]\nlinker = \"system\"\n",
    );
    let err = fail(&root, &["plan", "demo@1.0"]);
    assert!(
        err.contains("多个 Platform Bundle 声明了 default = true"),
        "{err}"
    );
    // 显式指定时仍可绕过多个默认项的歧义。
    ok(
        &root,
        &["plan", "demo@1.0", "--platform-bundle", "debian13"],
    );

    write(
        &root,
        "bundles/platform/fedora43.toml",
        "name = \"fedora43\"\ndefault = false\n\n[toolchain]\nlinker = \"system\"\n",
    );
    write(
        &root,
        "bundles/platform/debian13.toml",
        "name = \"debian13\"\ndefault = false\n\n[toolchain]\nlinker = \"system\"\n",
    );
    let err = fail(&root, &["plan", "demo@1.0"]);
    assert!(
        err.contains("没有 default = true 的 Platform Bundle"),
        "{err}"
    );
}

#[test]
fn platform_bundle_is_persisted_and_switched_with_rebuild() {
    let root = fixture("state");
    install(&root, "demo@1.0", &[]);
    assert_eq!(
        read_state(&root, "demo", "1.0")["platform_bundle"],
        "fedora43"
    );
    let show = ok(&root, &["show", "demo@1.0"]);
    assert!(show.contains("platform-bundle fedora43"), "{show}");
    let scheme = ok(&root, &["scheme", "demo@1.0"]);
    assert!(scheme.contains("--platform-bundle fedora43"), "{scheme}");
    let locked = ok(&root, &["scheme", "demo@1.0", "--lock"]);
    assert!(locked.contains("--platform-bundle fedora43"), "{locked}");

    // plan 可以用 CLI 预览另一个 Platform Bundle，但不会改 state。
    let preview = ok(
        &root,
        &["plan", "demo@1.0", "--platform-bundle", "debian13"],
    );
    assert!(preview.contains("platform-bundle debian13"), "{preview}");
    assert_eq!(
        read_state(&root, "demo", "1.0")["platform_bundle"],
        "fedora43"
    );

    let err = fail(
        &root,
        &[
            "install",
            "demo@1.0",
            "--offline",
            "--ui",
            "plain",
            "--platform-bundle",
            "debian13",
        ],
    );
    assert!(err.contains("当前使用 Platform Bundle fedora43"), "{err}");
    assert!(err.contains("--reinstall"), "{err}");
    assert!(err.contains("--reset"), "{err}");

    install(
        &root,
        "demo@1.0",
        &["--reinstall", "--platform-bundle", "debian13"],
    );
    assert_eq!(
        read_state(&root, "demo", "1.0")["platform_bundle"],
        "debian13"
    );
    let show = ok(&root, &["show", "demo@1.0"]);
    assert!(show.contains("platform-bundle debian13"), "{show}");
    let scheme = ok(&root, &["scheme", "demo@1.0"]);
    assert!(scheme.contains("--platform-bundle debian13"), "{scheme}");
    let plan = ok(&root, &["plan", "demo@1.0"]);
    assert!(plan.contains("platform-bundle debian13"), "{plan}");
    // update 不传参数时沿用 state 记录的选择。
    ok(&root, &["update", "demo@1.0", "--offline", "--ui", "plain"]);
    assert_eq!(
        read_state(&root, "demo", "1.0")["platform_bundle"],
        "debian13"
    );
}

#[test]
fn add_and_remove_keep_selected_platform_bundle() {
    let root = fixture("add-remove");
    ok(
        &root,
        &["add", "demo@1.0", "plugin", "--platform-bundle", "debian13"],
    );
    assert_eq!(
        read_state(&root, "demo", "1.0")["platform_bundle"],
        "debian13"
    );
    ok(&root, &["remove", "demo@1.0", "plugin"]);
    assert_eq!(
        read_state(&root, "demo", "1.0")["platform_bundle"],
        "debian13"
    );
    let scheme = ok(&root, &["scheme", "demo@1.0"]);
    assert!(scheme.contains("--platform-bundle debian13"), "{scheme}");
}

#[test]
fn reset_can_switch_platform_bundle() {
    let root = fixture("reset");
    install(&root, "demo@1.0", &[]);
    install(
        &root,
        "demo@1.0",
        &["--reset", "--platform-bundle", "debian13"],
    );
    assert_eq!(
        read_state(&root, "demo", "1.0")["platform_bundle"],
        "debian13"
    );
    let scheme = ok(&root, &["scheme", "demo@1.0"]);
    assert!(scheme.contains("--platform-bundle debian13"), "{scheme}");
}
