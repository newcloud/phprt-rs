//! 主 link unit 的静态意向：只跑 `plan --json`，不下载、不编译。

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

fn nodes<'a>(plan: &'a Value, id: &str) -> Vec<&'a Value> {
    plan["order"]
        .as_array()
        .unwrap()
        .iter()
        .filter(|node| node["id"] == id)
        .collect()
}

fn node<'a>(plan: &'a Value, id: &str) -> &'a Value {
    nodes(plan, id)
        .into_iter()
        .next()
        .unwrap_or_else(|| panic!("plan 里没有 {id}"))
}

fn node_variant<'a>(plan: &'a Value, id: &str, variant: &str) -> &'a Value {
    nodes(plan, id)
        .into_iter()
        .find(|node| node["variant"] == variant)
        .unwrap_or_else(|| panic!("plan 里没有 {id}@{}", variant))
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
fn static_plan_builds_only_static_deps() {
    let fixture = Fixture::new("static");
    let plan = fixture.plan(&["--static"]);

    let openssl = node_variant(&plan, "dep:openssl", "static");
    let configure = strings(openssl, "configure");
    assert!(
        configure.iter().any(|arg| arg == "no-shared"),
        "{configure:?}"
    );
    assert!(
        !configure.iter().any(|arg| arg == "shared"),
        "{configure:?}"
    );
    let outputs = strings(openssl, "artifacts");
    assert!(
        outputs.iter().any(|path| path.ends_with("lib/libssl.a")),
        "{outputs:?}"
    );
    assert!(
        !outputs.iter().any(|path| path.contains("libssl.so")),
        "{outputs:?}"
    );
    assert_eq!(nodes(&plan, "dep:openssl").len(), 1);

    // ffi 在 bundle 里显式 mode:shared，--static 不会把它改成 fold。
    let ffi = node(&plan, "component:ffi");
    assert_eq!(ffi["mode"], "shared");
    assert_eq!(ffi["strategy"], "standalone");
    assert_eq!(node(&plan, "dep:libffi")["variant"], "shared");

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
fn default_plan_builds_only_shared_deps() {
    let fixture = Fixture::new("shared");
    let plan = fixture.plan(&[]);

    let openssl = node_variant(&plan, "dep:openssl", "shared");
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
        !outputs.iter().any(|path| path.ends_with("libssl.a")),
        "{outputs:?}"
    );
    assert_eq!(nodes(&plan, "dep:openssl").len(), 1);

    let ffi = node(&plan, "component:ffi");
    assert_eq!(ffi["mode"], "shared");
    assert_eq!(ffi["strategy"], "standalone");
}

#[test]
fn shared_component_keeps_shared_deps_under_static() {
    let fixture = Fixture::new("mixed");
    let plan = fixture.plan(&["--static", "--component", "curl=mode:shared"]);

    let openssl_variants: Vec<&str> = nodes(&plan, "dep:openssl")
        .into_iter()
        .map(node_variant_name)
        .collect();
    assert_eq!(openssl_variants.len(), 2);
    assert!(openssl_variants.contains(&"shared"), "{openssl_variants:?}");
    assert!(openssl_variants.contains(&"static"), "{openssl_variants:?}");

    let shared = node_variant(&plan, "dep:openssl", "shared");
    let configure = strings(shared, "configure");
    assert!(configure.iter().any(|arg| arg == "shared"), "{configure:?}");
    assert!(
        !configure.iter().any(|arg| arg == "no-shared"),
        "{configure:?}"
    );

    let static_ = node_variant(&plan, "dep:openssl", "static");
    let configure = strings(static_, "configure");
    assert!(
        configure.iter().any(|arg| arg == "no-shared"),
        "{configure:?}"
    );

    // libcurl 只被 shared 组件需要，只建 shared 变体。
    assert_eq!(nodes(&plan, "dep:libcurl").len(), 1);
    assert_eq!(node(&plan, "dep:libcurl")["variant"], "shared");

    let curl = node(&plan, "component:curl");
    assert_eq!(curl["mode"], "shared");
    assert_eq!(curl["strategy"], "standalone");
}

fn node_variant_name(node: &Value) -> &str {
    node["variant"].as_str().unwrap()
}

#[test]
fn dep_build_type_is_rejected() {
    let fixture = Fixture::new("rejected");
    let recipes = fixture.root.join("recipes");
    copy_dir(
        &Path::new(env!("CARGO_MANIFEST_DIR")).join("recipes"),
        &recipes,
    );
    let defaults = recipes.join("bundles/defaults.toml");
    let text = fs::read_to_string(&defaults).unwrap();
    fs::write(
        &defaults,
        format!("dep_build_type = \"static+shared\"\n{text}"),
    )
    .unwrap();

    let output = Command::new(env!("CARGO_BIN_EXE_phprt"))
        .args(["plan", "php@8.5", "--json"])
        .arg("--root")
        .arg(&fixture.root)
        .arg("--recipes")
        .arg(&recipes)
        .output()
        .unwrap();
    assert!(!output.status.success(), "dep_build_type 应该被拒绝");
    let stderr = String::from_utf8_lossy(&output.stderr);
    assert!(stderr.contains("dep_build_type"), "{stderr}");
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
