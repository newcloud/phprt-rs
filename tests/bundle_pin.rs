//! Bundle 补丁版本 pin：版本解析、错误处理和不同 Bundle 的隔离。
//!
//! 只跑 `plan --json`，不下载、不编译；夹具复制仓库的 packages/ 和 bundles/，
//! 用真实 catalog 的多个补丁版本验证 pin 不会回落到线内最新补丁。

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
            std::env::temp_dir().join(format!("phprt-bundle-pin-{name}-{}", std::process::id()));
        let _ = fs::remove_dir_all(&root);
        fs::create_dir_all(&root).unwrap();
        let repo = Path::new(env!("CARGO_MANIFEST_DIR"));
        copy_dir(&repo.join("packages"), &root.join("packages"));
        copy_dir(&repo.join("bundles"), &root.join("bundles"));
        Self { root }
    }

    fn bundle_path(&self, name: &str) -> PathBuf {
        for product in ["php", "nginx"] {
            let path = self.root.join("bundles/product").join(product).join(name);
            if path.exists() {
                return path;
            }
        }
        self.root.join("bundles/product/php").join(name)
    }

    /// 把 bundle 里某一行（例如 `openssl = "3.5"`）改写成带 pin 的声明。
    fn set_pin(&self, bundle: &str, name: &str, line: &str, pin: &str) {
        let path = self.bundle_path(bundle);
        let text = fs::read_to_string(&path).unwrap();
        let needle = format!("{name} = \"{line}\"");
        assert!(
            text.contains(&needle),
            "{} 里找不到 {needle:?}",
            path.display()
        );
        let replacement = format!("{name} = {{ version = \"{line}\", pin = \"{pin}\" }}");
        fs::write(&path, text.replacen(&needle, &replacement, 1)).unwrap();
    }

    fn run(&self, args: &[&str]) -> Output {
        Command::new(env!("CARGO_BIN_EXE_phprt"))
            .arg("--root")
            .arg(&self.root)
            .args(args)
            .output()
            .unwrap()
    }

    fn plan_json(&self, target: &str, extra: &[&str]) -> Value {
        let out = self.run(&[&["plan", target, "--json"][..], extra].concat());
        assert!(
            out.status.success(),
            "plan 失败：{}\n{}",
            String::from_utf8_lossy(&out.stdout),
            String::from_utf8_lossy(&out.stderr)
        );
        serde_json::from_slice(&out.stdout).unwrap()
    }
}

impl Drop for Fixture {
    fn drop(&mut self) {
        let _ = fs::remove_dir_all(&self.root);
    }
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

fn node<'a>(sim: &'a Value, id: &str) -> &'a Value {
    sim["order"]
        .as_array()
        .unwrap()
        .iter()
        .find(|node| node["id"] == id)
        .unwrap_or_else(|| panic!("计划里没有 {id}"))
}

fn version<'a>(sim: &'a Value, id: &str) -> &'a str {
    node(sim, id)["version"].as_str().unwrap()
}

#[test]
fn bundle_pin_selects_exact_dep_and_component_patches() {
    let f = Fixture::new("select");
    let sim = f.plan_json("php@8.5", &[]);
    assert_eq!(version(&sim, "dep:openssl"), "3.5.10");

    f.set_pin("php@8.5.toml", "openssl", "3.5", "3.5.9");
    f.set_pin("php@8.5.toml", "swoole", "6.2", "6.2.5");
    let sim = f.plan_json("php@8.5", &["--component", "swoole"]);
    assert_eq!(version(&sim, "dep:openssl"), "3.5.9");
    assert_eq!(version(&sim, "component:swoole"), "6.2.5");
}

#[test]
fn bundle_pin_accepts_date_snapshot_versions() {
    let f = Fixture::new("luajit");
    let args = ["--component", "lua-nginx-module"];
    let sim = f.plan_json("nginx@1.30", &args);
    assert_eq!(version(&sim, "dep:luajit"), "2.1-20261117");
    f.set_pin("nginx@1.30.toml", "luajit", "2.1", "2.1");
    let sim = f.plan_json("nginx@1.30", &args);
    assert_eq!(version(&sim, "dep:luajit"), "2.1");
}

#[test]
fn bundle_pin_does_not_leak_to_other_bundles() {
    let f = Fixture::new("isolated");
    f.set_pin("php@8.5.toml", "openssl", "3.5", "3.5.9");

    let alt = fs::read_to_string(f.bundle_path("php@8.5.toml")).unwrap();
    let alt = alt
        .replace("tag = \"default\"", "tag = \"pinned-alt\"")
        .replace("pin = \"3.5.9\"", "pin = \"3.5.8\"");
    fs::write(f.bundle_path("php-pinned-alt@8.5.toml"), alt).unwrap();

    let default = f.plan_json("php@8.5", &[]);
    assert_eq!(version(&default, "dep:openssl"), "3.5.9");
    let pinned_alt = f.plan_json("php-pinned-alt@8.5", &[]);
    assert_eq!(version(&pinned_alt, "dep:openssl"), "3.5.8");
    let other_series = f.plan_json("php@8.6", &[]);
    assert_eq!(version(&other_series, "dep:openssl"), "3.5.10");
}

#[test]
fn bundle_pin_missing_or_outside_constraint_is_an_error() {
    let f = Fixture::new("errors");
    f.set_pin("php@8.5.toml", "openssl", "3.5", "3.5.99");
    let out = f.run(&["plan", "php@8.5", "--json"]);
    assert!(!out.status.success(), "不存在的 pin 必须失败");
    let err = String::from_utf8_lossy(&out.stderr);
    assert!(err.contains("pin 3.5.99"), "{err}");
    assert!(err.contains("不在 catalog"), "{err}");
    assert!(
        !out.stdout.windows(6).any(|w| w == b"3.5.10"),
        "不能回落最新补丁"
    );

    let path = f.bundle_path("php@8.5.toml");
    let text = fs::read_to_string(&path).unwrap();
    fs::write(&path, text.replace("pin = \"3.5.99\"", "pin = \"4.0.0\"")).unwrap();
    let out = f.run(&["plan", "php@8.5", "--json"]);
    assert!(!out.status.success(), "不满足版本约束的 pin 必须失败");
    let err = String::from_utf8_lossy(&out.stderr);
    assert!(err.contains("pin 4.0.0"), "{err}");
    assert!(err.contains("不满足版本约束 3.5"), "{err}");
}
