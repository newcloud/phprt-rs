//! GreatSQL 8.4 的 Package 路径回归：完整闭包不依赖旧 `recipes/`。
//!
//! 临时资源根的 `recipes/` 只有空 `catalog.toml`，`packages/` 和 `bundles/`
//! 指向仓库新布局，用来证明 `greatsql@8.4` 的 plan/list/graph/scheme 都走新路径。

use std::fs;
use std::os::unix::fs::symlink;
use std::path::{Path, PathBuf};
use std::process::{Command, Output};

use serde_json::Value;

fn repo() -> PathBuf {
    PathBuf::from(env!("CARGO_MANIFEST_DIR"))
}

fn isolated_root() -> PathBuf {
    let root = std::env::temp_dir().join(format!(
        "phprt-greatsql-package-{}-{}",
        std::process::id(),
        std::time::SystemTime::now()
            .duration_since(std::time::UNIX_EPOCH)
            .unwrap()
            .as_nanos()
    ));
    let _ = fs::remove_dir_all(&root);
    fs::create_dir_all(root.join("recipes")).unwrap();
    fs::write(root.join("recipes/catalog.toml"), "").unwrap();
    symlink(repo().join("packages"), root.join("packages")).unwrap();
    symlink(repo().join("bundles"), root.join("bundles")).unwrap();
    root
}

fn run(root: &Path, args: &[&str]) -> Output {
    Command::new(env!("CARGO_BIN_EXE_phprt"))
        .arg("--root")
        .arg(root)
        .arg("--recipes")
        .arg(root.join("recipes"))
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
    String::from_utf8_lossy(&out.stdout).into_owned()
}

fn plan_json(root: &Path, args: &[&str]) -> Value {
    let mut full = vec!["plan", "greatsql@8.4", "--json"];
    full.extend_from_slice(args);
    let out = run(root, &full);
    assert!(
        out.status.success(),
        "plan 失败：\n{}",
        String::from_utf8_lossy(&out.stderr)
    );
    serde_json::from_slice(&out.stdout).unwrap()
}

fn product_node(plan: &Value) -> &Value {
    plan["order"]
        .as_array()
        .unwrap()
        .iter()
        .find(|node| node["kind"] == "product")
        .expect("计划里没有 product")
}

fn dep_node<'a>(plan: &'a Value, id: &str) -> &'a Value {
    plan["order"]
        .as_array()
        .unwrap()
        .iter()
        .find(|node| node["id"] == id)
        .unwrap_or_else(|| panic!("plan 里没有 {id}"))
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

fn configure_arg<'a>(plan: &'a Value, prefix: &str) -> &'a str {
    product_node(plan)["configure"]
        .as_array()
        .unwrap()
        .iter()
        .map(|arg| arg.as_str().unwrap())
        .find(|arg| arg.starts_with(prefix))
        .unwrap_or_else(|| panic!("configure 里没有 {prefix}"))
}

fn has_configure(plan: &Value, prefix: &str) -> bool {
    product_node(plan)["configure"]
        .as_array()
        .unwrap()
        .iter()
        .any(|arg| arg.as_str().unwrap().starts_with(prefix))
}

#[test]
fn greatsql_commands_work_without_legacy_recipes() {
    let root = isolated_root();

    // 默认计划：版本来自 Product Package 的 source.toml，工具/依赖闭包完整。
    let text = ok(&root, &["plan", "greatsql@8.4"]);
    assert!(text.contains("product:greatsql@8.4.4-5"), "{text}");
    assert!(text.contains("tool:rpcgen@1.4.4"), "{text}");
    assert!(text.contains("tool:patchelf@0.19.3"), "{text}");
    assert!(text.contains("dep:libaio"), "{text}");
    assert!(text.contains("dep:ncurses"), "{text}");
    assert!(text.contains("-DWITH_SSL="), "{text}");
    assert!(text.contains("-DWITH_ROCKSDB=OFF"), "{text}");
    assert!(text.contains("-DWITH_ROUTER=OFF"), "{text}");
    assert!(text.contains("outputs    bin/mysqld"), "{text}");
    // 显式补丁也按 Product Package 解析。
    let plan = ok(&root, &["plan", "greatsql@8.4.4-5"]);
    assert!(plan.contains("product:greatsql@8.4.4-5"), "{plan}");
    // /tmp 或临时目录里没有旧 recipes，版本不能来自旧 catalog。
    assert!(!root.join("recipes/products").exists());

    let list = ok(&root, &["list", "greatsql@8.4"]);
    assert!(list.contains("rocksdb"), "{list}");
    assert!(list.contains("RocksDB 存储引擎"), "{list}");
    assert!(list.contains("router"), "{list}");
    assert!(list.contains("MySQL Router"), "{list}");
    ok(&root, &["graph", "greatsql@8.4"]);

    // 默认来源与依赖：zlib / zstd / icu / libcurl / openssl 是 managed，
    // lz4 / rapidjson / editline / tirpc / libprotobuf 是 bundled（不建 dep 节点）。
    let sim = plan_json(&root, &[]);
    assert_eq!(
        dep_ids(&sim),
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
    assert!(sim["features"].is_null(), "{sim}");
    assert_eq!(configure_arg(&sim, "-DWITH_ZLIB="), "-DWITH_ZLIB=system");
    assert!(
        configure_arg(&sim, "-DZLIB_ROOT=").starts_with("-DZLIB_ROOT=.phprt/opt/zlib-ng-compat-"),
        "{}",
        configure_arg(&sim, "-DZLIB_ROOT=")
    );
    assert_eq!(configure_arg(&sim, "-DWITH_ZSTD="), "-DWITH_ZSTD=system");
    assert!(
        configure_arg(&sim, "-DCMAKE_PREFIX_PATH=")
            .starts_with("-DCMAKE_PREFIX_PATH=.phprt/opt/zstd-"),
        "{}",
        configure_arg(&sim, "-DCMAKE_PREFIX_PATH=")
    );
    assert!(configure_arg(&sim, "-DWITH_ICU=").starts_with("-DWITH_ICU=.phprt/opt/icu-"));
    assert!(configure_arg(&sim, "-DWITH_CURL=").starts_with("-DWITH_CURL=.phprt/opt/libcurl-"));
    assert_eq!(configure_arg(&sim, "-DWITH_LZ4="), "-DWITH_LZ4=bundled");
    assert_eq!(
        configure_arg(&sim, "-DWITH_RAPIDJSON="),
        "-DWITH_RAPIDJSON=bundled"
    );
    assert_eq!(
        configure_arg(&sim, "-DWITH_EDITLINE="),
        "-DWITH_EDITLINE=bundled"
    );
    assert_eq!(configure_arg(&sim, "-DWITH_TIRPC="), "-DWITH_TIRPC=bundled");
    assert_eq!(
        configure_arg(&sim, "-DWITH_PROTOBUF="),
        "-DWITH_PROTOBUF=bundled"
    );
    assert_eq!(
        configure_arg(&sim, "-DWITH_SSL="),
        "-DWITH_SSL=.phprt/opt/openssl-3.5.10-<build_id>"
    );
    let artifacts = product_node(&sim)["artifacts"].as_array().unwrap();
    assert_eq!(artifacts, &[serde_json::json!("bin/mysqld")]);

    let _ = fs::remove_dir_all(&root);
}

#[test]
fn greatsql_features_switch_configure_and_artifacts() {
    let root = isolated_root();

    let rocksdb = plan_json(&root, &["--feature", "rocksdb"]);
    assert_eq!(rocksdb["features"], serde_json::json!(["rocksdb"]));
    assert_eq!(
        configure_arg(&rocksdb, "-DWITH_ROCKSDB="),
        "-DWITH_ROCKSDB=ON"
    );
    assert!(!has_configure(&rocksdb, "-DWITH_ROCKSDB=OFF"));
    let artifacts = product_node(&rocksdb)["artifacts"].as_array().unwrap();
    assert!(
        artifacts.contains(&serde_json::json!("lib/plugin/ha_rocksdb.so")),
        "{artifacts:?}"
    );

    let router = plan_json(&root, &["--feature", "router"]);
    assert_eq!(router["features"], serde_json::json!(["router"]));
    assert_eq!(configure_arg(&router, "-DWITH_ROUTER="), "-DWITH_ROUTER=ON");
    assert_eq!(
        configure_arg(&router, "-DWITH_ROCKSDB="),
        "-DWITH_ROCKSDB=OFF"
    );
    let artifacts = product_node(&router)["artifacts"].as_array().unwrap();
    assert!(artifacts.contains(&serde_json::json!("bin/mysqlrouter")));
    assert!(artifacts.contains(&serde_json::json!("bin/mysqlrouter_keyring")));
    assert!(!artifacts.contains(&serde_json::json!("lib/plugin/ha_rocksdb.so")));

    let _ = fs::remove_dir_all(&root);
}

#[test]
fn greatsql_source_and_variant_switches_follow_package_deps() {
    let root = isolated_root();

    // bundled / system 不生成 dep 节点，managed 才生成。
    let bundled = plan_json(&root, &["--dep", "icu=source:bundled"]);
    assert!(!dep_ids(&bundled).iter().any(|id| id == "dep:icu"));
    assert_eq!(configure_arg(&bundled, "-DWITH_ICU="), "-DWITH_ICU=bundled");
    let system = plan_json(&root, &["--dep", "icu=source:system"]);
    assert!(!dep_ids(&system).iter().any(|id| id == "dep:icu"));
    assert_eq!(configure_arg(&system, "-DWITH_ICU="), "-DWITH_ICU=system");

    // managed lz4 不能和 zstd 抢 CMAKE_PREFIX_PATH；用缓存变量。
    let lz4 = plan_json(&root, &["--dep", "lz4=source:managed"]);
    assert!(dep_ids(&lz4).iter().any(|id| id == "dep:lz4"));
    assert_eq!(configure_arg(&lz4, "-DWITH_LZ4="), "-DWITH_LZ4=system");
    assert!(
        configure_arg(&lz4, "-DLZ4_INCLUDE_DIR=").starts_with("-DLZ4_INCLUDE_DIR=.phprt/opt/lz4-")
    );
    assert!(configure_arg(&lz4, "-DLZ4_SYSTEM_LIBRARY=").ends_with("/lib/liblz4.so"));
    let prefix_paths = product_node(&lz4)["configure"]
        .as_array()
        .unwrap()
        .iter()
        .filter(|arg| arg.as_str().unwrap().starts_with("-DCMAKE_PREFIX_PATH="))
        .count();
    assert_eq!(prefix_paths, 1, "CMAKE_PREFIX_PATH 只能有 zstd 那一份");

    // rapidjson 是头文件库，managed 只传前缀。
    let rapidjson = plan_json(&root, &["--dep", "rapidjson=source:managed"]);
    assert!(dep_ids(&rapidjson).iter().any(|id| id == "dep:rapidjson"));
    assert_eq!(
        configure_arg(&rapidjson, "-DWITH_RAPIDJSON="),
        "-DWITH_RAPIDJSON=system"
    );
    assert!(
        configure_arg(&rapidjson, "-DPATH_TO_RAPIDJSON=")
            .starts_with("-DPATH_TO_RAPIDJSON=.phprt/opt/rapidjson-")
    );

    // editline 槽由 libedit 包提供（[provides]）。
    let editline = plan_json(&root, &["--dep", "editline=source:managed"]);
    assert!(dep_ids(&editline).iter().any(|id| id == "dep:editline"));
    assert_eq!(
        configure_arg(&editline, "-DWITH_EDITLINE="),
        "-DWITH_EDITLINE=system"
    );
    assert!(
        configure_arg(&editline, "-DFOUND_EDITLINE_READLINE=")
            .starts_with("-DFOUND_EDITLINE_READLINE=.phprt/opt/libedit-")
    );
    assert!(configure_arg(&editline, "-DEDITLINE_LIBRARY=").ends_with("/lib/libedit.so"));

    // tirpc 槽由 libtirpc 包提供；managed 走 pkg-config。
    let tirpc = plan_json(&root, &["--dep", "tirpc=source:managed"]);
    assert!(dep_ids(&tirpc).iter().any(|id| id == "dep:tirpc"));
    assert_eq!(
        configure_arg(&tirpc, "-DWITH_TIRPC="),
        "-DWITH_TIRPC=system"
    );
    assert!(!has_configure(&tirpc, "-DTIRPC_INCLUDE_DIR="));

    // libprotobuf 24 managed 依赖 abseil；bundle 默认 abseil=static。
    let protobuf = plan_json(&root, &["--dep", "libprotobuf=source:managed"]);
    assert!(dep_ids(&protobuf).iter().any(|id| id == "dep:libprotobuf"));
    let abseil = dep_node(&protobuf, "dep:abseil");
    assert_eq!(abseil["variant"], "static");
    assert_eq!(abseil["artifacts"], serde_json::json!(["lib/libabsl_*.a"]));
    let libprotobuf = dep_node(&protobuf, "dep:libprotobuf");
    assert_eq!(libprotobuf["variant"], "shared");
    let protobuf_configure: Vec<&str> = libprotobuf["configure"]
        .as_array()
        .unwrap()
        .iter()
        .map(|arg| arg.as_str().unwrap())
        .collect();
    assert!(
        protobuf_configure.contains(&"-Dprotobuf_HAVE_LD_VERSION_SCRIPT=OFF"),
        "{protobuf_configure:?}"
    );
    assert_eq!(
        configure_arg(&protobuf, "-DWITH_PROTOBUF="),
        "-DWITH_PROTOBUF=system"
    );
    assert!(
        configure_arg(&protobuf, "-DProtobuf_INCLUDE_DIR=")
            .starts_with("-DProtobuf_INCLUDE_DIR=.phprt/opt/libprotobuf-")
    );
    assert!(configure_arg(&protobuf, "-DProtobuf_LIBRARY=").ends_with("/lib/libprotobuf.so"));
    assert!(
        configure_arg(&protobuf, "-DProtobuf_LITE_LIBRARY=").ends_with("/lib/libprotobuf-lite.so")
    );
    assert!(configure_arg(&protobuf, "-DProtobuf_PROTOC_LIBRARY=").ends_with("/lib/libprotoc.so"));
    assert!(configure_arg(&protobuf, "-DProtobuf_PROTOC_EXECUTABLE=").ends_with("/bin/protoc"));
    let flags = configure_arg(&protobuf, "-DCMAKE_EXE_LINKER_FLAGS_RELWITHDEBINFO=");
    assert!(flags.contains("-L.phprt/opt/libprotobuf-"), "{flags}");
    assert!(flags.contains("-L.phprt/opt/abseil-"), "{flags}");

    // CLI 显式 variant 覆盖 bundle 默认值。
    let shared = plan_json(
        &root,
        &[
            "--dep",
            "libprotobuf=source:managed",
            "--dep",
            "abseil=variant:shared",
        ],
    );
    let abseil = dep_node(&shared, "dep:abseil");
    assert_eq!(abseil["variant"], "shared");
    assert_eq!(abseil["artifacts"], serde_json::json!(["lib/libabsl_*.so"]));

    // 消费边之外的来源被拒绝。
    let out = run(
        &root,
        &["plan", "greatsql@8.4", "--dep", "openssl=source:bundled"],
    );
    assert!(!out.status.success());
    let stderr = String::from_utf8_lossy(&out.stderr);
    assert!(stderr.contains("openssl"), "{stderr}");
    assert!(
        stderr.contains("managed / system") || stderr.contains("不接受"),
        "{stderr}"
    );

    let out = run(
        &root,
        &[
            "plan",
            "greatsql@8.4",
            "--dep",
            "zlib=source:bundled,version:1.3",
        ],
    );
    assert!(!out.status.success());
    let stderr = String::from_utf8_lossy(&out.stderr);
    assert!(stderr.contains("版本线只对 managed 有意义"), "{stderr}");

    let _ = fs::remove_dir_all(&root);
}

/// 8.4.star 中声明了三来源的槽；openssl 只有 managed / system，
/// libaio / ncurses 是裸声明（managed-only），不传 source 覆盖。
const MULTI_SOURCE_SLOTS: &[&str] = &[
    "zlib",
    "zstd",
    "icu",
    "libcurl",
    "lz4",
    "libprotobuf",
    "rapidjson",
    "editline",
    "tirpc",
];

fn source_args(mode: &str) -> Vec<String> {
    let mut slots = Vec::new();
    if mode != "bundled" {
        slots.push("openssl");
    }
    slots.extend_from_slice(MULTI_SOURCE_SLOTS);
    let mut args = Vec::new();
    for slot in slots {
        args.push("--dep".to_owned());
        args.push(format!("{slot}=source:{mode}"));
    }
    args
}

fn plan_for_mode(root: &Path, mode: &str) -> Value {
    let mut command = Command::new(env!("CARGO_BIN_EXE_phprt"));
    command
        .arg("--root")
        .arg(root)
        .arg("--recipes")
        .arg(root.join("recipes"))
        .args(["plan", "greatsql@8.4", "--json"])
        .args(source_args(mode));
    let out = command.output().expect("启动 phprt");
    assert!(
        out.status.success(),
        "{mode} plan 失败：\n{}",
        String::from_utf8_lossy(&out.stderr)
    );
    serde_json::from_slice(&out.stdout).unwrap()
}

#[test]
fn greatsql_all_managed_all_system_all_bundled() {
    let root = isolated_root();

    // 全 managed：openssl 与所有三来源槽都由 phprt 构建；libaio / ncurses 本来就是
    // managed-only。libprotobuf 24 自动带 abseil，按 bundle 默认 static。
    let managed = plan_for_mode(&root, "managed");
    assert_eq!(
        dep_ids(&managed),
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
            "dep:lz4",
            "dep:abseil",
            "dep:libprotobuf",
            "dep:rapidjson",
            "dep:editline",
            "dep:tirpc",
        ]
    );
    assert_eq!(dep_node(&managed, "dep:abseil")["variant"], "static");
    assert!(configure_arg(&managed, "-DWITH_SSL=").starts_with("-DWITH_SSL=.phprt/opt/openssl-"));
    assert_eq!(
        configure_arg(&managed, "-DWITH_ZLIB="),
        "-DWITH_ZLIB=system"
    );
    assert!(
        configure_arg(&managed, "-DZLIB_ROOT=")
            .starts_with("-DZLIB_ROOT=.phprt/opt/zlib-ng-compat-")
    );
    assert_eq!(
        configure_arg(&managed, "-DWITH_ZSTD="),
        "-DWITH_ZSTD=system"
    );
    assert!(
        configure_arg(&managed, "-DCMAKE_PREFIX_PATH=")
            .starts_with("-DCMAKE_PREFIX_PATH=.phprt/opt/zstd-")
    );
    assert!(configure_arg(&managed, "-DWITH_ICU=").starts_with("-DWITH_ICU=.phprt/opt/icu-"));
    assert!(configure_arg(&managed, "-DWITH_CURL=").starts_with("-DWITH_CURL=.phprt/opt/libcurl-"));
    assert_eq!(configure_arg(&managed, "-DWITH_LZ4="), "-DWITH_LZ4=system");
    assert!(
        configure_arg(&managed, "-DLZ4_INCLUDE_DIR=")
            .starts_with("-DLZ4_INCLUDE_DIR=.phprt/opt/lz4-")
    );
    assert!(configure_arg(&managed, "-DLZ4_SYSTEM_LIBRARY=").ends_with("/lib/liblz4.so"));
    assert_eq!(
        configure_arg(&managed, "-DWITH_PROTOBUF="),
        "-DWITH_PROTOBUF=system"
    );
    assert!(
        configure_arg(&managed, "-DProtobuf_INCLUDE_DIR=")
            .starts_with("-DProtobuf_INCLUDE_DIR=.phprt/opt/libprotobuf-")
    );
    assert!(configure_arg(&managed, "-DProtobuf_PROTOC_EXECUTABLE=").ends_with("/bin/protoc"));
    let flags = configure_arg(&managed, "-DCMAKE_EXE_LINKER_FLAGS_RELWITHDEBINFO=");
    assert!(flags.contains("-L.phprt/opt/libprotobuf-"), "{flags}");
    assert!(flags.contains("-L.phprt/opt/abseil-"), "{flags}");
    assert_eq!(
        configure_arg(&managed, "-DWITH_RAPIDJSON="),
        "-DWITH_RAPIDJSON=system"
    );
    assert!(
        configure_arg(&managed, "-DPATH_TO_RAPIDJSON=")
            .starts_with("-DPATH_TO_RAPIDJSON=.phprt/opt/rapidjson-")
    );
    assert_eq!(
        configure_arg(&managed, "-DWITH_EDITLINE="),
        "-DWITH_EDITLINE=system"
    );
    assert!(
        configure_arg(&managed, "-DFOUND_EDITLINE_READLINE=")
            .starts_with("-DFOUND_EDITLINE_READLINE=.phprt/opt/libedit-")
    );
    assert!(configure_arg(&managed, "-DEDITLINE_LIBRARY=").ends_with("/lib/libedit.so"));
    assert_eq!(
        configure_arg(&managed, "-DWITH_TIRPC="),
        "-DWITH_TIRPC=system"
    );
    assert!(dep_ids(&managed).iter().any(|id| id == "dep:tirpc"));

    // 全 system：openssl 与所有声明 system 的槽交给宿主；libaio / ncurses 只接受
    // managed，仍由 phprt 构建；不再有任何 managed 的库构建节点、缓存变量或
    // protobuf 传递链接参数。
    let system = plan_for_mode(&root, "system");
    assert_eq!(dep_ids(&system), ["dep:libaio", "dep:ncurses"]);
    assert_eq!(configure_arg(&system, "-DWITH_SSL="), "-DWITH_SSL=system");
    for flag in [
        "-DWITH_ZLIB=system",
        "-DWITH_ZSTD=system",
        "-DWITH_ICU=system",
        "-DWITH_CURL=system",
        "-DWITH_LZ4=system",
        "-DWITH_PROTOBUF=system",
        "-DWITH_RAPIDJSON=system",
        "-DWITH_EDITLINE=system",
        "-DWITH_TIRPC=system",
    ] {
        assert!(
            product_node(&system)["configure"]
                .as_array()
                .unwrap()
                .iter()
                .any(|arg| arg == flag),
            "缺少 {flag}"
        );
    }
    for prefix in [
        "-DZLIB_ROOT=",
        "-DCMAKE_PREFIX_PATH=",
        "-DLZ4_INCLUDE_DIR=",
        "-DLZ4_SYSTEM_LIBRARY=",
        "-DProtobuf_INCLUDE_DIR=",
        "-DProtobuf_LIBRARY=",
        "-DProtobuf_LITE_LIBRARY=",
        "-DProtobuf_PROTOC_LIBRARY=",
        "-DProtobuf_PROTOC_EXECUTABLE=",
        "-DCMAKE_EXE_LINKER_FLAGS_RELWITHDEBINFO=",
        "-DCMAKE_SHARED_LINKER_FLAGS_RELWITHDEBINFO=",
        "-DCMAKE_MODULE_LINKER_FLAGS_RELWITHDEBINFO=",
        "-DPATH_TO_RAPIDJSON=",
        "-DFOUND_EDITLINE_READLINE=",
        "-DEDITLINE_LIBRARY=",
    ] {
        assert!(!has_configure(&system, prefix), "system 不应有 {prefix}");
    }
    assert!(has_configure(&system, "-DCURSES_LIBRARY="));
    assert!(has_configure(&system, "-DCMAKE_C_FLAGS="));

    // 全 bundled：openssl 仍 managed（8.4.star 不允许 bundled），libaio / ncurses
    // 仍是 managed-only；其余三来源槽全部用源码包内置版本。
    let bundled = plan_for_mode(&root, "bundled");
    assert_eq!(
        dep_ids(&bundled),
        ["dep:openssl", "dep:libaio", "dep:ncurses"]
    );
    assert!(configure_arg(&bundled, "-DWITH_SSL=").starts_with("-DWITH_SSL=.phprt/opt/openssl-"));
    for flag in [
        "-DWITH_ZLIB=bundled",
        "-DWITH_ZSTD=bundled",
        "-DWITH_ICU=bundled",
        "-DWITH_CURL=bundled",
        "-DWITH_LZ4=bundled",
        "-DWITH_PROTOBUF=bundled",
        "-DWITH_RAPIDJSON=bundled",
        "-DWITH_EDITLINE=bundled",
        "-DWITH_TIRPC=bundled",
    ] {
        assert!(
            product_node(&bundled)["configure"]
                .as_array()
                .unwrap()
                .iter()
                .any(|arg| arg == flag),
            "缺少 {flag}"
        );
    }
    for prefix in [
        "-DZLIB_ROOT=",
        "-DCMAKE_PREFIX_PATH=",
        "-DLZ4_INCLUDE_DIR=",
        "-DLZ4_SYSTEM_LIBRARY=",
        "-DProtobuf_INCLUDE_DIR=",
        "-DPATH_TO_RAPIDJSON=",
        "-DFOUND_EDITLINE_READLINE=",
        "-DEDITLINE_LIBRARY=",
    ] {
        assert!(!has_configure(&bundled, prefix), "bundled 不应有 {prefix}");
    }
    assert!(has_configure(&bundled, "-DCURSES_LIBRARY="));

    let _ = fs::remove_dir_all(&root);
}

#[test]
fn greatsql_scheme_exports_explicit_selection() {
    let root = isolated_root();
    let state_dir = root.join(".phprt/greatsql-8.4");
    fs::create_dir_all(&state_dir).unwrap();
    let state = serde_json::json!({
        "version": 7,
        "active": true,
        "product": "greatsql",
        "series": "8.4",
        "installed_version": "8.4.4-5",
        "features": ["rocksdb"],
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

    let out = ok(&root, &["scheme", "greatsql@8.4"]);
    assert!(out.contains("--feature '...,rocksdb'"), "{out}");
    assert!(out.contains("--dep icu=source:system"), "{out}");
    assert!(!out.contains("version:73.2"), "{out}");

    let _ = fs::remove_dir_all(&root);
}
