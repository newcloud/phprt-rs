//! 产品段（`--sapi` / `--modules` / `--thread-safety`）的端到端测试：只跑 `plan`。

use std::fs;
use std::path::{Path, PathBuf};
use std::process::{Command, Output};

use serde_json::Value;

struct Fixture {
    root: PathBuf,
}

impl Fixture {
    fn new(name: &str) -> Self {
        let root = std::env::temp_dir().join(format!("phprt-sapi-{name}-{}", std::process::id()));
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

    fn plan(&self, sapi: &str) -> Value {
        self.plan_args(&["plan", "php@8.5", "--json", "--sapi", sapi])
    }

    fn plan_args(&self, args: &[&str]) -> Value {
        let out = self.run(args);
        assert!(
            out.status.success(),
            "plan 失败：{}\n{}",
            String::from_utf8_lossy(&out.stdout),
            String::from_utf8_lossy(&out.stderr)
        );
        serde_json::from_slice(&out.stdout).unwrap()
    }

    fn plan_default(&self) -> Value {
        let out = self.run(&["plan", "php@8.5", "--json"]);
        assert!(
            out.status.success(),
            "plan 失败：{}\n{}",
            String::from_utf8_lossy(&out.stdout),
            String::from_utf8_lossy(&out.stderr)
        );
        serde_json::from_slice(&out.stdout).unwrap()
    }
}

fn product_configure(plan: &Value) -> Vec<String> {
    plan["order"]
        .as_array()
        .unwrap()
        .iter()
        .find(|node| node["kind"] == "product")
        .unwrap()["configure"]
        .as_array()
        .unwrap()
        .iter()
        .map(|item| item.as_str().unwrap().to_owned())
        .collect()
}

fn product_artifacts(plan: &Value) -> Vec<String> {
    plan["order"]
        .as_array()
        .unwrap()
        .iter()
        .find(|node| node["kind"] == "product")
        .unwrap()["artifacts"]
        .as_array()
        .unwrap()
        .iter()
        .map(|item| item.as_str().unwrap().to_owned())
        .collect()
}

fn has(flags: &[String], flag: &str) -> bool {
    flags.iter().any(|item| item == flag)
}

fn copy_dir(from: &Path, to: &Path) {
    fs::create_dir_all(to).unwrap();
    for entry in fs::read_dir(from).unwrap() {
        let entry = entry.unwrap();
        let path = entry.path();
        let dest = to.join(entry.file_name());
        if path.is_dir() {
            copy_dir(&path, &dest);
        } else {
            fs::copy(&path, &dest).unwrap();
        }
    }
}

#[test]
fn default_sapi_comes_from_bundle() {
    let fixture = Fixture::new("default");
    let plan = fixture.plan_default();
    assert_eq!(plan["sapi"], serde_json::json!({"cli": {}}));
    let flags = product_configure(&plan);
    assert!(has(&flags, "--enable-cli"), "{flags:?}");
    assert!(has(&flags, "--disable-cgi"), "{flags:?}");
    assert!(!has(&flags, "--enable-fpm"), "{flags:?}");
    assert!(!has(&flags, "--disable-fpm"), "{flags:?}");
    let _ = fs::remove_dir_all(&fixture.root);
}

#[test]
fn selected_and_unselected_sapis_apply_their_flags() {
    let fixture = Fixture::new("flags");
    let plan = fixture.plan("cli,fpm=user:www-data,group:www-data");
    let flags = product_configure(&plan);
    assert!(has(&flags, "--enable-cli"), "{flags:?}");
    assert!(has(&flags, "--enable-fpm"), "{flags:?}");
    assert!(has(&flags, "--disable-cgi"), "{flags:?}");
    assert!(has(&flags, "--with-fpm-user=www-data"), "{flags:?}");
    assert!(has(&flags, "--with-fpm-group=www-data"), "{flags:?}");
    assert!(!has(&flags, "--disable-fpm"), "{flags:?}");
    let _ = fs::remove_dir_all(&fixture.root);
}

#[test]
fn php_embed_and_embed_static_are_mutually_exclusive() {
    let fixture = Fixture::new("embed-conflict");
    let out = fixture.run(&["plan", "php@8.6", "--sapi", "cli,embed,embed-static"]);
    assert!(
        !out.status.success(),
        "同时选 embed 和 embed-static 应该失败"
    );
    let err = String::from_utf8_lossy(&out.stderr);
    assert!(err.contains("选择冲突"), "{err}");
    assert!(err.contains("embed-static"), "{err}");

    let plan = fixture.plan_args(&["plan", "php@8.6", "--json", "--sapi", "cli,embed-static"]);
    let flags = product_configure(&plan);
    assert!(has(&flags, "--enable-embed=static"), "{flags:?}");
    assert!(!has(&flags, "--enable-embed"), "{flags:?}");
    let artifacts = product_artifacts(&plan);
    assert!(
        artifacts.iter().any(|path| path == "lib/libphp.a"),
        "{artifacts:?}"
    );
    assert!(
        !artifacts.iter().any(|path| path == "lib/libphp.so"),
        "{artifacts:?}"
    );
    let _ = fs::remove_dir_all(&fixture.root);
}

#[test]
fn unselected_cli_gets_disable_flag() {
    let fixture = Fixture::new("fpm-only");
    let plan = fixture.plan("fpm");
    let flags = product_configure(&plan);
    assert!(has(&flags, "--disable-cli"), "{flags:?}");
    assert!(has(&flags, "--enable-fpm"), "{flags:?}");
    assert!(!has(&flags, "--disable-fpm"), "{flags:?}");
    let _ = fs::remove_dir_all(&fixture.root);
}

#[test]
fn sapi_order_does_not_change_identity() {
    let fixture = Fixture::new("order");
    let a = fixture.plan("cli,fpm=user:www-data,group:www-data");
    let b = fixture.plan("fpm=group:www-data,user:www-data,cli");
    assert_eq!(a["sapi"], b["sapi"]);
    let _ = fs::remove_dir_all(&fixture.root);
}

#[test]
fn unknown_sapi_and_config_are_errors() {
    let fixture = Fixture::new("errors");
    for (spec, expected) in [
        ("nope", "不受"),
        ("cli=user:x", "没有配置项"),
        ("fpm=user:[a,b]", "不能传列表"),
    ] {
        let out = fixture.run(&["plan", "php@8.5", "--sapi", spec]);
        assert!(!out.status.success(), "{spec} 应该失败");
        let err = String::from_utf8_lossy(&out.stderr);
        assert!(err.contains(expected), "{spec}: {err}");
    }
    let _ = fs::remove_dir_all(&fixture.root);
}

#[test]
fn nginx_modules_default_to_all_declared() {
    let fixture = Fixture::new("nginx-modules");
    let plan = fixture.plan_args(&["plan", "nginx@1.29", "--json"]);
    assert_eq!(
        plan["modules"],
        serde_json::json!({"http_ssl": {}, "http_v2": {}, "http_stub_status": {}})
    );
    let flags = product_configure(&plan);
    assert!(has(&flags, "--with-http_ssl_module"), "{flags:?}");
    assert!(has(&flags, "--with-http_v2_module"), "{flags:?}");
    assert!(has(&flags, "--with-http_stub_status_module"), "{flags:?}");
    let _ = fs::remove_dir_all(&fixture.root);
}

#[test]
fn nginx_modules_can_be_narrowed() {
    let fixture = Fixture::new("nginx-modules-narrow");
    let plan = fixture.plan_args(&["plan", "nginx@1.29", "--json", "--modules", "http_ssl"]);
    let flags = product_configure(&plan);
    assert!(has(&flags, "--with-http_ssl_module"), "{flags:?}");
    assert!(!has(&flags, "--with-http_v2_module"), "{flags:?}");
    assert!(!has(&flags, "--with-http_stub_status_module"), "{flags:?}");
    let _ = fs::remove_dir_all(&fixture.root);
}

#[test]
fn php_rejects_modules() {
    let fixture = Fixture::new("php-modules");
    let out = fixture.run(&["plan", "php@8.6", "--modules", "http_ssl"]);
    assert!(!out.status.success());
    let err = String::from_utf8_lossy(&out.stderr);
    assert!(err.contains("没有声明 modules 段"), "{err}");
    let _ = fs::remove_dir_all(&fixture.root);
}

#[test]
fn products_without_sapi_reject_the_flag() {
    let fixture = Fixture::new("nginx");
    let out = fixture.run(&["plan", "nginx@1.29", "--sapi", "cli"]);
    assert!(!out.status.success());
    let err = String::from_utf8_lossy(&out.stderr);
    assert!(err.contains("没有声明 sapi 段"), "{err}");
    let _ = fs::remove_dir_all(&fixture.root);
}

#[test]
fn add_does_not_accept_sapi() {
    let fixture = Fixture::new("add");
    let out = fixture.run(&["add", "php@8.5", "swoole", "--sapi", "cli"]);
    assert!(!out.status.success());
    let err = String::from_utf8_lossy(&out.stderr);
    assert!(err.contains("unexpected argument"), "{err}");
    let _ = fs::remove_dir_all(&fixture.root);
}

#[test]
fn thread_safety_defaults_to_nts() {
    let fixture = Fixture::new("ts-default");
    let plan = fixture.plan_default();
    let flags = product_configure(&plan);
    assert!(!has(&flags, "--enable-zts"), "{flags:?}");
    let _ = fs::remove_dir_all(&fixture.root);
}

#[test]
fn zts_adds_its_flag() {
    let fixture = Fixture::new("ts-zts");
    let plan = fixture.plan_args(&["plan", "php@8.5", "--json", "--thread-safety", "zts"]);
    let flags = product_configure(&plan);
    assert!(has(&flags, "--enable-zts"), "{flags:?}");
    let _ = fs::remove_dir_all(&fixture.root);
}

#[test]
fn php74_uses_maintainer_zts() {
    let fixture = Fixture::new("ts-74");
    let plan = fixture.plan_args(&["plan", "php@7.4", "--json", "--thread-safety", "zts"]);
    let flags = product_configure(&plan);
    assert!(has(&flags, "--enable-maintainer-zts"), "{flags:?}");
    assert!(!has(&flags, "--enable-zts"), "{flags:?}");
    let _ = fs::remove_dir_all(&fixture.root);
}

#[test]
fn unknown_thread_safety_is_an_error() {
    let fixture = Fixture::new("ts-unknown");
    let out = fixture.run(&["plan", "php@8.5", "--thread-safety", "nope"]);
    assert!(!out.status.success());
    let err = String::from_utf8_lossy(&out.stderr);
    assert!(err.contains("不受支持"), "{err}");
    let _ = fs::remove_dir_all(&fixture.root);
}

#[test]
#[ignore = "slow: 覆盖 7.4–8.5 的全部系列；完整验收用 cargo test -- --include-ignored"]
fn embed_is_available_before_86_without_cli() {
    let fixture = Fixture::new("embed-old-series");
    for series in ["7.4", "8.0", "8.1", "8.2", "8.3", "8.4", "8.5"] {
        let target = format!("php@{series}");
        let plan = fixture.plan_args(&["plan", &target, "--json", "--sapi", "cli,embed"]);
        let flags = product_configure(&plan);
        assert!(has(&flags, "--enable-embed"), "{series}: {flags:?}");
        let artifacts: Vec<&str> = plan["order"]
            .as_array()
            .unwrap()
            .iter()
            .find(|node| node["kind"] == "product")
            .unwrap()["artifacts"]
            .as_array()
            .unwrap()
            .iter()
            .map(|item| item.as_str().unwrap())
            .collect();
        let artifact = if series == "7.4" {
            "lib/libphp7.so"
        } else {
            "lib/libphp.so"
        };
        assert!(artifacts.contains(&artifact), "{series}: {artifacts:?}");
    }

    // 8.5 不要求 embed 依赖 cli；8.6 才要求（见 embed_requires_cli）。
    let plan = fixture.plan_args(&["plan", "php@8.5", "--json", "--sapi", "embed"]);
    assert!(has(&product_configure(&plan), "--enable-embed"));
    let _ = fs::remove_dir_all(&fixture.root);
}

#[test]
#[ignore = "slow: 覆盖 7.4–8.5 的全部系列；完整验收用 cargo test -- --include-ignored"]
fn embed_static_is_available_before_86() {
    let fixture = Fixture::new("embed-static-old-series");
    for series in ["7.4", "8.0", "8.1", "8.2", "8.3", "8.4", "8.5"] {
        let target = format!("php@{series}");
        let plan = fixture.plan_args(&["plan", &target, "--json", "--sapi", "cli,embed-static"]);
        let flags = product_configure(&plan);
        assert!(has(&flags, "--enable-embed=static"), "{series}: {flags:?}");
        let artifacts = product_artifacts(&plan);
        let artifact = if series == "7.4" {
            "lib/libphp7.a"
        } else {
            "lib/libphp.a"
        };
        assert!(
            artifacts.iter().any(|path| path == artifact),
            "{series}: {artifacts:?}"
        );
        assert!(
            !artifacts.iter().any(|path| path.ends_with(".so")),
            "{series}: {artifacts:?}"
        );
    }

    // 7.4～8.5 的静态 embed 不依赖 cli，可以单独选。
    let plan = fixture.plan_args(&["plan", "php@8.5", "--json", "--sapi", "embed-static"]);
    assert!(has(&product_configure(&plan), "--enable-embed=static"));

    // 互斥在所有版本都生效，不只是 8.6。
    let out = fixture.run(&["plan", "php@8.5", "--sapi", "cli,embed,embed-static"]);
    assert!(!out.status.success(), "8.5 同时选两种 embed 应该失败");
    let err = String::from_utf8_lossy(&out.stderr);
    assert!(err.contains("选择冲突"), "{err}");
    let _ = fs::remove_dir_all(&fixture.root);
}

#[test]
fn embed_requires_cli() {
    let fixture = Fixture::new("embed-needs-cli");
    let out = fixture.run(&["plan", "php@8.6", "--sapi", "embed"]);
    assert!(!out.status.success());
    let err = String::from_utf8_lossy(&out.stderr);
    assert!(err.contains("不满足依赖"), "{err}");
    assert!(err.contains("需要 cli"), "{err}");
    assert!(err.contains("--sapi=cli,embed"), "{err}");
    let _ = fs::remove_dir_all(&fixture.root);
}

#[test]
fn embed_adds_the_shared_library() {
    let fixture = Fixture::new("embed-ok");
    let plan = fixture.plan_args(&["plan", "php@8.6", "--json", "--sapi", "cli,embed"]);
    let flags = product_configure(&plan);
    assert!(has(&flags, "--enable-embed"), "{flags:?}");
    let artifacts: Vec<&str> = plan["order"]
        .as_array()
        .unwrap()
        .iter()
        .find(|node| node["kind"] == "product")
        .unwrap()["artifacts"]
        .as_array()
        .unwrap()
        .iter()
        .map(|item| item.as_str().unwrap())
        .collect();
    assert!(artifacts.contains(&"lib/libphp.so"), "{artifacts:?}");
    let _ = fs::remove_dir_all(&fixture.root);
}

#[test]
fn configure_appends_extra_arguments_in_order() {
    let fixture = Fixture::new("configure-order");
    let plan = fixture.plan_args(&[
        "plan",
        "php@8.6",
        "--json",
        "--configure=--disable-zend-signals",
        "--configure=--enable-zend-max-execution-timers",
    ]);
    let flags = product_configure(&plan);
    assert_eq!(
        &flags[flags.len() - 2..],
        [
            "--disable-zend-signals",
            "--enable-zend-max-execution-timers"
        ],
        "{flags:?}"
    );
    let _ = fs::remove_dir_all(&fixture.root);
}

#[test]
fn configure_is_php_only() {
    let fixture = Fixture::new("configure-php-only");
    let out = fixture.run(&["plan", "nginx@1.29", "--configure=--with-debug"]);
    assert!(!out.status.success());
    let err = String::from_utf8_lossy(&out.stderr);
    assert!(err.contains("没有声明 configure 段"), "{err}");
    let _ = fs::remove_dir_all(&fixture.root);
}
