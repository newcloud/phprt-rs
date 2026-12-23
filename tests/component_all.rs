//! `--disable-default-component all`、组件补集和最终方案落盘的回归。
//!
//! 夹具用无源码的 demo 产品和两个 bundled 组件：安装只需要执行产品脚本，
//! 不下载、不编译，可以直接验证 state、scheme 和重复安装。

use std::fs;
use std::path::{Path, PathBuf};
use std::process::{Command, Output};

use serde_json::Value;

fn repo() -> PathBuf {
    PathBuf::from(env!("CARGO_MANIFEST_DIR"))
}

fn write(root: &Path, rel: &str, content: &str) {
    let path = root.join(rel);
    fs::create_dir_all(path.parent().unwrap()).unwrap();
    fs::write(path, content).unwrap();
}

fn fixture(name: &str) -> PathBuf {
    let root =
        std::env::temp_dir().join(format!("phprt-component-all-{name}-{}", std::process::id()));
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
        "bundles/platform/default.toml",
        "name = \"default\"\ndefault = true\n\n[toolchain]\nlinker = \"system\"\n",
    );
    write(
        &root,
        "packages/product/demo-1-0/package.toml",
        r#"schema = 1
kind = "product"
name = "demo"
id = "demo-1.0"
series = "1.0"
version = "1.0.0"
recipe = "demo.star"
extendable = true

[component_recipes]
plugin = "ext/plugin.star"
extra = "ext/extra.star"
"#,
    );
    write(
        &root,
        "packages/product/demo-1-0/demo.star",
        r#"PROFILE = product_profile(
    tools = ["sh"],
    audit = "none",
    bundled_path = "ext/{name}",
    modes = {
        "static": mode(strategy = "fold"),
        "shared": mode(strategy = "standalone", steps = ["true"], artifacts = ["lib/{name}.so"]),
    },
    defaults = {"bundled": "static", "external": "shared"},
)
TARGET = product(
    build = script(
        make = ["mkdir -p {prefix}/bin && printf 'demo\n' > {prefix}/bin/demo"],
    ),
    artifacts = ["bin/demo"],
    profile = PROFILE,
    desc = "demo",
)
"#,
    );
    for name in ["plugin", "extra"] {
        write(
            &root,
            &format!("packages/product/demo-1-0/ext/{name}.star"),
            &format!(
                r#"def target(ctx):
    return component(
        modes = ["static"],
        configure = ["--enable-{name}"],
        desc = "{name}",
    )
TARGET = target
"#
            ),
        );
    }
    write(
        &root,
        "bundles/product/demo/demo@1.0.toml",
        r#"[product]
product = "demo"
series = "1.0"
package_name = "demo-1.0"
tag = "default"

[default_components]
plugin = {}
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

fn install(root: &Path, extra: &[&str]) {
    let mut args = vec!["install", "demo@1.0", "--offline", "--ui", "plain"];
    args.extend_from_slice(extra);
    ok(root, &args);
}

fn state(root: &Path) -> Value {
    let path = root.join(".phprt/demo-1.0/state.json");
    let text =
        fs::read_to_string(&path).unwrap_or_else(|err| panic!("读不了 {}：{err}", path.display()));
    serde_json::from_str(&text).unwrap()
}

fn component_names(state: &Value) -> Vec<String> {
    state["components"]
        .as_object()
        .unwrap()
        .keys()
        .cloned()
        .collect()
}

#[test]
fn all_and_component_installs_exact_selection_and_persists() {
    let root = fixture("exact");
    install(
        &root,
        &["--disable-default-component", "all", "--component", "extra"],
    );

    let saved = state(&root);
    assert_eq!(saved["active"], true);
    assert_eq!(component_names(&saved), vec!["extra"]);
    assert_eq!(saved["components"]["extra"]["installed"], true);

    let scheme = ok(&root, &["scheme", "demo@1.0"]);
    assert!(scheme.contains("extra"), "{scheme}");
    assert!(!scheme.contains("plugin"), "{scheme}");

    // 最终方案已经落盘：不带组件参数再 install 不会恢复默认的 plugin。
    let again = ok(
        &root,
        &["install", "demo@1.0", "--offline", "--ui", "plain"],
    );
    assert!(again.contains("方案与本次一致"), "{again}");
    assert_eq!(component_names(&state(&root)), vec!["extra"]);
}

#[test]
fn component_flag_persists_with_defaults() {
    let root = fixture("component");
    install(&root, &["--component", "extra"]);

    let state = state(&root);
    assert_eq!(component_names(&state), vec!["extra", "plugin"]);
    assert_eq!(state["components"]["extra"]["installed"], true);
    assert_eq!(state["components"]["plugin"]["installed"], true);

    let scheme = ok(&root, &["scheme", "demo@1.0"]);
    assert!(scheme.contains("extra"), "{scheme}");
    assert!(scheme.contains("plugin"), "{scheme}");
}

#[test]
fn all_allows_readding_a_default_component() {
    let root = fixture("readd");
    install(
        &root,
        &[
            "--disable-default-component",
            "all",
            "--component",
            "plugin",
        ],
    );
    assert_eq!(component_names(&state(&root)), vec!["plugin"]);
}

#[test]
fn all_clears_existing_state_components() {
    let root = fixture("existing");
    install(&root, &[]);
    assert_eq!(component_names(&state(&root)), vec!["plugin"]);

    install(
        &root,
        &[
            "--reinstall",
            "--disable-default-component",
            "all",
            "--component",
            "extra",
        ],
    );
    assert_eq!(component_names(&state(&root)), vec!["extra"]);
}

#[test]
fn plan_all_and_component_does_not_write_state() {
    let root = fixture("plan");
    let out = ok(
        &root,
        &[
            "plan",
            "demo@1.0",
            "--disable-default-component",
            "all",
            "--component",
            "extra",
        ],
    );
    assert!(out.contains("component:extra"), "{out}");
    assert!(!out.contains("component:plugin"), "{out}");
    assert!(!root.join(".phprt/demo-1.0/state.json").exists());

    install(&root, &[]);
    let out = ok(
        &root,
        &[
            "plan",
            "demo@1.0",
            "--disable-default-component",
            "all",
            "--component",
            "extra",
        ],
    );
    assert!(out.contains("component:extra"), "{out}");
    assert!(!out.contains("component:plugin"), "{out}");
    assert_eq!(component_names(&state(&root)), vec!["plugin"]);
}

#[test]
fn all_rejects_mixed_names_and_duplicates() {
    let root = fixture("errors");

    for value in ["all,plugin", "plugin,all"] {
        let err = fail(
            &root,
            &["plan", "demo@1.0", "--disable-default-component", value],
        );
        assert!(
            err.contains("--disable-default-component all 只能单独使用，不能和具体组件名混用"),
            "{err}"
        );
    }

    let err = fail(
        &root,
        &[
            "plan",
            "demo@1.0",
            "--disable-default-component",
            "all",
            "--disable-default-component",
            "all",
        ],
    );
    assert!(
        err.contains("--disable-default-component 重复指定了 all"),
        "{err}"
    );

    let err = fail(
        &root,
        &[
            "plan",
            "demo@1.0",
            "--disable-default-component",
            "plugin",
            "--component",
            "plugin",
        ],
    );
    assert!(
        err.contains("--component 和 --disable-default-component 同时指定了 plugin"),
        "{err}"
    );
}
