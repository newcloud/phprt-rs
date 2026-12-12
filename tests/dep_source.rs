//! 依赖来源声明的归属：消费边声明、bundle 默认、非 managed 短路。
//!
//! 只跑 `plan` / `scheme`，不下载、不编译。

use std::fs;
use std::path::{Path, PathBuf};
use std::process::{Command, Output};

use serde_json::Value;

fn recipes() -> PathBuf {
    Path::new(env!("CARGO_MANIFEST_DIR")).join("recipes")
}

fn new_root(name: &str) -> PathBuf {
    let root = std::env::temp_dir().join(format!("phprt-dep-source-{name}-{}", std::process::id()));
    let _ = fs::remove_dir_all(&root);
    fs::create_dir_all(&root).unwrap();
    root
}

fn run(root: &Path, recipes: &Path, args: &[&str]) -> Output {
    Command::new(env!("CARGO_BIN_EXE_phprt"))
        .args(args)
        .arg("--root")
        .arg(root)
        .arg("--recipes")
        .arg(recipes)
        .output()
        .unwrap()
}

fn plan(root: &Path, args: &[&str]) -> Value {
    let mut full = vec!["plan", "greatsql@8.4", "--json"];
    full.extend_from_slice(args);
    let output = run(root, &recipes(), &full);
    assert!(
        output.status.success(),
        "plan 失败:\n{}",
        String::from_utf8_lossy(&output.stderr)
    );
    serde_json::from_slice(&output.stdout).unwrap()
}

fn plan_err(root: &Path, product: &str, args: &[&str]) -> String {
    let mut full = vec!["plan", product, "--json"];
    full.extend_from_slice(args);
    let output = run(root, &recipes(), &full);
    assert!(!output.status.success(), "plan 应该失败: {args:?}");
    String::from_utf8_lossy(&output.stderr).into_owned()
}

fn dep_ids(plan: &Value) -> Vec<String> {
    plan["order"]
        .as_array()
        .unwrap()
        .iter()
        .filter(|node| node["kind"] == "dep")
        .map(|node| node["id"].as_str().unwrap().to_owned())
        .collect()
}

fn product_configure(plan: &Value, prefix: &str) -> String {
    let product = plan["order"]
        .as_array()
        .unwrap()
        .iter()
        .find(|node| node["kind"] == "product")
        .unwrap();
    product["configure"]
        .as_array()
        .unwrap()
        .iter()
        .map(|arg| arg.as_str().unwrap())
        .find(|arg| arg.starts_with(prefix))
        .unwrap_or_else(|| panic!("configure 里没有 {prefix}"))
        .to_owned()
}

fn has_configure(plan: &Value, prefix: &str) -> bool {
    plan["order"]
        .as_array()
        .unwrap()
        .iter()
        .find(|node| node["kind"] == "product")
        .unwrap()["configure"]
        .as_array()
        .unwrap()
        .iter()
        .any(|arg| arg.as_str().unwrap().starts_with(prefix))
}

#[test]
fn greatsql_default_sources_build_managed_deps() {
    let root = new_root("default");
    let plan = plan(&root, &[]);
    assert_eq!(
        dep_ids(&plan),
        [
            "dep:openssl",
            "dep:libaio",
            "dep:ncurses",
            "dep:zlib",
            "dep:zstd",
            "dep:icu",
            "dep:libunistring",
            "dep:libidn2",
            "dep:nghttp2",
            "dep:libcurl",
        ]
    );
    // MySQL 的 zlib / zstd 模块只认 bundled / system：managed 要翻成 system，
    // 再用前缀变量指定 phprt 构建的那份。
    assert_eq!(
        product_configure(&plan, "-DWITH_ZLIB="),
        "-DWITH_ZLIB=system"
    );
    assert!(
        product_configure(&plan, "-DZLIB_ROOT=")
            .starts_with("-DZLIB_ROOT=.phprt/opt/zlib-ng-compat-")
    );
    assert_eq!(
        product_configure(&plan, "-DWITH_ZSTD="),
        "-DWITH_ZSTD=system"
    );
    assert!(
        product_configure(&plan, "-DCMAKE_PREFIX_PATH=")
            .starts_with("-DCMAKE_PREFIX_PATH=.phprt/opt/zstd-")
    );
    assert!(product_configure(&plan, "-DWITH_ICU=").starts_with("-DWITH_ICU=.phprt/opt/icu-"));
    assert!(
        product_configure(&plan, "-DWITH_CURL=").starts_with("-DWITH_CURL=.phprt/opt/libcurl-")
    );
    assert_eq!(
        product_configure(&plan, "-DWITH_LZ4="),
        "-DWITH_LZ4=bundled"
    );
    assert_eq!(
        product_configure(&plan, "-DWITH_SS"),
        "-DWITH_SSL=.phprt/opt/openssl-<build_id>"
    );
    let _ = fs::remove_dir_all(&root);
}

#[test]
fn greatsql_source_switch_changes_graph_and_configure() {
    let root = new_root("switch");

    let system = plan(&root, &["--dep", "icu=source:system"]);
    assert!(!dep_ids(&system).iter().any(|id| id == "dep:icu"));
    assert_eq!(
        product_configure(&system, "-DWITH_ICU="),
        "-DWITH_ICU=system"
    );

    let bundled = plan(&root, &["--dep", "icu=source:bundled"]);
    assert!(!dep_ids(&bundled).iter().any(|id| id == "dep:icu"));
    assert_eq!(
        product_configure(&bundled, "-DWITH_ICU="),
        "-DWITH_ICU=bundled"
    );

    let managed = plan(&root, &["--dep", "icu=source:managed"]);
    assert!(dep_ids(&managed).iter().any(|id| id == "dep:icu"));
    assert!(product_configure(&managed, "-DWITH_ICU=").starts_with("-DWITH_ICU=.phprt/opt/icu-"));

    // zlib 被 libcurl 的 managed 消费边约束，切换时要一起改。
    let system = plan(
        &root,
        &[
            "--dep",
            "zlib=source:system",
            "--dep",
            "libcurl=source:system",
        ],
    );
    assert!(!dep_ids(&system).iter().any(|id| id == "dep:zlib"));
    assert_eq!(
        product_configure(&system, "-DWITH_ZLIB="),
        "-DWITH_ZLIB=system"
    );
    assert!(!has_configure(&system, "-DZLIB_ROOT="));

    let _ = fs::remove_dir_all(&root);
}

#[test]
fn greatsql_lz4_managed_uses_cache_variables() {
    let root = new_root("lz4");

    let managed = plan(&root, &["--dep", "lz4=source:managed"]);
    assert!(dep_ids(&managed).iter().any(|id| id == "dep:lz4"));
    assert_eq!(
        product_configure(&managed, "-DWITH_LZ4="),
        "-DWITH_LZ4=system"
    );
    assert!(
        product_configure(&managed, "-DLZ4_INCLUDE_DIR=")
            .starts_with("-DLZ4_INCLUDE_DIR=.phprt/opt/lz4-")
    );
    assert!(product_configure(&managed, "-DLZ4_SYSTEM_LIBRARY=").ends_with("/lib/liblz4.so"));
    // zstd 的 managed 已经占用 CMAKE_PREFIX_PATH；lz4 不能再用同名变量。
    let prefix_paths = managed["order"]
        .as_array()
        .unwrap()
        .iter()
        .find(|node| node["kind"] == "product")
        .unwrap()["configure"]
        .as_array()
        .unwrap()
        .iter()
        .filter(|arg| arg.as_str().unwrap().starts_with("-DCMAKE_PREFIX_PATH="))
        .count();
    assert_eq!(prefix_paths, 1, "CMAKE_PREFIX_PATH 只能有 zstd 那一份");

    let bundled = plan(&root, &["--dep", "lz4=source:bundled"]);
    assert!(!dep_ids(&bundled).iter().any(|id| id == "dep:lz4"));
    assert_eq!(
        product_configure(&bundled, "-DWITH_LZ4="),
        "-DWITH_LZ4=bundled"
    );
    assert!(!has_configure(&bundled, "-DLZ4_INCLUDE_DIR="));

    let system = plan(&root, &["--dep", "lz4=source:system"]);
    assert!(!dep_ids(&system).iter().any(|id| id == "dep:lz4"));
    assert_eq!(
        product_configure(&system, "-DWITH_LZ4="),
        "-DWITH_LZ4=system"
    );
    assert!(!has_configure(&system, "-DLZ4_INCLUDE_DIR="));

    let _ = fs::remove_dir_all(&root);
}

#[test]
fn greatsql_rapidjson_managed_uses_header_prefix() {
    let root = new_root("rapidjson");

    let managed = plan(&root, &["--dep", "rapidjson=source:managed"]);
    assert!(dep_ids(&managed).iter().any(|id| id == "dep:rapidjson"));
    assert_eq!(
        product_configure(&managed, "-DWITH_RAPIDJSON="),
        "-DWITH_RAPIDJSON=system"
    );
    assert!(
        product_configure(&managed, "-DPATH_TO_RAPIDJSON=")
            .starts_with("-DPATH_TO_RAPIDJSON=.phprt/opt/rapidjson-")
    );

    let bundled = plan(&root, &["--dep", "rapidjson=source:bundled"]);
    assert!(!dep_ids(&bundled).iter().any(|id| id == "dep:rapidjson"));
    assert_eq!(
        product_configure(&bundled, "-DWITH_RAPIDJSON="),
        "-DWITH_RAPIDJSON=bundled"
    );
    assert!(!has_configure(&bundled, "-DPATH_TO_RAPIDJSON="));

    let system = plan(&root, &["--dep", "rapidjson=source:system"]);
    assert!(!dep_ids(&system).iter().any(|id| id == "dep:rapidjson"));
    assert_eq!(
        product_configure(&system, "-DWITH_RAPIDJSON="),
        "-DWITH_RAPIDJSON=system"
    );
    assert!(!has_configure(&system, "-DPATH_TO_RAPIDJSON="));

    let _ = fs::remove_dir_all(&root);
}

#[test]
fn greatsql_editline_managed_uses_prefix() {
    let root = new_root("editline");

    let managed = plan(&root, &["--dep", "editline=source:managed"]);
    assert!(dep_ids(&managed).iter().any(|id| id == "dep:editline"));
    assert_eq!(
        product_configure(&managed, "-DWITH_EDITLINE="),
        "-DWITH_EDITLINE=system"
    );
    assert!(
        product_configure(&managed, "-DFOUND_EDITLINE_READLINE=")
            .starts_with("-DFOUND_EDITLINE_READLINE=.phprt/opt/libedit-")
    );
    assert!(product_configure(&managed, "-DEDITLINE_LIBRARY=").ends_with("/lib/libedit.so"));

    let bundled = plan(&root, &["--dep", "editline=source:bundled"]);
    assert!(!dep_ids(&bundled).iter().any(|id| id == "dep:editline"));
    assert_eq!(
        product_configure(&bundled, "-DWITH_EDITLINE="),
        "-DWITH_EDITLINE=bundled"
    );
    assert!(!has_configure(&bundled, "-DFOUND_EDITLINE_READLINE="));

    let system = plan(&root, &["--dep", "editline=source:system"]);
    assert!(!dep_ids(&system).iter().any(|id| id == "dep:editline"));
    assert_eq!(
        product_configure(&system, "-DWITH_EDITLINE="),
        "-DWITH_EDITLINE=system"
    );
    assert!(!has_configure(&system, "-DFOUND_EDITLINE_READLINE="));

    let _ = fs::remove_dir_all(&root);
}

#[test]
fn greatsql_tirpc_managed_uses_pkg_config() {
    let root = new_root("tirpc");

    let managed = plan(&root, &["--dep", "tirpc=source:managed"]);
    assert!(dep_ids(&managed).iter().any(|id| id == "dep:tirpc"));
    assert_eq!(
        product_configure(&managed, "-DWITH_TIRPC="),
        "-DWITH_TIRPC=system"
    );
    // pkg-config 由 build_env 的 PKG_CONFIG_PATH 覆盖，不额外加 -D 变量。
    assert!(!has_configure(&managed, "-DTIRPC_INCLUDE_DIR="));

    let bundled = plan(&root, &["--dep", "tirpc=source:bundled"]);
    assert!(!dep_ids(&bundled).iter().any(|id| id == "dep:tirpc"));
    assert_eq!(
        product_configure(&bundled, "-DWITH_TIRPC="),
        "-DWITH_TIRPC=bundled"
    );

    let system = plan(&root, &["--dep", "tirpc=source:system"]);
    assert!(!dep_ids(&system).iter().any(|id| id == "dep:tirpc"));
    assert_eq!(
        product_configure(&system, "-DWITH_TIRPC="),
        "-DWITH_TIRPC=system"
    );

    let _ = fs::remove_dir_all(&root);
}

#[test]
fn source_outside_the_consumer_edge_is_rejected() {
    let root = new_root("reject");
    // protobuf 只有 bundled / system，没有 dep recipe。
    let err = plan_err(&root, "greatsql@8.4", &["--dep", "protobuf=source:managed"]);
    assert!(err.contains("protobuf 不接受 source:managed"), "{err}");

    // 版本线只对 managed 有意义：zlib 显式切成 bundled 后不能再给线。
    let err = plan_err(
        &root,
        "greatsql@8.4",
        &["--dep", "zlib=source:bundled,version:1.3"],
    );
    assert!(err.contains("版本线只对 managed 有意义"), "{err}");

    // PHP 的 intl 没有声明来源，只有裸字符串的 managed-only 依赖。
    let err = plan_err(
        &root,
        "php@8.5",
        &["--component", "intl", "--dep", "icu=source:system"],
    );
    assert!(err.contains("component:intl"), "{err}");
    assert!(err.contains("只接受 managed"), "{err}");
    let _ = fs::remove_dir_all(&root);
}

/// 非 managed 时 dep recipe 不能被求值：这里把 ICU 的 `target()` 改成直接 fail。
fn recipes_with_broken_icu(tag: &str) -> PathBuf {
    let src = recipes();
    let dst = std::env::temp_dir().join(format!("phprt-recipes-{tag}-{}", std::process::id()));
    let _ = fs::remove_dir_all(&dst);
    fs::create_dir_all(&dst).unwrap();
    for entry in fs::read_dir(&src).unwrap() {
        let entry = entry.unwrap();
        let name = entry.file_name();
        if name == "dep" {
            continue;
        }
        std::os::unix::fs::symlink(entry.path(), dst.join(name)).unwrap();
    }
    fs::create_dir_all(dst.join("dep")).unwrap();
    for entry in fs::read_dir(src.join("dep")).unwrap() {
        let entry = entry.unwrap();
        let name = entry.file_name();
        if name == "icu.star" {
            continue;
        }
        std::os::unix::fs::symlink(entry.path(), dst.join("dep").join(name)).unwrap();
    }
    let text = fs::read_to_string(src.join("dep/icu.star")).unwrap();
    let text = text.replace(
        "def target(ctx):\n",
        "def target(ctx):\n    fail(\"icu.star must not be evaluated\")\n",
    );
    assert!(text.contains("must not be evaluated"));
    fs::write(dst.join("dep/icu.star"), text).unwrap();
    dst
}

#[test]
fn bundled_and_system_do_not_evaluate_the_dep_recipe() {
    let root = new_root("no-eval");
    let recipes = recipes_with_broken_icu("no-eval");

    for args in [
        vec!["--dep", "icu=source:bundled"],
        vec!["--dep", "icu=source:system"],
    ] {
        let mut full = vec!["plan", "greatsql@8.4", "--json"];
        full.extend_from_slice(&args);
        let output = run(&root, &recipes, &full);
        assert!(
            output.status.success(),
            "非 managed 不应该求值 icu.star:\n{}",
            String::from_utf8_lossy(&output.stderr)
        );
        let plan: Value = serde_json::from_slice(&output.stdout).unwrap();
        assert!(!dep_ids(&plan).iter().any(|id| id == "dep:icu"));
    }

    // managed 必须求值，所以这里会撞上 fail()。
    let output = run(
        &root,
        &recipes,
        &[
            "plan",
            "greatsql@8.4",
            "--json",
            "--dep",
            "icu=source:managed",
        ],
    );
    assert!(!output.status.success());
    let err = String::from_utf8_lossy(&output.stderr);
    assert!(err.contains("icu.star must not be evaluated"), "{err}");

    let _ = fs::remove_dir_all(&root);
    let _ = fs::remove_dir_all(&recipes);
}

#[test]
fn scheme_exports_explicit_source_without_a_managed_line() {
    let root = new_root("scheme");
    let copied = root.join("recipes");
    copy_dir(&recipes(), &copied);
    let state_dir = root.join(".phprt/greatsql-8.4");
    fs::create_dir_all(&state_dir).unwrap();
    let state = serde_json::json!({
        "version": 7,
        "active": true,
        "product": "greatsql",
        "series": "8.4",
        "installed_version": "8.4.4-5",
        "components": {},
        "deps": {
            "icu": { "source": "system", "features": [] }
        },
    });
    fs::write(
        state_dir.join("state.json"),
        serde_json::to_string_pretty(&state).unwrap(),
    )
    .unwrap();

    let output = run(&root, &copied, &["scheme", "greatsql@8.4"]);
    assert!(
        output.status.success(),
        "scheme 失败:\n{}",
        String::from_utf8_lossy(&output.stderr)
    );
    let text = String::from_utf8_lossy(&output.stdout);
    assert!(text.contains("--dep icu=source:system"), "{text}");
    assert!(!text.contains("version:73.2"), "{text}");

    let _ = fs::remove_dir_all(&root);
}

#[test]
fn scheme_exports_explicit_managed_source() {
    let root = new_root("scheme-managed");
    let copied = root.join("recipes");
    copy_dir(&recipes(), &copied);
    let state_dir = root.join(".phprt/greatsql-8.4");
    fs::create_dir_all(&state_dir).unwrap();
    let state = serde_json::json!({
        "version": 7,
        "active": true,
        "product": "greatsql",
        "series": "8.4",
        "installed_version": "8.4.4-5",
        "components": {},
        "deps": {
            "lz4": {
                "package": "lz4",
                "line": "1.10",
                "version": "1.10.0",
                "features": [],
                "variants": ["shared"],
                "source": "managed"
            }
        },
    });
    fs::write(
        state_dir.join("state.json"),
        serde_json::to_string_pretty(&state).unwrap(),
    )
    .unwrap();

    let output = run(&root, &copied, &["scheme", "greatsql@8.4"]);
    assert!(
        output.status.success(),
        "scheme 失败:\n{}",
        String::from_utf8_lossy(&output.stderr)
    );
    let text = String::from_utf8_lossy(&output.stdout);
    // bundle 默认是 bundled；显式 managed 必须跟着命令导出，否则再执行时
    // 会退回 bundled，scheme 往返丢信息。
    assert!(text.contains("lz4=source:managed"), "{text}");

    let _ = fs::remove_dir_all(&root);
}

fn copy_dir(from: &Path, to: &Path) {
    if to.exists() {
        return;
    }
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
