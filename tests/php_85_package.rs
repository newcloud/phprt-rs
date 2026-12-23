//! PHP 8.5 的 Package 路径回归：完整闭包不依赖旧 `recipes/`。
//!
//! 临时资源根的 `recipes/` 只有空 `catalog.toml`，`packages/` 和 `bundles/`
//! 指向仓库新布局，用来证明 `php@8.5` 的 plan/list/graph/add/remove 都走新路径，
//! 且内置组件与外部 PECL 组件闭包完整。

use std::fs;
use std::os::unix::fs::symlink;
use std::path::{Path, PathBuf};
use std::process::{Command, Output};

fn repo() -> PathBuf {
    PathBuf::from(env!("CARGO_MANIFEST_DIR"))
}

fn isolated_root() -> PathBuf {
    let root = std::env::temp_dir().join(format!(
        "phprt-php85-package-{}-{}",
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
fn php_85_commands_work_without_legacy_recipes() {
    let root = isolated_root();
    let plan = ok(&root, &["plan", "php@8.5"]);
    assert!(plan.contains("product:php@8.5.14"), "{plan}");
    assert!(plan.contains("component:openssl"), "{plan}");
    assert!(plan.contains("--with-openssl-argon2"), "{plan}");
    assert!(plan.contains("dep:libcurl"), "{plan}");
    assert!(plan.contains("dep:sqlite"), "{plan}");
    assert!(plan.contains("dep:libzip"), "{plan}");
    assert!(plan.contains("--disable-gd"), "{plan}");
    assert!(!plan.contains("--disable-intl"), "{plan}");

    let list = ok(&root, &["show", "php@8.5"]);
    let line = |name: &str| {
        list.lines()
            .find(|line| line.starts_with(name) && line.contains("external"))
            .unwrap_or_else(|| panic!("list 缺少外部组件 {name}：\n{list}"))
            .to_owned()
    };
    assert!(line("swoole").contains("6.2.7"), "{list}");
    assert!(line("ssh2").contains("1.5.0"), "{list}");
    assert!(line("xdebug").contains("3.5.3"), "{list}");
    assert!(line("protobuf").contains("5.36.2"), "{list}");
    assert!(list.contains("available"), "{list}");
    assert!(list.contains("gd") && list.contains("intl"), "{list}");
    assert!(list.contains("bundled"), "{list}");

    ok(&root, &["graph", "php@8.5"]);

    // 可选内置组件与依赖线：intl 使用 8.5 的 ICU 77.1，gd 只带入默认预设依赖。
    let plan = ok(
        &root,
        &[
            "plan",
            "php@8.5",
            "--component",
            "intl",
            "--component",
            "gd",
        ],
    );
    assert!(plan.contains("component:intl"), "{plan}");
    assert!(plan.contains("dep:icu"), "{plan}");
    assert!(plan.contains("77.1"), "{plan}");
    assert!(plan.contains("--enable-intl"), "{plan}");
    assert!(plan.contains("component:gd"), "{plan}");
    assert!(plan.contains("dep:libpng"), "{plan}");
    assert!(plan.contains("--with-jpeg"), "{plan}");

    // PHP 8.6 才有的 gd feature 在 8.5 上被 requires 拒绝。
    let out = run(
        &root,
        &["plan", "php@8.5", "--component", "gd=feature:[tiff]"],
    );
    assert!(!out.status.success());
    let stderr = String::from_utf8_lossy(&out.stderr);
    assert!(
        stderr.contains("feature tiff") && stderr.contains("8.6"),
        "{stderr}"
    );

    // 全部外部 PECL 组件与依赖闭包可同时求解。
    let plan = ok(
        &root,
        &[
            "plan",
            "php@8.5",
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
            "ssh2",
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
            "protobuf",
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
            "deepclone",
            "--component",
            "spx",
            "--component",
            "xhprof",
            "--component",
            "raphf",
            "--component",
            "http",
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
        "ssh2",
        "xdebug",
        "redis",
        "apcu",
        "igbinary",
        "msgpack",
        "protobuf",
        "zstd",
        "brotli",
        "inotify",
        "dio",
        "ev",
        "excimer",
        "deepclone",
        "spx",
        "xhprof",
        "raphf",
        "http",
        "lz4",
    ] {
        assert!(
            plan.contains(&format!("component:{component}")),
            "缺少组件 {component}：\n{plan}"
        );
    }
    for dep in [
        "dep:libyaml",
        "dep:imagemagick",
        "dep:libmemcached",
        "dep:librdkafka",
        "dep:rabbitmq-c",
        "dep:libssh2",
        "dep:libzstd",
        "dep:libbrotli",
        "dep:liblz4",
    ] {
        assert!(plan.contains(dep), "缺少依赖 {dep}：\n{plan}");
    }
    assert!(plan.contains("--enable-swoole"), "{plan}");
    for flag in [
        "--enable-inotify",
        "--enable-dio",
        "--enable-ev",
        "--enable-excimer",
        "--enable-deepclone",
        "--enable-spx",
        "--enable-xhprof",
    ] {
        assert!(plan.contains(flag), "缺少 {flag}：\n{plan}");
    }
    assert!(
        plan.contains("component:swoole") && plan.contains("line 6.2"),
        "{plan}"
    );

    // 外部组件 add/remove 只改方案与 state，不访问旧 recipes。
    ok(&root, &["add", "php@8.5", "yaml"]);
    let plan = ok(&root, &["plan", "php@8.5"]);
    assert!(plan.contains("component:yaml"), "{plan}");
    ok(&root, &["remove", "php@8.5", "yaml"]);
    let plan = ok(&root, &["plan", "php@8.5"]);
    assert!(!plan.contains("component:yaml"), "{plan}");

    // 内置组件需要显式选择编译方式；shared 模式不折叠进产品但进入构建顺序。
    ok(&root, &["add", "php@8.5", "gd=mode:shared"]);
    let plan = ok(&root, &["plan", "php@8.5"]);
    assert!(plan.contains("component:gd"), "{plan}");
    assert!(plan.contains("--enable-gd"), "{plan}");
    assert!(
        plan.find("product:php@8.5.14").unwrap() < plan.find("component:gd").unwrap(),
        "{plan}"
    );
    ok(&root, &["remove", "php@8.5", "gd"]);

    // 只登记、没有独立 Recipe 的内置扩展不能单独选择。
    let out = run(&root, &["plan", "php@8.5", "--component", "date"]);
    assert!(!out.status.success());
    let stderr = String::from_utf8_lossy(&out.stderr);
    assert!(stderr.contains("没有独立 Component Recipe"), "{stderr}");

    // 8.5 的 embed SAPI 不要求同时启用 cli；embed-static 走同一域。
    let plan = ok(
        &root,
        &[
            "plan",
            "php@8.5",
            "--sapi",
            "embed",
            "--thread-safety",
            "zts",
        ],
    );
    assert!(plan.contains("--enable-embed"), "{plan}");
    assert!(plan.contains("--enable-zts"), "{plan}");
    assert!(!plan.contains("--enable-cli"), "{plan}");

    let plan = ok(&root, &["plan", "php@8.5", "--sapi", "cli,embed-static"]);
    assert!(plan.contains("--enable-embed=static"), "{plan}");

    let _ = fs::remove_dir_all(&root);
}
