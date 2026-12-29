//! `--type=runtime-lib` 单独构建依赖库：版本来源、参数校验和命令拒绝（只跑 plan，不编译）。

use std::path::PathBuf;
use std::process::Command;

fn repo() -> PathBuf {
    PathBuf::from(env!("CARGO_MANIFEST_DIR"))
}

fn phprt(args: &[&str]) -> (bool, String) {
    let root = std::env::temp_dir().join(format!("phprt-lib-standalone-{}", std::process::id()));
    std::fs::create_dir_all(&root).unwrap();
    let output = Command::new(env!("CARGO_BIN_EXE_phprt"))
        .arg("--resources")
        .arg(repo())
        .arg("--root")
        .arg(&root)
        .args(args)
        .output()
        .unwrap();
    let text = format!(
        "{}{}",
        String::from_utf8_lossy(&output.stdout),
        String::from_utf8_lossy(&output.stderr)
    );
    (output.status.success(), text)
}

#[test]
fn explicit_line_plans_into_opt() {
    let (ok, text) = phprt(&["plan", "--type=runtime-lib", "lmdb@1.0"]);
    assert!(ok, "{text}");
    assert!(text.contains("runtime-lib lmdb"), "{text}");
    assert!(text.contains("[deps] lmdb 1.0."), "{text}");
    assert!(text.contains(".phprt/opt/lmdb-1.0."), "{text}");
}

#[test]
fn platform_main_line_and_static_intent() {
    let (ok, text) = phprt(&["plan", "--type=runtime-lib", "zstd", "--static"]);
    assert!(ok, "{text}");
    assert!(text.contains("(线 1.6, static)"), "{text}");
}

#[test]
fn explicit_variant_overrides_static_intent() {
    let (ok, text) = phprt(&[
        "plan",
        "--type=runtime-lib",
        "openssl@3.5",
        "--static",
        "--dep",
        "openssl=variant:shared",
    ]);
    assert!(ok, "{text}");
    assert!(
        text.contains("[deps] openssl 3.5.") && text.contains("(线 3.5, shared)"),
        "{text}"
    );
    assert!(text.contains("(线 2.3, static)"), "{text}");
}

#[test]
fn missing_platform_main_line_is_an_error() {
    let (ok, text) = phprt(&["plan", "--type=runtime-lib", "lmdb"]);
    assert!(!ok, "{text}");
    assert!(text.contains("没有配置 lmdb 的主线"), "{text}");
    assert!(text.contains("可用：0.9, 1.0"), "{text}");
}

#[test]
fn platform_line_for_another_package_lists_both_commands() {
    let (ok, text) = phprt(&["plan", "--type=runtime-lib", "zlib"]);
    assert!(!ok, "{text}");
    assert!(
        text.contains("phprt install --type=runtime-lib zlib@<线>"),
        "{text}"
    );
    assert!(
        text.contains("phprt install --type=runtime-lib zlib-ng-compat@2.3"),
        "{text}"
    );
}

#[test]
fn wrong_type_suggests_runnable_commands() {
    let (ok, text) = phprt(&["plan", "--type=runtime-lib", "php@8.5"]);
    assert!(!ok && text.contains("去掉 --type=runtime-lib"), "{text}");
    let (ok, text) = phprt(&["plan", "--type=runtime-lib", "tirpc@1.3"]);
    assert!(
        !ok && text.contains("--type=runtime-lib libtirpc@<线>"),
        "{text}"
    );
    let (ok, text) = phprt(&["plan", "--type=runtime-lib", "tirpc@libtirpc@1.3"]);
    assert!(!ok, "{text}");
}

#[test]
fn root_version_only_comes_from_the_value() {
    let (ok, text) = phprt(&[
        "plan",
        "--type=runtime-lib",
        "lmdb@1.0",
        "--dep",
        "lmdb=0.9",
    ]);
    assert!(!ok, "{text}");
    assert!(text.contains("版本只从 lmdb@<线> 给"), "{text}");
}

#[test]
fn dep_outside_the_closure_is_an_error() {
    let (ok, text) = phprt(&[
        "plan",
        "--type=runtime-lib",
        "lmdb@1.0",
        "--dep",
        "openssl=3.5",
    ]);
    assert!(!ok, "{text}");
    assert!(text.contains("不在 lmdb 的依赖闭包里"), "{text}");
}

#[test]
fn product_only_arguments_are_rejected() {
    for extra in [
        &["--sapi", "cli"][..],
        &["--component", "gd"],
        &["--feature", "x"],
        &["--reset"],
    ] {
        let mut args = vec!["install", "--type=runtime-lib", "lmdb@1.0"];
        args.extend_from_slice(extra);
        let (ok, text) = phprt(&args);
        assert!(!ok, "{args:?}: {text}");
    }
}

#[test]
fn other_commands_reject_runtime_lib_type() {
    for args in [
        vec!["show", "--type=runtime-lib", "lmdb@1.0"],
        vec!["remove", "--type=runtime-lib", "lmdb@1.0", "x"],
        vec!["scheme", "--type=runtime-lib", "lmdb@1.0"],
        vec!["update", "--type=runtime-lib", "lmdb@1.0"],
        vec!["add", "--type=runtime-lib", "lmdb@1.0", "x"],
    ] {
        let (ok, text) = phprt(&args);
        assert!(!ok, "{text}");
        assert!(text.contains("单独装的库没有 state"), "{text}");
    }
}

#[test]
fn product_runtime_lib_joins_the_plan_as_shared() {
    let (ok, text) = phprt(&[
        "plan",
        "php@8.5",
        "--static",
        "--runtime-lib",
        "libvips@8.19",
    ]);
    assert!(ok, "{text}");
    assert!(
        text.contains("dep:libvips") && text.contains("8.19.0  shared"),
        "{text}"
    );
    assert!(text.contains("dep:glib"), "{text}");
}

#[test]
fn product_runtime_lib_errors() {
    for (args, want) in [
        (
            vec!["--runtime-lib", "zstd@1.6"],
            "产品已经链接了依赖槽 zstd",
        ),
        (
            vec!["--runtime-lib", "tirpc@1.3"],
            "--runtime-lib libtirpc@<线>",
        ),
        (vec!["--runtime-lib", "libvips"], "没有配置 libvips 的主线"),
        (
            vec!["--runtime-lib", "libvips@8.19", "--dep", "libvips=8.19"],
            "版本只从 --runtime-lib libvips@<线> 给",
        ),
        (
            vec![
                "--runtime-lib",
                "libvips@8.19",
                "--dep",
                "glib=variant:static",
            ],
            "运行时库闭包固定 shared",
        ),
        (
            vec!["--runtime-lib", "libvips@8.19", "--runtime-lib", "libvips"],
            "重复写了 libvips",
        ),
    ] {
        let mut full = vec!["plan", "php@8.5"];
        full.extend(args.iter().copied());
        let (ok, text) = phprt(&full);
        assert!(!ok, "{full:?}: {text}");
        assert!(text.contains(want), "{full:?}: {text}");
    }
}

#[test]
fn add_and_remove_need_a_component_or_runtime_lib() {
    let (ok, text) = phprt(&["add", "php@8.5"]);
    assert!(!ok && text.contains("需要组件名或 --runtime-lib"), "{text}");
    let (ok, text) = phprt(&["remove", "php@8.5", "swoole", "--runtime-lib", "lmdb"]);
    assert!(
        !ok && text.contains("组件名和 --runtime-lib 二选一"),
        "{text}"
    );
    let (ok, text) = phprt(&["remove", "php@8.5", "--runtime-lib", "lmdb"]);
    assert!(!ok && text.contains("不是 php@8.5 的运行时库"), "{text}");
}
