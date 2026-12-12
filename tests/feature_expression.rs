//! 三层 feature 的集合表达式（`...` / `-名字` / `[]`）的端到端测试。
//!
//! 只跑 `plan` / `scheme`，不做下载和编译。依赖层用 PHP 的 libcurl 验证：
//! 组件 `dep:` 是 delta，`--dep feature:[...]` 是依赖自己的表达式。

use std::fs;
use std::path::{Path, PathBuf};
use std::process::{Command, Output};

use serde_json::Value;

struct Fixture {
    root: PathBuf,
}

impl Fixture {
    fn new(name: &str) -> Self {
        let root =
            std::env::temp_dir().join(format!("phprt-feature-expr-{name}-{}", std::process::id()));
        let _ = fs::remove_dir_all(&root);
        let source = Path::new(env!("CARGO_MANIFEST_DIR")).join("recipes");
        copy_dir(&source, &root.join("recipes"));
        Self { root }
    }

    fn run(&self, args: &[&str]) -> Output {
        Command::new(env!("CARGO_BIN_EXE_phprt"))
            .arg("--root")
            .arg(&self.root)
            .arg("--recipes")
            .arg(self.root.join("recipes"))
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
        let dir = self.root.join(".phprt/php-8.5");
        fs::create_dir_all(&dir).unwrap();
        fs::write(
            dir.join("state.json"),
            serde_json::to_string_pretty(&state).unwrap(),
        )
        .unwrap();
    }
}

impl Drop for Fixture {
    fn drop(&mut self) {
        let _ = fs::remove_dir_all(&self.root);
    }
}

fn dep_node<'a>(sim: &'a Value, name: &str) -> &'a Value {
    sim["order"]
        .as_array()
        .unwrap()
        .iter()
        .find(|node| node["kind"] == "dep" && node["name"] == name)
        .unwrap_or_else(|| panic!("计划里没有 dep:{name}"))
}

fn dep_features(sim: &Value, name: &str) -> Vec<String> {
    dep_node(sim, name)["features"]
        .as_array()
        .map(|items| {
            items
                .iter()
                .map(|item| item.as_str().unwrap().to_owned())
                .collect()
        })
        .unwrap_or_default()
}

fn dep_configure(sim: &Value, name: &str) -> String {
    dep_node(sim, name)["configure"]
        .as_array()
        .unwrap()
        .iter()
        .map(|item| item.as_str().unwrap())
        .collect::<Vec<_>>()
        .join(" ")
}

#[test]
fn component_dep_is_a_delta_over_bundle_defaults() {
    let f = Fixture::new("dep-delta");
    let sim = f.plan_json(&["plan", "php@8.5", "--component", "curl", "--json"]);
    assert_eq!(
        dep_features(&sim, "libcurl"),
        ["libidn2", "nghttp2", "ssl", "zlib"]
    );

    let sim = f.plan_json(&[
        "plan",
        "php@8.5",
        "--component",
        "curl=dep:libcurl[brotli]",
        "--json",
    ]);
    assert_eq!(
        dep_features(&sim, "libcurl"),
        ["brotli", "libidn2", "nghttp2", "ssl", "zlib"]
    );
    assert!(
        dep_configure(&sim, "libcurl").contains("--with-brotli"),
        "{sim}"
    );
}

#[test]
fn dep_expression_without_base_replaces_defaults() {
    let f = Fixture::new("dep-replace");
    let sim = f.plan_json(&[
        "plan",
        "php@8.5",
        "--dep",
        "libcurl=feature:[brotli]",
        "--json",
    ]);
    assert_eq!(dep_features(&sim, "libcurl"), ["brotli"]);
    let configure = dep_configure(&sim, "libcurl");
    assert!(configure.contains("--with-brotli"), "{configure}");
    assert!(configure.contains("--without-ssl"), "{configure}");
    assert!(configure.contains("--without-nghttp2"), "{configure}");
}

#[test]
fn dep_expression_with_base_extends_defaults() {
    let f = Fixture::new("dep-base");
    let sim = f.plan_json(&[
        "plan",
        "php@8.5",
        "--dep",
        "libcurl=feature:[...,brotli]",
        "--json",
    ]);
    assert_eq!(
        dep_features(&sim, "libcurl"),
        ["brotli", "libidn2", "nghttp2", "ssl", "zlib"]
    );
    let configure = dep_configure(&sim, "libcurl");
    assert!(configure.contains("--with-brotli"), "{configure}");
    assert!(configure.contains("--with-openssl"), "{configure}");
}

#[test]
fn dep_expression_explicit_empty_disables_everything() {
    let f = Fixture::new("dep-empty");
    let sim = f.plan_json(&["plan", "php@8.5", "--dep", "libcurl=feature:[]", "--json"]);
    assert!(dep_features(&sim, "libcurl").is_empty(), "{sim}");
    let configure = dep_configure(&sim, "libcurl");
    assert!(!configure.contains("--with-openssl"), "{configure}");
    assert!(!configure.contains("--with-brotli"), "{configure}");
}

#[test]
fn scheme_keeps_dep_expression_tokens() {
    let f = Fixture::new("dep-scheme");
    f.write_state(serde_json::json!({
        "version": 9,
        "active": true,
        "product": "php",
        "series": "8.5",
        "installed_version": "8.5.13",
        "features": [],
        "components": {
            "curl": {
                "line": "",
                "version": "8.5.13",
                "mode": "static",
                "installed": true,
                "deps": { "libcurl": ["...", "brotli"] },
                "features": []
            }
        },
        "deps": {
            "libcurl": {
                "line": "8.23",
                "version": "8.23.0",
                "features": ["...", "brotli"]
            }
        }
    }));

    let out = f.run(&["scheme", "php@8.5"]);
    assert!(
        out.status.success(),
        "{}",
        String::from_utf8_lossy(&out.stderr)
    );
    let command = String::from_utf8_lossy(&out.stdout);
    assert!(command.contains("dep:libcurl[...,brotli]"), "{command}");
    assert!(command.contains("feature:[...,brotli]"), "{command}");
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
