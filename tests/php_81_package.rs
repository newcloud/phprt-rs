//! PHP 8.1 / 8.0 的 Package 路径回归：完整闭包不依赖旧 `recipes/`。
//!
//! 临时资源根的 `recipes/` 只有空 `catalog.toml`，`packages/` 和 `bundles/`
//! 指向仓库新布局，用来证明两条系列都走新路径，且内置组件、外部 PECL
//! 组件与 `xcrypt` Feature 闭包完整。

use std::fs;
use std::os::unix::fs::symlink;
use std::path::{Path, PathBuf};
use std::process::{Command, Output};

fn repo() -> PathBuf {
    PathBuf::from(env!("CARGO_MANIFEST_DIR"))
}

fn isolated_root(tag: &str) -> PathBuf {
    let root = std::env::temp_dir().join(format!(
        "phprt-php-{tag}-package-{}-{}",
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

#[test]
fn php_81_80_commands_work_without_legacy_recipes() {
    for (
        series,
        patch,
        swoole_patch,
        swoole_line,
        icu_line,
        openssl_line,
        libcurl_line,
        libxml2_line,
        avif,
        old_cflags,
    ) in [
        (
            "8.1", "8.1.34", "6.0.2", "6.0", "77.1", "3.5", "8.23", "2.15", true, false,
        ),
        (
            "8.0", "8.0.30", "5.1.8", "5.1", "73.2", "1.1.1", "7.88", "2.11", false, true,
        ),
    ] {
        let root = isolated_root(series);
        let target = format!("php@{series}");
        let product = format!("product:php@{patch}");

        let plan = ok(&root, &["plan", &target]);
        assert!(plan.contains(&product), "{series}:\n{plan}");
        assert!(plan.contains("component:openssl"), "{series}:\n{plan}");
        assert!(plan.contains("component:opcache"), "{series}:\n{plan}");
        assert!(
            plan.contains("zend_extension=opcache.so"),
            "{series}:\n{plan}"
        );
        assert!(plan.contains("--disable-opcache"), "{series}:\n{plan}");
        assert!(!plan.contains("--with-openssl-argon2"), "{series}:\n{plan}");
        assert!(plan.contains("dep:libxcrypt"), "{series}:\n{plan}");
        assert!(plan.contains("features xcrypt"), "{series}:\n{plan}");
        assert!(
            plan.contains(&format!(
                "component:openssl         (bundled static, line {openssl_line})"
            )),
            "{series}:\n{plan}"
        );
        assert!(
            plan.contains(&format!("libcurl               {libcurl_line}")),
            "{series}:\n{plan}"
        );
        assert!(
            plan.contains(&format!("libxml2               {libxml2_line}")),
            "{series}:\n{plan}"
        );
        assert_eq!(
            plan.contains("-std=gnu17 -Wno-error=incompatible-pointer-types"),
            old_cflags,
            "{series}:\n{plan}"
        );
        assert!(plan.contains("dep:sqlite"), "{series}:\n{plan}");
        assert!(plan.contains("dep:libzip"), "{series}:\n{plan}");
        assert!(plan.contains("--disable-gd"), "{series}:\n{plan}");
        assert!(!plan.contains("--disable-intl"), "{series}:\n{plan}");

        let list = ok(&root, &["list", &target]);
        let line = |name: &str| {
            list.lines()
                .find(|line| line.starts_with(name) && line.contains("external"))
                .unwrap_or_else(|| panic!("{series} list 缺少外部组件 {name}：\n{list}"))
                .to_owned()
        };
        assert!(line("swoole").contains(swoole_patch), "{series}:\n{list}");
        assert!(line("ssh2").contains("1.5.0"), "{series}:\n{list}");
        assert!(line("xdebug").contains("3.5.3"), "{series}:\n{list}");
        assert!(!list.contains("protobuf"), "{series}:\n{list}");
        assert!(list.contains("xcrypt"), "{series}:\n{list}");
        assert!(list.contains("available"), "{series}:\n{list}");
        assert!(
            list.contains("gd") && list.contains("intl"),
            "{series}:\n{list}"
        );
        assert!(list.contains("bundled"), "{series}:\n{list}");

        ok(&root, &["graph", &target]);

        // 可选内置组件与依赖线：intl 随系列使用不同 ICU 线。
        let plan = ok(
            &root,
            &["plan", &target, "--component", "intl", "--component", "gd"],
        );
        assert!(plan.contains("component:intl"), "{series}:\n{plan}");
        assert!(plan.contains("dep:icu"), "{series}:\n{plan}");
        assert!(plan.contains(icu_line), "{series}:\n{plan}");
        assert!(plan.contains("--enable-intl"), "{series}:\n{plan}");
        assert!(plan.contains("component:gd"), "{series}:\n{plan}");
        assert!(plan.contains("dep:libpng"), "{series}:\n{plan}");
        assert!(plan.contains("--with-jpeg"), "{series}:\n{plan}");

        // gd 的 AVIF 从 8.1 起可用；TIFF 等 8.6 新开关在两条系列上都被拒绝。
        let out = run(
            &root,
            &["plan", &target, "--component", "gd=feature:[avif]"],
        );
        assert_eq!(out.status.success(), avif, "{series}");
        if avif {
            let plan = String::from_utf8_lossy(&out.stdout);
            assert!(plan.contains("dep:aom"), "{series}:\n{plan}");
            assert!(plan.contains("--with-avif"), "{series}:\n{plan}");
        } else {
            let stderr = String::from_utf8_lossy(&out.stderr);
            assert!(stderr.contains("feature avif"), "{series}: {stderr}");
        }
        let out = run(
            &root,
            &["plan", &target, "--component", "gd=feature:[tiff]"],
        );
        assert!(!out.status.success(), "{series} 应拒绝 gd tiff");
        let stderr = String::from_utf8_lossy(&out.stderr);
        assert!(
            stderr.contains("feature tiff") && stderr.contains("8.6"),
            "{series}: {stderr}"
        );

        // protobuf 5.36 不支持 8.1 / 8.0，选择时必须明确报错。
        let out = run(&root, &["plan", &target, "--component", "protobuf"]);
        assert!(!out.status.success(), "{series} 应拒绝 protobuf");
        let stderr = String::from_utf8_lossy(&out.stderr);
        assert!(stderr.contains("protobuf"), "{series}: {stderr}");

        // 全部外部 PECL 组件与依赖闭包可同时求解。
        let plan = ok(
            &root,
            &[
                "plan",
                &target,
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
        ] {
            assert!(
                plan.contains(&format!("component:{component}")),
                "{series} 缺少组件 {component}：\n{plan}"
            );
        }
        assert!(!plan.contains("component:protobuf"), "{series}:\n{plan}");
        for dep in [
            "dep:libyaml",
            "dep:imagemagick",
            "dep:libmemcached",
            "dep:librdkafka",
            "dep:rabbitmq-c",
            "dep:libssh2",
        ] {
            assert!(plan.contains(dep), "{series} 缺少依赖 {dep}：\n{plan}");
        }
        if swoole_line == "5.1" {
            assert!(plan.contains("--enable-openssl"), "{series}:\n{plan}");
        } else {
            assert!(plan.contains("--enable-swoole"), "{series}:\n{plan}");
            assert!(plan.contains("--with-openssl-dir="), "{series}:\n{plan}");
        }
        assert!(
            plan.contains("component:swoole") && plan.contains(&format!("line {swoole_line}")),
            "{series}:\n{plan}"
        );

        // 外部组件 add/remove 只改方案与 state，不访问旧 recipes。
        ok(&root, &["add", &target, "yaml"]);
        let plan = ok(&root, &["plan", &target]);
        assert!(plan.contains("component:yaml"), "{series}:\n{plan}");
        ok(&root, &["remove", &target, "yaml"]);
        let plan = ok(&root, &["plan", &target]);
        assert!(!plan.contains("component:yaml"), "{series}:\n{plan}");

        // 内置组件需要显式选择编译方式；shared 模式不折叠进产品但进入构建顺序。
        ok(&root, &["add", &target, "gd=mode:shared"]);
        let plan = ok(&root, &["plan", &target]);
        assert!(plan.contains("component:gd"), "{series}:\n{plan}");
        assert!(plan.contains("--enable-gd"), "{series}:\n{plan}");
        assert!(
            plan.find(&product).unwrap() < plan.find("component:gd").unwrap(),
            "{series}:\n{plan}"
        );
        ok(&root, &["remove", &target, "gd"]);

        // 8.1 / 8.0 的 opcache 默认 shared，移除后不再加载 opcache.so。
        ok(&root, &["remove", &target, "opcache"]);
        let plan = ok(&root, &["plan", &target]);
        assert!(!plan.contains("component:opcache"), "{series}:\n{plan}");
        assert!(
            !plan.contains("zend_extension=opcache.so"),
            "{series}:\n{plan}"
        );

        // 只登记、没有独立 Recipe 的内置扩展不能单独选择。
        let out = run(&root, &["plan", &target, "--component", "bcmath"]);
        assert!(!out.status.success(), "{series}");
        let stderr = String::from_utf8_lossy(&out.stderr);
        assert!(
            stderr.contains("没有独立 Component Recipe"),
            "{series}: {stderr}"
        );

        // embed SAPI 不要求同时启用 cli；zts 使用 --enable-zts。
        let plan = ok(
            &root,
            &["plan", &target, "--sapi", "embed", "--thread-safety", "zts"],
        );
        assert!(plan.contains("--enable-embed"), "{series}:\n{plan}");
        assert!(plan.contains("--enable-zts"), "{series}:\n{plan}");
        assert!(!plan.contains("--enable-cli"), "{series}:\n{plan}");

        let plan = ok(&root, &["plan", &target, "--sapi", "cli,embed-static"]);
        assert!(plan.contains("--enable-embed=static"), "{series}:\n{plan}");

        let _ = fs::remove_dir_all(&root);
    }
}
