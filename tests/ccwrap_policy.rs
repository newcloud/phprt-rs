//! 编译器 wrapper 推导端到端：Product Bundle 默认、recipe required / forbidden、plan 显示、
//! 实际构建走 wrapper 还是环境变量。

use std::fs;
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

struct Fixture {
    root: PathBuf,
}

impl Drop for Fixture {
    fn drop(&mut self) {
        let _ = fs::remove_dir_all(&self.root);
    }
}

/// `recipe_ccwrap` 是产品 recipe 里的一行（如 `ccwrap = "forbidden",`），`bundle` 接在 Product Bundle 后面。
fn fixture(name: &str, recipe_ccwrap: &str, bundle: &str) -> Fixture {
    let root = std::env::temp_dir().join(format!("phprt-ccwrap-{name}-{}", std::process::id()));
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
    write(&root, "packages/install-tools.toml", "tools = []\n");
    write(
        &root,
        "bundles/platform/fedora43.toml",
        "name = \"fedora43\"\ndefault = true\n\n[toolchain.lto]\nenabled = false\n",
    );
    write(
        &root,
        "packages/product/demo-1-0/package.toml",
        "schema = 1\nkind = \"product\"\nname = \"demo\"\nseries = \"1.0\"\nversion = \"1.0.0\"\nrecipe = \"demo.star\"\n",
    );
    write(&root, "main.c", "int main(void){return 0;}\n");
    let source = root.join("main.c");
    write(
        &root,
        "packages/product/demo-1-0/demo.star",
        &format!(
            r#"PROFILE = product_profile(
    tools = ["sh"],
    audit = "none",
    modes = {{
        "shared": mode(strategy = "standalone", steps = ["true"], artifacts = ["lib/{{name}}.so"]),
    }},
    defaults = {{"bundled": "shared", "external": "shared"}},
)
TARGET = product(
    toolchain = toolchain(gcc = [toolchain_range(min = "1")], gxx = [toolchain_range(min = "1")]),
    {recipe_ccwrap}
    build = script(
        make = [
            "cp '{}' main.c",
            "mkdir -p {{prefix}}/bin",
            "printf '%s' \"$CC\" > {{prefix}}/cc",
            "$CC -o {{prefix}}/bin/demo main.c",
        ],
    ),
    artifacts = ["bin/demo"],
    profile = PROFILE,
    desc = "demo ccwrap fixture",
)
"#,
            source.display()
        ),
    );
    write(
        &root,
        "bundles/product/demo/demo@1.0.toml",
        &format!(
            "[product]\nproduct = \"demo\"\nseries = \"1.0\"\npackage_name = \"demo\"\ntag = \"default\"\n\n{bundle}"
        ),
    );
    Fixture { root }
}

impl Fixture {
    fn run(&self, args: &[&str]) -> std::process::Output {
        Command::new(env!("CARGO_BIN_EXE_phprt"))
            .arg("--root")
            .arg(&self.root)
            .args(args)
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

    fn plan_ccwrap(&self) -> String {
        let plan: Value = serde_json::from_str(&self.ok(&["plan", "demo@1.0", "--json"])).unwrap();
        plan["order"]
            .as_array()
            .unwrap()
            .iter()
            .find(|node| node["kind"] == "product")
            .unwrap()["ccwrap"]
            .as_str()
            .unwrap_or_default()
            .to_owned()
    }

    fn install(&self) -> (String, String) {
        let out = self.ok(&["install", "demo@1.0", "--offline", "--ui", "plain"]);
        let cc = fs::read_to_string(self.root.join(".phprt/demo-1.0.0/cc")).unwrap();
        (out, cc)
    }
}

#[test]
fn default_is_wrapper() {
    let f = fixture("default", "", "");
    assert_eq!(f.plan_ccwrap(), "wrapper");
    let (_, cc) = f.install();
    assert!(cc.ends_with("/ccwrap/tc-gcc/gcc"), "CC={cc}");
    assert!(f.root.join(".phprt/demo-1.0.0/bin/demo").is_file());
}

#[test]
fn bundle_default_off_uses_env() {
    let f = fixture("off", "", "[product_build.ccwrap]\nenabled = false\n");
    assert_eq!(f.plan_ccwrap(), "env");
    let (out, cc) = f.install();
    assert!(!cc.contains("ccwrap"), "CC={cc}");
    assert!(!out.contains("注意: product:demo"), "{out}");
}

#[test]
fn recipe_forbidden_overrides_default_with_note() {
    let f = fixture("forbidden", "ccwrap = \"forbidden\",", "");
    assert_eq!(f.plan_ccwrap(), "env");
    let (out, cc) = f.install();
    assert!(!cc.contains("ccwrap"), "CC={cc}");
    assert!(out.contains("recipe 禁止，改走环境变量"), "{out}");
}

#[test]
fn recipe_required_overrides_default_off_with_note() {
    let f = fixture(
        "required",
        "ccwrap = \"required\",",
        "[product_build.ccwrap]\nenabled = false\n",
    );
    assert_eq!(f.plan_ccwrap(), "wrapper");
    let (out, cc) = f.install();
    assert!(cc.contains("/ccwrap/"), "CC={cc}");
    assert!(out.contains("recipe 要求 wrapper"), "{out}");
}

#[test]
fn invalid_values_are_rejected() {
    let f = fixture("bad-recipe", "ccwrap = \"maybe\",", "");
    let out = f.run(&["plan", "demo@1.0"]);
    assert!(!out.status.success());
    let err = String::from_utf8_lossy(&out.stderr);
    assert!(err.contains("ccwrap 只能是"), "{err}");

    let f = fixture(
        "bad-bundle",
        "",
        "[product_build.ccwrap]\nenabled = \"yes\"\n",
    );
    let out = f.run(&["plan", "demo@1.0"]);
    assert!(!out.status.success());
    let err = String::from_utf8_lossy(&out.stderr);
    assert!(
        err.contains("[product_build.ccwrap].enabled 必须是布尔值"),
        "{err}"
    );
}

#[test]
fn platform_default_only_affects_deps() {
    let f = fixture("platform-off", "", "");
    write(
        &f.root,
        "bundles/platform/fedora43.toml",
        "name = \"fedora43\"\ndefault = true\n\n[toolchain.ccwrap]\nenabled = false\n",
    );
    // 产品作用域不读 Platform 的开关：仍走 wrapper。
    assert_eq!(f.plan_ccwrap(), "wrapper");
}
