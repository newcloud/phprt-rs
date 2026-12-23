//! PHP 7.4 的 Package 路径回归：完整闭包不依赖旧 `recipes/`。
//!
//! 7.4 的差异集中在旧依赖线、`xcrypt` Feature、内置 `xmlrpc`、仅支持的
//! `swoole 4.8` / `xdebug 3.1`、embed 产物 `libphp7.so` / `libphp7.a` 和
//! `--enable-maintainer-zts`。

use std::fs;
use std::os::unix::fs::symlink;
use std::path::{Path, PathBuf};
use std::process::{Command, Output};

fn repo() -> PathBuf {
    PathBuf::from(env!("CARGO_MANIFEST_DIR"))
}

fn isolated_root() -> PathBuf {
    let root = std::env::temp_dir().join(format!(
        "phprt-php-7.4-package-{}-{}",
        std::process::id(),
        std::time::SystemTime::now()
            .duration_since(std::time::UNIX_EPOCH)
            .unwrap()
            .as_nanos()
    ));
    let _ = fs::remove_dir_all(&root);
    fs::create_dir_all(&root).unwrap();
    symlink(repo().join("packages"), root.join("packages")).unwrap();
    symlink(repo().join("bundles"), root.join("bundles")).unwrap();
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
    String::from_utf8_lossy(&out.stdout).into_owned()
}

#[test]
fn php_74_commands_work_without_legacy_recipes() {
    let root = isolated_root();
    let target = "php@7.4";

    let plan = ok(&root, &["plan", target]);
    assert!(plan.contains("product:php@7.4.33"), "{plan}");
    assert!(plan.contains("component:openssl"), "{plan}");
    assert!(plan.contains("component:opcache"), "{plan}");
    assert!(plan.contains("zend_extension=opcache.so"), "{plan}");
    assert!(plan.contains("--disable-opcache"), "{plan}");
    assert!(!plan.contains("--with-openssl-argon2"), "{plan}");
    assert!(plan.contains("dep:libxcrypt"), "{plan}");
    assert!(plan.contains("features xcrypt"), "{plan}");
    assert!(
        plan.contains("component:openssl         (bundled static, line 1.1.1)"),
        "{plan}"
    );
    assert!(plan.contains("  configure  --with-openssl\n"), "{plan}");
    assert!(plan.contains("libcurl               7.88"), "{plan}");
    assert!(plan.contains("libxml2               2.11"), "{plan}");
    assert!(
        plan.contains("-std=gnu17 -Wno-error=incompatible-pointer-types"),
        "{plan}"
    );
    assert!(plan.contains("dep:sqlite"), "{plan}");
    assert!(plan.contains("dep:libzip"), "{plan}");
    assert!(plan.contains("--disable-gd"), "{plan}");
    assert!(!plan.contains("--disable-intl"), "{plan}");

    let list = ok(&root, &["show", target]);
    let line = |name: &str| {
        list.lines()
            .find(|line| line.starts_with(name) && line.contains("external"))
            .unwrap_or_else(|| panic!("list 缺少外部组件 {name}：\n{list}"))
            .to_owned()
    };
    assert!(line("swoole").contains("4.8.13"), "{list}");
    assert!(line("xdebug").contains("3.1.6"), "{list}");
    assert!(!list.contains("ssh2"), "{list}");
    assert!(!list.contains("protobuf"), "{list}");
    assert!(list.contains("xcrypt"), "{list}");
    assert!(list.contains("available"), "{list}");
    assert!(list.contains("gd") && list.contains("intl"), "{list}");
    assert!(list.contains("bundled"), "{list}");
    assert_eq!(
        list.lines()
            .filter(|line| line.contains("external") && line.contains("available"))
            .count(),
        24,
        "7.4 应有 24 个可用外部组件：\n{list}"
    );

    ok(&root, &["graph", target]);

    // 可选内置组件与依赖线：intl 使用 ICU 73.2。
    let plan = ok(
        &root,
        &["plan", target, "--component", "intl", "--component", "gd"],
    );
    assert!(plan.contains("component:intl"), "{plan}");
    assert!(plan.contains("dep:icu"), "{plan}");
    assert!(plan.contains("73.2"), "{plan}");
    assert!(plan.contains("--enable-intl"), "{plan}");
    assert!(plan.contains("component:gd"), "{plan}");
    assert!(plan.contains("dep:libpng"), "{plan}");
    assert!(plan.contains("--with-jpeg"), "{plan}");

    // gd AVIF 从 8.1 起支持，7.4 必须拒绝；TIFF 等 8.6 新开关同样拒绝。
    let out = run(&root, &["plan", target, "--component", "gd=feature:[avif]"]);
    assert!(!out.status.success(), "7.4 应拒绝 gd avif");
    let stderr = String::from_utf8_lossy(&out.stderr);
    assert!(stderr.contains("feature avif"), "{stderr}");
    let out = run(&root, &["plan", target, "--component", "gd=feature:[tiff]"]);
    assert!(!out.status.success(), "7.4 应拒绝 gd tiff");
    let stderr = String::from_utf8_lossy(&out.stderr);
    assert!(
        stderr.contains("feature tiff") && stderr.contains("8.6"),
        "{stderr}"
    );

    // protobuf / ssh2 / deepclone 不兼容 7.4，选择时必须明确报错。
    for name in ["protobuf", "ssh2", "deepclone"] {
        let out = run(&root, &["plan", target, "--component", name]);
        assert!(!out.status.success(), "7.4 应拒绝 {name}");
        let stderr = String::from_utf8_lossy(&out.stderr);
        assert!(stderr.contains(name), "7.4 {name}: {stderr}");
    }

    // 全部 24 个可用外部组件与依赖闭包可同时求解。
    let plan = ok(
        &root,
        &[
            "plan",
            target,
            "--component",
            "swoole",
            "--component",
            "yaml",
            "--component",
            "imagick",
            "--component",
            "memcached",
            "--component",
            "rdkafka",
            "--component",
            "amqp",
            "--component",
            "xdebug",
            "--component",
            "redis",
            "--component",
            "apcu",
            "--component",
            "igbinary",
            "--component",
            "msgpack",
            "--component",
            "ast",
            "--component",
            "mailparse",
            "--component",
            "pcov",
            "--component",
            "zstd",
            "--component",
            "brotli",
            "--component",
            "inotify",
            "--component",
            "dio",
            "--component",
            "ev",
            "--component",
            "excimer",
            "--component",
            "spx",
            "--component",
            "xhprof",
            "--component",
            "raphf",
            "--component",
            "lz4",
        ],
    );
    for component in [
        "swoole",
        "yaml",
        "imagick",
        "memcached",
        "rdkafka",
        "amqp",
        "xdebug",
        "redis",
        "apcu",
        "igbinary",
        "msgpack",
        "ast",
        "mailparse",
        "pcov",
        "zstd",
        "brotli",
        "inotify",
        "dio",
        "ev",
        "excimer",
        "spx",
        "xhprof",
        "raphf",
        "lz4",
    ] {
        assert!(
            plan.contains(&format!("component:{component}")),
            "缺少组件 {component}：\n{plan}"
        );
    }
    assert!(!plan.contains("component:protobuf"), "{plan}");
    assert!(!plan.contains("component:ssh2"), "{plan}");
    for dep in [
        "dep:libyaml",
        "dep:imagemagick",
        "dep:libmemcached",
        "dep:librdkafka",
        "dep:rabbitmq-c",
    ] {
        assert!(plan.contains(dep), "缺少依赖 {dep}：\n{plan}");
    }
    assert!(plan.contains("--enable-openssl"), "{plan}");
    assert!(
        plan.contains("component:swoole") && plan.contains("line 4.8"),
        "{plan}"
    );
    assert!(
        plan.contains("component:xdebug") && plan.contains("line 3.1"),
        "{plan}"
    );
    assert!(
        plan.contains("component:dio") && plan.contains("line 0.2"),
        "{plan}"
    );
    assert!(
        plan.contains("component:ev") && plan.contains("line 1.1"),
        "{plan}"
    );

    // 外部组件 add/remove 只改方案与 state，不访问旧 recipes。
    ok(&root, &["add", target, "yaml"]);
    let plan = ok(&root, &["plan", target]);
    assert!(plan.contains("component:yaml"), "{plan}");
    ok(&root, &["remove", target, "yaml"]);
    let plan = ok(&root, &["plan", target]);
    assert!(!plan.contains("component:yaml"), "{plan}");

    // 内置组件 shared 模式不折叠进产品但进入构建顺序。
    ok(&root, &["add", target, "gd=mode:shared"]);
    let plan = ok(&root, &["plan", target]);
    assert!(plan.contains("component:gd"), "{plan}");
    assert!(plan.contains("--enable-gd"), "{plan}");
    assert!(
        plan.find("product:php@7.4.33").unwrap() < plan.find("component:gd").unwrap(),
        "{plan}"
    );
    ok(&root, &["remove", target, "gd"]);

    // 7.4 的 opcache 默认 shared，移除后不再加载 opcache.so。
    ok(&root, &["remove", target, "opcache"]);
    let plan = ok(&root, &["plan", target]);
    assert!(!plan.contains("component:opcache"), "{plan}");
    assert!(!plan.contains("zend_extension=opcache.so"), "{plan}");

    // 核心组件不能单独选择。
    for name in ["date", "filter"] {
        let out = run(&root, &["plan", target, "--component", name]);
        assert!(!out.status.success(), "7.4 应拒绝选择 {name}");
        let stderr = String::from_utf8_lossy(&out.stderr);
        assert!(
            stderr.contains("没有独立 Component Recipe"),
            "7.4 {name}: {stderr}"
        );
    }

    // 7.4 的 ZTS 参数和 embed 产物都带 7.4 特例。
    let plan = ok(
        &root,
        &["plan", target, "--sapi", "embed", "--thread-safety", "zts"],
    );
    assert!(plan.contains("--enable-embed"), "{plan}");
    assert!(plan.contains("--enable-maintainer-zts"), "{plan}");
    assert!(!plan.contains("--enable-zts"), "{plan}");
    assert!(!plan.contains("--enable-cli"), "{plan}");
    assert!(plan.contains("lib/libphp7.so"), "{plan}");

    let plan = ok(&root, &["plan", target, "--sapi", "cli,embed-static"]);
    assert!(plan.contains("--enable-embed=static"), "{plan}");
    assert!(plan.contains("lib/libphp7.a"), "{plan}");

    let _ = fs::remove_dir_all(&root);
}
