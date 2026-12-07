//! `--static` 的端到端测试：只跑 `plan --json`，不下载、不编译。

use std::fs;
use std::path::{Path, PathBuf};
use std::process::Command;

use serde_json::Value;

struct Fixture {
    root: PathBuf,
}

impl Fixture {
    fn new(name: &str) -> Self {
        let root =
            std::env::temp_dir().join(format!("phprt-static-plan-{name}-{}", std::process::id()));
        let _ = fs::remove_dir_all(&root);
        fs::create_dir_all(&root).unwrap();
        Self { root }
    }

    fn plan(&self, args: &[&str]) -> Value {
        let recipes = Path::new(env!("CARGO_MANIFEST_DIR")).join("recipes");
        let output = Command::new(env!("CARGO_BIN_EXE_phprt"))
            .args(["plan", "php@8.5", "--json"])
            .args(args)
            .arg("--root")
            .arg(&self.root)
            .arg("--recipes")
            .arg(&recipes)
            .output()
            .unwrap();
        assert!(
            output.status.success(),
            "plan 失败:\n{}",
            String::from_utf8_lossy(&output.stderr)
        );
        serde_json::from_slice(&output.stdout).unwrap()
    }
}

impl Drop for Fixture {
    fn drop(&mut self) {
        let _ = fs::remove_dir_all(&self.root);
    }
}

fn node<'a>(plan: &'a Value, id: &str) -> &'a Value {
    plan["order"]
        .as_array()
        .unwrap()
        .iter()
        .find(|node| node["id"] == id)
        .unwrap_or_else(|| panic!("plan 里没有 {id}"))
}

fn strings(value: &Value, key: &str) -> Vec<String> {
    value[key]
        .as_array()
        .map(|items| {
            items
                .iter()
                .map(|item| item.as_str().unwrap().to_owned())
                .collect()
        })
        .unwrap_or_default()
}

#[test]
fn static_plan_keeps_the_build_form_and_folds_components() {
    let fixture = Fixture::new("static");
    let plan = fixture.plan(&["--static"]);

    // `--static` 只改链接偏好，不改依赖的构建形态：static+shared 的条目直接复用，
    // 同一个 build_id 同时服务动态和静态链接。
    let openssl = node(&plan, "dep:openssl");
    assert_eq!(openssl["build_type"], "static+shared");
    let configure = strings(openssl, "configure");
    assert!(configure.iter().any(|arg| arg == "shared"), "{configure:?}");
    assert!(
        !configure.iter().any(|arg| arg == "no-shared"),
        "{configure:?}"
    );
    let outputs = strings(openssl, "artifacts");
    assert!(
        outputs.iter().any(|path| path.ends_with("lib/libssl.a")),
        "{outputs:?}"
    );
    assert!(
        outputs.iter().any(|path| path.contains("libssl.so.")),
        "静态链接复用同一条目，产物里仍然有 .so: {outputs:?}"
    );

    let ffi = node(&plan, "component:ffi");
    assert_eq!(ffi["mode"], "static");
    assert_eq!(ffi["strategy"], "fold");

    let product = plan["order"]
        .as_array()
        .unwrap()
        .iter()
        .find(|node| node["kind"] == "product")
        .unwrap();
    let configure = strings(product, "configure");
    assert!(
        !configure.iter().any(|arg| arg.contains("--enable-embed")),
        "--static 不触发 embed SAPI: {configure:?}"
    );
}

#[test]
fn default_plan_builds_static_and_shared() {
    let fixture = Fixture::new("both-default");
    let plan = fixture.plan(&[]);

    let openssl = node(&plan, "dep:openssl");
    assert_eq!(openssl["build_type"], "static+shared");
    let configure = strings(openssl, "configure");
    assert!(configure.iter().any(|arg| arg == "shared"), "{configure:?}");
    assert!(
        !configure.iter().any(|arg| arg == "no-shared"),
        "{configure:?}"
    );
    let outputs = strings(openssl, "artifacts");
    assert!(
        outputs.iter().any(|path| path.contains("libssl.so.")),
        "{outputs:?}"
    );
    assert!(
        outputs.iter().any(|path| path.contains("libssl.a")),
        "{outputs:?}"
    );

    let ffi = node(&plan, "component:ffi");
    assert_eq!(ffi["mode"], "shared");
    assert_eq!(ffi["strategy"], "standalone");
}

#[test]
fn bundle_dep_build_type_static_shared_builds_both() {
    let fixture = Fixture::new("both");
    let plan = fixture.plan(&[]);
    let openssl = node(&plan, "dep:openssl");
    assert_eq!(openssl["build_type"], "static+shared");
    // 没声明 separate_builds：一次构建组合两份 on，没有变体分组。
    assert!(openssl.get("variants").is_none(), "{openssl}");
    let outputs = strings(openssl, "artifacts");
    assert!(
        outputs.iter().any(|path| path.contains("libssl.so")),
        "{outputs:?}"
    );
    assert!(
        outputs.iter().any(|path| path.contains("libssl.a")),
        "{outputs:?}"
    );
    // CMake 单开关的 libzip 用两遍构建产两种库：plan 里有两组变体命令。
    let libzip = node(&plan, "dep:libzip");
    assert_eq!(libzip["build_type"], "static+shared");
    assert_eq!(libzip["separate_builds"], true);
    let variants = libzip["variants"].as_array().unwrap();
    assert_eq!(variants.len(), 2);
    assert_eq!(variants[0]["name"], "shared");
    assert_eq!(variants[1]["name"], "static");
    let shared_configure = strings(&variants[0], "configure");
    assert!(
        shared_configure
            .iter()
            .any(|arg| arg.ends_with("libzip-build-shared")),
        "{shared_configure:?}"
    );
    let static_configure = strings(&variants[1], "configure");
    assert!(
        static_configure
            .iter()
            .any(|arg| arg.ends_with("libzip-build-static")),
        "{static_configure:?}"
    );
    let outputs = strings(libzip, "artifacts");
    assert!(
        outputs.iter().any(|path| path.contains("libzip.so")),
        "{outputs:?}"
    );
    assert!(
        outputs.iter().any(|path| path.contains("libzip.a")),
        "{outputs:?}"
    );
}

#[test]
fn bundle_dep_build_type_static_works_without_the_flag() {
    let fixture = Fixture::new("bundle");
    // 复制 recipes 再改全局层，避免动仓库文件。
    let recipes = fixture.root.join("recipes");
    copy_dir(
        &Path::new(env!("CARGO_MANIFEST_DIR")).join("recipes"),
        &recipes,
    );
    set_default_build_type(&recipes, "static");

    let output = Command::new(env!("CARGO_BIN_EXE_phprt"))
        .args(["plan", "php@8.5", "--json"])
        .arg("--root")
        .arg(&fixture.root)
        .arg("--recipes")
        .arg(&recipes)
        .output()
        .unwrap();
    assert!(
        output.status.success(),
        "plan 失败:\n{}",
        String::from_utf8_lossy(&output.stderr)
    );
    let plan: Value = serde_json::from_slice(&output.stdout).unwrap();
    assert_eq!(node(&plan, "dep:openssl")["build_type"], "static");
}

fn set_default_build_type(recipes: &Path, value: &str) {
    let defaults = recipes.join("bundles/defaults.toml");
    let text = fs::read_to_string(&defaults).unwrap();
    let mut replaced = false;
    let text: Vec<String> = text
        .lines()
        .map(|line| {
            if !replaced && line.trim_start().starts_with("dep_build_type") {
                replaced = true;
                format!("dep_build_type = \"{value}\"")
            } else {
                line.to_owned()
            }
        })
        .collect();
    fs::write(&defaults, format!("{}\n", text.join("\n"))).unwrap();
}

fn copy_dir(source: &Path, target: &Path) {
    fs::create_dir_all(target).unwrap();
    for entry in fs::read_dir(source).unwrap() {
        let entry = entry.unwrap();
        let from = entry.path();
        let to = target.join(entry.file_name());
        if entry.file_type().unwrap().is_dir() {
            copy_dir(&from, &to);
        } else {
            fs::copy(&from, &to).unwrap();
        }
    }
}
