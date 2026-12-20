//! Product Bundle 安装目标、独立安装实例和生命周期回归。
//!
//! 夹具用无源码的 demo 产品（`make` 直接写 `{prefix}/bin/demo`），所以安装
//! 不下载、不编译，只验证目标解析、Bundle 选择、路径隔离和身份恢复。

use std::fs;
use std::path::{Path, PathBuf};
use std::process::{Command, Output};

use serde_json::Value;

fn repo() -> PathBuf {
    PathBuf::from(env!("CARGO_MANIFEST_DIR"))
}

fn temp_root(name: &str) -> PathBuf {
    let root = std::env::temp_dir().join(format!(
        "phprt-bundle-targets-{name}-{}",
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

fn recipe(marker: &str) -> String {
    format!(
        r#"PROFILE = product_profile(
    tools = ["sh"],
    audit = "none",
    modes = {{
        "shared": mode(strategy = "standalone", steps = ["true"], artifacts = ["lib/{{name}}.so"]),
    }},
    defaults = {{"bundled": "shared", "external": "shared"}},
)
TARGET = product(
    build = script(
        make = ["mkdir -p {{prefix}}/bin && printf '{marker}\n' > {{prefix}}/bin/demo"],
    ),
    artifacts = ["bin/demo"],
    profile = PROFILE,
    desc = "demo {marker}",
)
"#
    )
}

fn product_package(root: &Path, dir: &str, id: &str, series: &str, version: &str, marker: &str) {
    write(
        root,
        &format!("packages/product/{dir}/package.toml"),
        &format!(
            "schema = 1\nkind = \"product\"\nname = \"demo\"\nid = \"{id}\"\nseries = [\"{series}\"]\nversion = \"{version}\"\nrecipe = \"demo.star\"\n"
        ),
    );
    write(
        root,
        &format!("packages/product/{dir}/demo.star"),
        &recipe(marker),
    );
}

fn bundle(root: &Path, filename: &str, series: &str, package: &str, tag: &str) {
    write(
        root,
        &format!("bundles/product/demo/{filename}"),
        &format!(
            "[product]\nproduct = \"demo\"\nseries = \"{series}\"\npackage_name = \"{package}\"\ntag = \"{tag}\"\n"
        ),
    );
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
        "bundles/platform/default.toml",
        "name = \"default\"\ndefault = true\n\n[toolchain]\nlinker = \"system\"\n",
    );
    product_package(&root, "demo-1-0", "demo-1.0", "1.0", "1.0.0", "one");
    product_package(&root, "demo-1-0-min", "demo-1.0-min", "1.0", "1.0.0", "min");
    product_package(&root, "demo-2-0", "demo-2.0", "2.0", "2.0.0", "two");
    bundle(&root, "demo@1.0.toml", "1.0", "demo-1.0", "default");
    bundle(
        &root,
        "demo-minimal@1.0.toml",
        "1.0",
        "demo-1.0-min",
        "minimal",
    );
    bundle(&root, "demo@2.0.toml", "2.0", "demo-2.0", "default");
    write(
        &root,
        "packages/components/demo/plugin/package.toml",
        r#"schema = 1
kind = "component"
name = "plugin"
id = "demo-plugin"
product = "demo"
recipe = "plugin.star"

[compat."1.0"]
series = ["1.0", "2.0"]
"#,
    );
    write(
        &root,
        "packages/components/demo/plugin/source.toml",
        r#"[versions."1.0"]
artifacts = [
  { version = "1.0.0", url = "https://example.invalid/plugin-1.0.0.tar.gz", sha256 = "aa" },
]
"#,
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

#[test]
fn two_bundles_get_isolated_state_tree_build_root_and_marker() {
    let root = fixture("isolated");
    install(&root, "demo@1.0", &[]);
    install(&root, "demo-minimal@1.0", &[]);

    let default_state = read_state(&root, "demo", "1.0");
    assert_eq!(default_state["product"], "demo");
    assert_eq!(default_state["target"], "demo");
    assert_eq!(default_state["tag"], "default");
    assert_eq!(default_state["package_name"], "demo-1.0");
    assert_eq!(default_state["installed_version"], "1.0.0");

    let minimal_state = read_state(&root, "demo-minimal", "1.0");
    assert_eq!(minimal_state["product"], "demo");
    assert_eq!(minimal_state["target"], "demo-minimal");
    assert_eq!(minimal_state["tag"], "minimal");
    assert_eq!(minimal_state["package_name"], "demo-1.0-min");
    assert_eq!(minimal_state["installed_version"], "1.0.0");

    // 默认目标的路径与改造前一致；变体使用自己的目标名。
    assert_eq!(
        fs::read_to_string(root.join(".phprt/demo-1.0.0/bin/demo")).unwrap(),
        "one\n"
    );
    assert_eq!(
        fs::read_to_string(root.join(".phprt/demo-minimal-1.0.0/bin/demo")).unwrap(),
        "min\n"
    );
    assert!(root.join(".phprt/build/build-demo@1.0").is_dir());
    assert!(root.join(".phprt/build/build-demo-minimal@1.0").is_dir());
    assert!(
        root.join(".phprt/build/build-demo-minimal@1.0/demo/source")
            .is_dir()
    );
    assert!(
        root.join(".phprt/build/logs/product-demo-1.0.0.log")
            .is_file()
    );
    assert!(
        root.join(".phprt/build/logs/product-demo-minimal-1.0.0.log")
            .is_file()
    );
    assert!(
        root.join(".phprt/build/.locks/product-demo@1.0.lock")
            .exists()
    );
    assert!(
        root.join(".phprt/build/.locks/product-demo-minimal@1.0.lock")
            .exists()
    );

    let default_marker =
        fs::read_to_string(root.join(".phprt/demo-1.0.0/.phprt-installed")).unwrap();
    assert!(default_marker.contains("target=demo\n"), "{default_marker}");
    assert!(default_marker.contains("tag=default\n"), "{default_marker}");
    assert!(
        default_marker.contains("package=demo-1.0\n"),
        "{default_marker}"
    );
    let minimal_marker =
        fs::read_to_string(root.join(".phprt/demo-minimal-1.0.0/.phprt-installed")).unwrap();
    assert!(
        minimal_marker.contains("target=demo-minimal\n"),
        "{minimal_marker}"
    );
    assert!(
        minimal_marker.contains("product=demo\n"),
        "{minimal_marker}"
    );
    assert!(minimal_marker.contains("series=1.0\n"), "{minimal_marker}");
    assert!(minimal_marker.contains("tag=minimal\n"), "{minimal_marker}");
    assert!(
        minimal_marker.contains("package=demo-1.0-min\n"),
        "{minimal_marker}"
    );

    let list = ok(&root, &["list"]);
    assert!(list.contains("demo@1.0"), "{list}");
    assert!(list.contains("demo-minimal@1.0"), "{list}");

    // 分别查询各自实例。
    let one = ok(&root, &["show", "demo@1.0"]);
    let min = ok(&root, &["show", "demo-minimal@1.0"]);
    assert!(one.contains("demo"), "{one}");
    assert!(min.contains("demo"), "{min}");

    // scheme 保留目标名；scheme --lock 保留精确补丁。
    let scheme = ok(&root, &["scheme", "demo-minimal@1.0"]);
    assert!(
        scheme.starts_with("phprt install demo-minimal@1.0"),
        "{scheme}"
    );
    let locked = ok(&root, &["scheme", "demo-minimal@1.0", "--lock"]);
    assert!(
        locked.starts_with("phprt install demo-minimal@1.0.0"),
        "{locked}"
    );

    // reinstall / reset 保留原 Bundle 身份，不影响另一个实例。
    install(&root, "demo-minimal@1.0", &["--reinstall"]);
    assert_eq!(read_state(&root, "demo-minimal", "1.0")["tag"], "minimal");
    install(&root, "demo-minimal@1.0", &["--reset"]);
    assert_eq!(read_state(&root, "demo-minimal", "1.0")["tag"], "minimal");
    assert_eq!(read_state(&root, "demo", "1.0")["tag"], "default");
    assert_eq!(
        fs::read_to_string(root.join(".phprt/demo-1.0.0/bin/demo")).unwrap(),
        "one\n"
    );

    let _ = fs::remove_dir_all(&root);
}

#[test]
fn variant_resolution_explicit_patch_and_errors() {
    let root = fixture("resolve");
    let plan = ok(&root, &["plan", "demo-minimal@1.0"]);
    assert!(plan.contains("tree    .phprt/demo-minimal-1.0.0"), "{plan}");
    let plan = ok(&root, &["plan", "demo-minimal@1.0.0"]);
    assert!(plan.contains("tree    .phprt/demo-minimal-1.0.0"), "{plan}");
    let plan = ok(&root, &["plan", "demo@1.0.0"]);
    assert!(plan.contains("tree    .phprt/demo-1.0.0"), "{plan}");

    // 显式补丁找不到时报明确错误，不回退。
    let err = fail(&root, &["plan", "demo-minimal@9.9.9"]);
    assert!(err.contains("找不到"), "{err}");

    // 同一补丁同时属于两个候选系列时报告歧义。
    product_package(&root, "demo-2-0", "demo-2.0", "2.0", "1.0.0", "two");
    let err = fail(&root, &["plan", "demo@1.0.0"]);
    assert!(err.contains("同时匹配多个"), "{err}");
    assert!(err.contains("demo@1.0"), "{err}");
    assert!(err.contains("demo@2.0"), "{err}");
    let _ = fs::remove_dir_all(&root);
}

#[test]
fn installed_instance_rejects_bundle_identity_change_and_missing_bundle() {
    let root = fixture("identity");
    install(&root, "demo-minimal@1.0", &[]);

    // 同 tag 指向不同 Package：明确报身份不一致，不静默切换。
    bundle(&root, "demo-minimal@1.0.toml", "1.0", "demo-1.0", "minimal");
    let err = fail(&root, &["plan", "demo-minimal@1.0"]);
    assert!(err.contains("状态文件属于"), "{err}");
    assert!(err.contains("demo-1.0-min"), "{err}");
    assert!(err.contains("demo-1.0"), "{err}");

    // 原 Bundle 被删除：明确报找不到，不切到 default。
    fs::remove_file(root.join("bundles/product/demo/demo-minimal@1.0.toml")).unwrap();
    let err = fail(&root, &["plan", "demo-minimal@1.0"]);
    assert!(err.contains("找不到安装目标 demo-minimal@1.0"), "{err}");

    let _ = fs::remove_dir_all(&root);
}

#[test]
fn state_and_marker_identity_mismatch_is_rejected() {
    let root = fixture("mismatch");
    install(&root, "demo-minimal@1.0", &[]);

    // State 内 target 与 tag 生成结果不一致。
    let path = root.join(".phprt/demo-minimal-1.0/state.json");
    let mut state = read_state(&root, "demo-minimal", "1.0");
    state["target"] = Value::String("demo".into());
    fs::write(&path, serde_json::to_string_pretty(&state).unwrap()).unwrap();
    let err = fail(&root, &["plan", "demo-minimal@1.0"]);
    assert!(err.contains("Bundle 身份不一致"), "{err}");

    // 恢复 State，改坏 marker 身份。
    state["target"] = Value::String("demo-minimal".into());
    fs::write(&path, serde_json::to_string_pretty(&state).unwrap()).unwrap();
    let marker = root.join(".phprt/demo-minimal-1.0.0/.phprt-installed");
    let text = fs::read_to_string(&marker).unwrap();
    fs::write(&marker, text.replace("tag=minimal\n", "tag=other\n")).unwrap();
    let err = fail(&root, &["plan", "demo-minimal@1.0"]);
    assert!(
        err.contains("安装标记的 Bundle 身份与当前目标不一致"),
        "{err}"
    );

    let _ = fs::remove_dir_all(&root);
}

#[test]
fn legacy_default_state_is_read_compatible() {
    let root = fixture("legacy-state");
    write(
        &root,
        ".phprt/demo-1.0/state.json",
        r#"{
          "version": 9,
          "active": true,
          "product": "demo",
          "series": "1.0",
          "installed_version": "1.0.0",
          "components": {},
          "deps": {}
        }"#,
    );
    let plan = ok(&root, &["plan", "demo@1.0"]);
    assert!(plan.contains("product:demo@1.0.0"), "{plan}");
    install(&root, "demo@1.0", &["--reinstall"]);
    let state = read_state(&root, "demo", "1.0");
    assert_eq!(state["target"], "demo");
    assert_eq!(state["tag"], "default");
    assert_eq!(state["package_name"], "demo-1.0");
    let _ = fs::remove_dir_all(&root);
}

#[test]
fn global_prefix_rejects_different_target() {
    let root = fixture("global");
    let prefix = root.join("prefix");
    let out = run(
        &root,
        &[
            "--global",
            "--prefix",
            prefix.to_str().unwrap(),
            "install",
            "demo@1.0",
            "--offline",
            "--ui",
            "plain",
        ],
    );
    assert!(
        out.status.success(),
        "{}",
        String::from_utf8_lossy(&out.stderr)
    );
    let err = fail(
        &root,
        &[
            "--global",
            "--prefix",
            prefix.to_str().unwrap(),
            "install",
            "demo-minimal@1.0",
            "--offline",
            "--ui",
            "plain",
        ],
    );
    assert!(err.contains("状态文件属于"), "{err}");
    assert!(err.contains("--prefix"), "{err}");
    let _ = fs::remove_dir_all(&root);
}

#[test]
fn available_filters_and_argument_validation() {
    let root = fixture("available");
    let all = ok(&root, &["available"]);
    assert_eq!(
        all.trim(),
        "demo\ndemo@2.0\ndemo@1.0\ndemo-minimal@1.0\n\nplatform\ndefault (default)",
        "{all}"
    );
    let demo = ok(
        &root,
        &["available", "--product", "demo", "--series", "1.0"],
    );
    assert!(demo.contains("demo-minimal@1.0"), "{demo}");
    assert!(!demo.contains("demo@2.0"), "{demo}");
    let err = fail(&root, &["available", "demo@1.0"]);
    assert!(err.contains("unexpected argument"), "{err}");
    let err = fail(&root, &["list", "demo@1.0"]);
    assert!(err.contains("phprt show demo@1.0"), "{err}");
    let err = fail(&root, &["list", "--available"]);
    assert!(err.contains("phprt available"), "{err}");
    let err = fail(&root, &["list", "--class", "demo"]);
    assert!(err.contains("phprt available"), "{err}");
    let err = fail(&root, &["list", "--version", "1.0"]);
    assert!(err.contains("phprt available"), "{err}");
    let err = fail(&root, &["list", "--installed"]);
    assert!(err.contains("phprt show"), "{err}");
    let err = fail(&root, &["list", "--pending"]);
    assert!(err.contains("phprt show"), "{err}");
    fail(&root, &["show"]);
    fail(&root, &["show", "demo@1.0", "--installed", "--pending"]);
    let _ = fs::remove_dir_all(&root);
}

#[test]
fn add_remove_update_keep_other_instance_and_bundle_identity() {
    let root = fixture("lifecycle");
    install(&root, "demo-minimal@1.0", &[]);
    let before = fs::read_to_string(root.join(".phprt/demo-minimal-1.0/state.json")).unwrap();

    // 另一个目标只写自己的方案，不改已安装的变体实例。
    ok(&root, &["add", "demo@2.0", "plugin"]);
    assert!(fs::read_to_string(root.join(".phprt/demo-minimal-1.0/state.json")).unwrap() == before);
    let state = read_state(&root, "demo", "2.0");
    assert_eq!(state["target"], "demo");
    assert_eq!(state["tag"], "default");
    assert_eq!(state["package_name"], "demo-2.0");
    assert!(state["components"].get("plugin").is_some(), "{state}");
    ok(&root, &["remove", "demo@2.0", "plugin"]);
    assert!(fs::read_to_string(root.join(".phprt/demo-minimal-1.0/state.json")).unwrap() == before);

    // update 不切换 Bundle；已安装目标保持 minimal Tag。
    install(&root, "demo-minimal@1.0", &[]);
    ok(
        &root,
        &["update", "demo-minimal@1.0", "--offline", "--ui", "plain"],
    );
    let state = read_state(&root, "demo-minimal", "1.0");
    assert_eq!(state["target"], "demo-minimal");
    assert_eq!(state["tag"], "minimal");
    assert_eq!(state["package_name"], "demo-1.0-min");
    let _ = fs::remove_dir_all(&root);
}
