//! 产品 feature 的端到端测试：只跑 `plan` / `scheme` / `list`，不做下载和编译。
//!
//! 夹具是临时项目根 + 复制一份 recipes；用 nginx 已有的 `xcrypt` 验证选择层。

use std::fs;
use std::path::{Path, PathBuf};
use std::process::{Command, Output};

use serde_json::Value;

struct Fixture {
    root: PathBuf,
}

impl Fixture {
    fn new(name: &str) -> Self {
        let root = std::env::temp_dir().join(format!(
            "phprt-product-feature-{name}-{}",
            std::process::id()
        ));
        let _ = fs::remove_dir_all(&root);
        let source = Path::new(env!("CARGO_MANIFEST_DIR")).join("recipes");
        copy_dir(&source, &root.join("recipes"));
        Self { root }
    }

    fn recipes(&self) -> PathBuf {
        self.root.join("recipes")
    }

    fn run(&self, args: &[&str]) -> Output {
        Command::new(env!("CARGO_BIN_EXE_phprt"))
            .arg("--root")
            .arg(&self.root)
            .arg("--recipes")
            .arg(self.recipes())
            .args(args)
            .output()
            .unwrap()
    }

    fn plan_json(&self, args: &[&str]) -> Value {
        let out = self.run(args);
        assert!(
            out.status.success(),
            "plan 失败：{}\n{}",
            String::from_utf8_lossy(&out.stdout),
            String::from_utf8_lossy(&out.stderr)
        );
        serde_json::from_slice(&out.stdout).unwrap()
    }

    fn write_state(&self, state: Value) {
        let dir = self.root.join(".phprt/nginx-1.31");
        fs::create_dir_all(&dir).unwrap();
        fs::write(
            dir.join("state.json"),
            serde_json::to_string_pretty(&state).unwrap(),
        )
        .unwrap();
    }

    fn write_greatsql_state(&self, features: Value) {
        let dir = self.root.join(".phprt/greatsql-8.4");
        fs::create_dir_all(&dir).unwrap();
        let state = serde_json::json!({
            "version": 8,
            "active": true,
            "product": "greatsql",
            "series": "8.4",
            "installed_version": "8.4.4-5",
            "features": features,
            "components": {},
            "deps": {}
        });
        fs::write(
            dir.join("state.json"),
            serde_json::to_string_pretty(&state).unwrap(),
        )
        .unwrap();
    }

    fn state(&self, features: Value) -> Value {
        serde_json::json!({
            "version": 7,
            "active": true,
            "product": "nginx",
            "series": "1.31",
            "installed_version": "1.31.10",
            "features": features,
            "components": {},
            "deps": {}
        })
    }

    fn state_v9(&self, features: Value) -> Value {
        serde_json::json!({
            "version": 9,
            "active": true,
            "product": "nginx",
            "series": "1.31",
            "installed_version": "1.31.10",
            "features": features,
            "components": {},
            "deps": {}
        })
    }
}

impl Drop for Fixture {
    fn drop(&mut self) {
        let _ = fs::remove_dir_all(&self.root);
    }
}

fn nginx_configure(sim: &Value) -> String {
    let node = sim["order"]
        .as_array()
        .unwrap()
        .iter()
        .find(|node| node["name"] == "nginx")
        .expect("计划里没有 nginx");
    node["configure"]
        .as_array()
        .unwrap()
        .iter()
        .map(|item| item.as_str().unwrap())
        .collect::<Vec<_>>()
        .join(" ")
}

fn greatsql_node(sim: &Value) -> &Value {
    sim["order"]
        .as_array()
        .unwrap()
        .iter()
        .find(|node| node["name"] == "greatsql")
        .expect("计划里没有 greatsql")
}

fn greatsql_configure(sim: &Value) -> String {
    greatsql_node(sim)["configure"]
        .as_array()
        .unwrap()
        .iter()
        .map(|item| item.as_str().unwrap())
        .collect::<Vec<_>>()
        .join(" ")
}

#[test]
fn default_plan_enables_bundle_feature() {
    let f = Fixture::new("default");
    let sim = f.plan_json(&["plan", "nginx@1.31", "--json"]);
    assert_eq!(sim["features"], serde_json::json!(["xcrypt"]));
    let configure = nginx_configure(&sim);
    assert!(configure.contains("libxcrypt"), "{configure}");
    // libxcrypt 在依赖闭包里。
    let has_dep = sim["order"]
        .as_array()
        .unwrap()
        .iter()
        .any(|node| node["id"] == "dep:libxcrypt");
    assert!(has_dep, "计划里应包含 dep:libxcrypt");
}

#[test]
fn negative_feature_removes_dependency_and_flags() {
    let f = Fixture::new("negative");
    let sim = f.plan_json(&["plan", "nginx@1.31", "--feature=-xcrypt", "--json"]);
    assert!(sim.get("features").is_none(), "{sim}");
    let configure = nginx_configure(&sim);
    assert!(!configure.contains("libxcrypt"), "{configure}");
    let has_dep = sim["order"]
        .as_array()
        .unwrap()
        .iter()
        .any(|node| node["id"] == "dep:libxcrypt");
    assert!(!has_dep, "关闭 xcrypt 后不应有 dep:libxcrypt");
}

#[test]
fn unknown_feature_names_error() {
    let f = Fixture::new("unknown");
    let out = f.run(&["plan", "nginx@1.31", "--feature=nope"]);
    assert!(!out.status.success());
    let err = String::from_utf8_lossy(&out.stderr);
    assert!(err.contains("没有 feature nope"), "{err}");
    assert!(err.contains("xcrypt"), "{err}");

    let out = f.run(&["plan", "nginx@1.31", "--feature=-nope"]);
    assert!(!out.status.success());
    let err = String::from_utf8_lossy(&out.stderr);
    assert!(err.contains("没有 feature nope"), "{err}");
}

#[test]
fn scheme_exports_explicit_features() {
    let f = Fixture::new("scheme");
    f.write_state(f.state(serde_json::json!([])));

    let out = f.run(&["scheme", "nginx@1.31"]);
    assert!(
        out.status.success(),
        "{}",
        String::from_utf8_lossy(&out.stderr)
    );
    let command = String::from_utf8_lossy(&out.stdout);
    assert!(!command.contains("--feature"), "{command}");

    f.write_state(f.state(serde_json::json!(["-xcrypt"])));
    let out = f.run(&["scheme", "nginx@1.31"]);
    assert!(
        out.status.success(),
        "{}",
        String::from_utf8_lossy(&out.stderr)
    );
    let command = String::from_utf8_lossy(&out.stdout);
    assert!(command.contains("--feature '...,-xcrypt'"), "{command}");

    f.write_state(f.state(serde_json::json!(["xcrypt"])));
    let out = f.run(&["scheme", "nginx@1.31"]);
    assert!(
        out.status.success(),
        "{}",
        String::from_utf8_lossy(&out.stderr)
    );
    let command = String::from_utf8_lossy(&out.stdout);
    assert!(command.contains("--feature '...,xcrypt'"), "{command}");
}

#[test]
fn feature_expression_replaces_or_extends_bundle_defaults() {
    let f = Fixture::new("expr");

    // 没有 ... 是精确集合：不带 xcrypt。
    let sim = f.plan_json(&["plan", "nginx@1.31", "--feature", "[]", "--json"]);
    assert!(sim.get("features").is_none(), "{sim}");
    let configure = nginx_configure(&sim);
    assert!(!configure.contains("libxcrypt"), "{configure}");

    // 在默认集合上减掉 xcrypt。
    let sim = f.plan_json(&["plan", "nginx@1.31", "--feature=...,-xcrypt", "--json"]);
    assert!(sim.get("features").is_none(), "{sim}");

    // 没有 ... 的负项等价于精确空集合；M1 的 `--feature=-xcrypt` 仍能关闭默认值。
    let sim = f.plan_json(&["plan", "nginx@1.31", "--feature=-xcrypt", "--json"]);
    assert!(sim.get("features").is_none(), "{sim}");
}

#[test]
fn feature_equals_clears_state_and_returns_to_bundle_defaults() {
    let f = Fixture::new("clear");
    f.write_state(f.state_v9(serde_json::json!(["...", "-xcrypt"])));
    let sim = f.plan_json(&["plan", "nginx@1.31", "--json"]);
    assert!(sim.get("features").is_none(), "{sim}");

    let sim = f.plan_json(&["plan", "nginx@1.31", "--feature=", "--json"]);
    assert_eq!(sim["features"], serde_json::json!(["xcrypt"]), "{sim}");
}

#[test]
fn scheme_exports_explicit_empty_and_base_reference() {
    let f = Fixture::new("scheme-expr");
    f.write_state(f.state_v9(serde_json::json!(["[]"])));
    let out = f.run(&["scheme", "nginx@1.31"]);
    assert!(
        out.status.success(),
        "{}",
        String::from_utf8_lossy(&out.stderr)
    );
    let command = String::from_utf8_lossy(&out.stdout);
    assert!(command.contains("--feature '[]'"), "{command}");

    f.write_state(f.state_v9(serde_json::json!(["...", "-xcrypt"])));
    let out = f.run(&["scheme", "nginx@1.31"]);
    assert!(
        out.status.success(),
        "{}",
        String::from_utf8_lossy(&out.stderr)
    );
    let command = String::from_utf8_lossy(&out.stdout);
    assert!(command.contains("--feature '...,-xcrypt'"), "{command}");
}

#[test]
fn v7_state_loads_and_list_shows_features() {
    let f = Fixture::new("migrate");
    f.write_state(f.state(serde_json::json!([])));

    let out = f.run(&["list", "nginx@1.31"]);
    assert!(
        out.status.success(),
        "{}",
        String::from_utf8_lossy(&out.stderr)
    );
    let text = String::from_utf8_lossy(&out.stdout);
    assert!(text.contains("feature"), "{text}");
    assert!(text.contains("xcrypt"), "{text}");
}

#[test]
fn default_greatsql_plan_disables_rocksdb_and_router() {
    let f = Fixture::new("greatsql-default");
    let sim = f.plan_json(&["plan", "greatsql@8.4", "--json"]);
    assert!(sim.get("features").is_none(), "{sim}");
    let configure = greatsql_configure(&sim);
    assert!(configure.contains("-DWITH_ROCKSDB=OFF"), "{configure}");
    assert!(!configure.contains("-DWITH_ROCKSDB=ON"), "{configure}");
    assert!(configure.contains("-DWITH_ROUTER=OFF"), "{configure}");
    assert!(!configure.contains("-DWITH_ROUTER=ON"), "{configure}");
    let artifacts = greatsql_node(&sim)["artifacts"].as_array().unwrap();
    assert_eq!(artifacts, &[serde_json::json!("bin/mysqld")]);
}

#[test]
fn rocksdb_feature_switches_configure_and_artifacts() {
    let f = Fixture::new("greatsql-rocksdb");
    let sim = f.plan_json(&["plan", "greatsql@8.4", "--feature", "rocksdb", "--json"]);
    assert_eq!(sim["features"], serde_json::json!(["rocksdb"]));
    let configure = greatsql_configure(&sim);
    assert!(configure.contains("-DWITH_ROCKSDB=ON"), "{configure}");
    assert!(!configure.contains("-DWITH_ROCKSDB=OFF"), "{configure}");
    let artifacts = greatsql_node(&sim)["artifacts"].as_array().unwrap();
    assert!(
        artifacts.contains(&serde_json::json!("lib/plugin/ha_rocksdb.so")),
        "{artifacts:?}"
    );
}

#[test]
fn router_feature_switches_configure_and_artifacts() {
    let f = Fixture::new("greatsql-router");
    let sim = f.plan_json(&["plan", "greatsql@8.4", "--feature", "router", "--json"]);
    assert_eq!(sim["features"], serde_json::json!(["router"]));
    let configure = greatsql_configure(&sim);
    assert!(configure.contains("-DWITH_ROUTER=ON"), "{configure}");
    assert!(!configure.contains("-DWITH_ROUTER=OFF"), "{configure}");
    assert!(configure.contains("-DWITH_ROCKSDB=OFF"), "{configure}");
    let artifacts = greatsql_node(&sim)["artifacts"].as_array().unwrap();
    assert!(
        artifacts.contains(&serde_json::json!("bin/mysqlrouter")),
        "{artifacts:?}"
    );
    assert!(
        artifacts.contains(&serde_json::json!("bin/mysqlrouter_keyring")),
        "{artifacts:?}"
    );
    assert!(
        !artifacts.contains(&serde_json::json!("lib/plugin/ha_rocksdb.so")),
        "{artifacts:?}"
    );
}

#[test]
fn greatsql_scheme_roundtrips_rocksdb() {
    let f = Fixture::new("greatsql-scheme");
    f.write_greatsql_state(serde_json::json!(["rocksdb"]));

    let out = f.run(&["scheme", "greatsql@8.4"]);
    assert!(
        out.status.success(),
        "{}",
        String::from_utf8_lossy(&out.stderr)
    );
    let command = String::from_utf8_lossy(&out.stdout);
    assert!(command.contains("--feature '...,rocksdb'"), "{command}");
}

#[test]
fn greatsql_list_shows_feature_desc() {
    let f = Fixture::new("greatsql-list");
    let out = f.run(&["list", "greatsql@8.4"]);
    assert!(
        out.status.success(),
        "{}",
        String::from_utf8_lossy(&out.stderr)
    );
    let text = String::from_utf8_lossy(&out.stdout);
    assert!(text.contains("rocksdb"), "{text}");
    assert!(text.contains("RocksDB 存储引擎"), "{text}");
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
