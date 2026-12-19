//! FrankenPHP 1.14 的 Package 路径回归：完整闭包不依赖旧 `recipes/`。
//!
//! 产品本身没有源码包，版本来自 `package.toml`；xcaddy 也是无源码工具，
//! 版本写在工具包里；watcher / brotli 是依赖包，go / patchelf 是工具包。

use std::fs;
use std::os::unix::fs::{PermissionsExt, symlink};
use std::path::{Path, PathBuf};
use std::process::{Command, Output};

fn repo() -> PathBuf {
    PathBuf::from(env!("CARGO_MANIFEST_DIR"))
}

fn isolated_root() -> PathBuf {
    let root = std::env::temp_dir().join(format!(
        "phprt-frankenphp-package-{}-{}",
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

fn fake_php_tree(root: &Path, name: &str, php_version: &str, zts: bool, embed: &str) -> PathBuf {
    let tree = root.join(name);
    fs::create_dir_all(tree.join("bin")).unwrap();
    fs::create_dir_all(tree.join("lib")).unwrap();
    let php_config = tree.join("bin/php-config");
    fs::write(&php_config, format!("#!/bin/sh\necho {php_version}\n")).unwrap();
    let php = tree.join("bin/php");
    let safety = if zts { "enabled" } else { "disabled" };
    fs::write(
        &php,
        format!("#!/bin/sh\necho 'Thread Safety => {safety}'\n"),
    )
    .unwrap();
    for path in [&php_config, &php] {
        let mut mode = fs::metadata(path).unwrap().permissions();
        mode.set_mode(0o755);
        fs::set_permissions(path, mode).unwrap();
    }
    if embed == "shared" {
        fs::write(tree.join("lib/libphp.so"), "").unwrap();
    } else if embed == "static" {
        fs::write(tree.join("lib/libphp.a"), "").unwrap();
    }
    tree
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
fn frankenphp_commands_work_without_legacy_recipes() {
    let root = isolated_root();
    let target = "frankenphp@1.14";
    let shared = fake_php_tree(&root, "php-shared", "8.6.0", true, "shared");
    let shared_arg = format!("--php-path={}", shared.display());

    let plan = ok(&root, &["plan", target, &shared_arg]);
    assert!(plan.contains("product:frankenphp@1.14.0"), "{plan}");
    assert!(plan.contains("tool:go@1.27.4"), "{plan}");
    assert!(plan.contains("tool:xcaddy@0.4.7"), "{plan}");
    assert!(plan.contains("tool:patchelf@0.19.3"), "{plan}");
    assert!(
        plan.contains("dep:watcher               0.14.5  shared"),
        "{plan}"
    );
    assert!(
        plan.contains("dep:brotli                1.2.1  shared"),
        "{plan}"
    );
    assert!(
        plan.contains("GOBIN=.phprt/build/tools/xcaddy-0.4.7/bin go install github.com/caddyserver/xcaddy/cmd/xcaddy@v0.4.7"),
        "{plan}"
    );
    assert!(plan.contains("-std=c++20 -O2 -fPIC -shared"), "{plan}");
    assert!(plan.contains("libwatcher-c.so"), "{plan}");
    assert!(
        plan.contains(
            "outputs    lib/libbrotlienc.so, lib/libbrotlidec.so, lib/libbrotlicommon.so"
        ),
        "{plan}"
    );
    assert!(
        plan.contains("--with github.com/dunglas/frankenphp/caddy@v1.14.0"),
        "{plan}"
    );
    assert!(
        plan.contains("--with github.com/dunglas/mercure/caddy@v1.1.6"),
        "{plan}"
    );
    assert!(
        plan.contains("--with github.com/dunglas/vulcain/caddy@v1.4.6"),
        "{plan}"
    );
    assert!(
        plan.contains("--with github.com/dunglas/caddy-cbrotli@v1.0.1"),
        "{plan}"
    );
    assert!(
        plan.contains(&format!("PHP={};", shared.display())),
        "{plan}"
    );
    assert!(plan.contains("outputs    bin/frankenphp"), "{plan}");
    assert!(
        plan.contains("outputs    include/wtr/watcher-c.h, lib/libwatcher-c.so"),
        "{plan}"
    );
    assert!(!plan.contains("product:php@"), "{plan}");

    // --static：watcher / brotli 都选 static 变体，产品链接静态库。
    let plan = ok(&root, &["plan", target, "--static", &shared_arg]);
    assert!(
        plan.contains("dep:watcher               0.14.5  static"),
        "{plan}"
    );
    assert!(
        plan.contains("dep:brotli                1.2.1  static"),
        "{plan}"
    );
    assert!(
        plan.contains("outputs    include/wtr/watcher-c.h, lib/libwatcher-c.a"),
        "{plan}"
    );
    assert!(
        plan.contains("outputs    lib/libbrotlienc.a, lib/libbrotlidec.a, lib/libbrotlicommon.a"),
        "{plan}"
    );
    assert!(plan.contains("-lwatcher-c -lstdc++"), "{plan}");

    // 只有 static embed 的 PHP 树也能通过输入校验。
    let static_tree = fake_php_tree(&root, "php-static", "8.6.0", true, "static");
    let static_arg = format!("--php-path={}", static_tree.display());
    let plan = ok(&root, &["plan", target, &static_arg]);
    assert!(plan.contains("libphp.a"), "{plan}");

    // 版本来自 Package 而不是旧 catalog：1.14 解析到 1.14.0，显式补丁也可用。
    let plan = ok(&root, &["plan", "frankenphp@1.14.0", &shared_arg]);
    assert!(plan.contains("product:frankenphp@1.14.0"), "{plan}");

    // 输入校验失败路径。
    let out = run(&root, &["plan", target]);
    assert!(!out.status.success(), "缺 --php-path 应失败");
    let stderr = String::from_utf8_lossy(&out.stderr);
    assert!(stderr.contains("需要 --php-path"), "{stderr}");

    let nts = fake_php_tree(&root, "php-nts", "8.6.0", false, "shared");
    let nts_arg = format!("--php-path={}", nts.display());
    let out = run(&root, &["plan", target, &nts_arg]);
    assert!(!out.status.success(), "NTS PHP 应失败");
    let stderr = String::from_utf8_lossy(&out.stderr);
    assert!(stderr.contains("需要 ZTS PHP"), "{stderr}");

    let old = fake_php_tree(&root, "php-old", "8.1.34", true, "shared");
    let old_arg = format!("--php-path={}", old.display());
    let out = run(&root, &["plan", target, &old_arg]);
    assert!(!out.status.success(), "PHP 8.1 应失败");
    let stderr = String::from_utf8_lossy(&out.stderr);
    assert!(stderr.contains("需要 PHP >= 8.2"), "{stderr}");

    let no_embed = fake_php_tree(&root, "php-no-embed", "8.6.0", true, "none");
    let no_embed_arg = format!("--php-path={}", no_embed.display());
    let out = run(&root, &["plan", target, &no_embed_arg]);
    assert!(!out.status.success(), "没有 embed 的 PHP 应失败");
    let stderr = String::from_utf8_lossy(&out.stderr);
    assert!(stderr.contains("PHP 没有 embed"), "{stderr}");

    let _ = fs::remove_dir_all(&root);
}
