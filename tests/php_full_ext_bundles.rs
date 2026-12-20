//! PHP 7.4～8.5 全扩展变体 Bundle（`php-full-ext@<系列>`）的 plan 回归。

use std::fs;
use std::os::unix::fs::symlink;
use std::path::{Path, PathBuf};
use std::process::{Command, Output};

fn repo() -> PathBuf {
    PathBuf::from(env!("CARGO_MANIFEST_DIR"))
}

fn isolated_root() -> PathBuf {
    let root = std::env::temp_dir().join(format!(
        "phprt-php-full-ext-{}-{}",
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

fn ok(root: &Path, args: &[&str]) -> Output {
    let out = run(root, args);
    assert!(
        out.status.success(),
        "phprt {} 失败：\n{}\n{}",
        args.join(" "),
        String::from_utf8_lossy(&out.stdout),
        String::from_utf8_lossy(&out.stderr)
    );
    out
}

#[test]
fn php_full_ext_bundles_plan_all_series() {
    let root = isolated_root();
    // (系列, 默认组件数, ZTS 参数, openssl argon2, gd avif)
    let cases = [
        ("7.4", 60, "--enable-maintainer-zts", false, false),
        ("8.0", 63, "--enable-zts", false, false),
        ("8.1", 63, "--enable-zts", false, true),
        ("8.2", 67, "--enable-zts", false, true),
        ("8.3", 67, "--enable-zts", false, true),
        ("8.4", 67, "--enable-zts", false, true),
        ("8.5", 67, "--enable-zts", true, true),
    ];

    for (series, expected_components, zts_flag, has_argon2, has_avif) in cases {
        let target = format!("php-full-ext@{series}");
        let available = ok(
            &root,
            &["available", "--product", "php", "--series", series],
        );
        let available = String::from_utf8_lossy(&available.stdout);
        assert!(available.contains(&target), "缺少 {target}：\n{available}");

        let out = ok(&root, &["plan", &target]);
        let plan = String::from_utf8_lossy(&out.stdout);
        let stderr = String::from_utf8_lossy(&out.stderr);
        assert!(
            !stderr.contains("自动使用唯一可用线"),
            "{target} 出现自动选线：\n{stderr}"
        );
        assert!(
            plan.contains(&format!(".phprt/php-full-ext-{series}.")),
            "{target} 没有独立安装树：\n{plan}"
        );
        let components = plan
            .lines()
            .filter(|line| {
                line.starts_with('[')
                    && line.contains("] component:")
            })
            .count();
        assert_eq!(
            components, expected_components,
            "{target} 默认组件数不符：\n{plan}"
        );
        assert!(plan.contains("--enable-fpm"), "{target}\n{plan}");
        assert!(plan.contains("--enable-embed"), "{target}\n{plan}");
        assert!(plan.contains(zts_flag), "{target}\n{plan}");
        assert_eq!(
            plan.contains("--with-openssl-argon2"),
            has_argon2,
            "{target} openssl argon2 不符合预期：\n{plan}"
        );
        assert_eq!(
            plan.contains("--with-avif"),
            has_avif,
            "{target} gd avif 不符合预期：\n{plan}"
        );
    }

    let _ = fs::remove_dir_all(&root);
}
