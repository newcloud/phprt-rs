//! 每个产品系列都必须能加载 recipe 并求出方案。
//!
//! bundle 指向不存在的线、组件 needs 不存在的依赖、产品 LINES 漏系列这类错误
//! 只有真正加载时才暴露；这里把 `plan` 跑一遍，让 `cargo test` 默认覆盖。

use std::fs;
use std::os::unix::fs::PermissionsExt;
use std::path::{Path, PathBuf};
use std::process::Command;

fn collect_bundles(dir: &Path, out: &mut Vec<PathBuf>) {
    for entry in fs::read_dir(dir).expect("读产品 bundles") {
        let path = entry.expect("读 bundle 条目").path();
        if path.is_dir() {
            collect_bundles(&path, out);
        } else if path.extension().and_then(|ext| ext.to_str()) == Some("toml") {
            out.push(path);
        }
    }
}

fn product_series() -> Vec<String> {
    let dir = Path::new(env!("CARGO_MANIFEST_DIR"))
        .join("bundles")
        .join("product");
    let mut files = Vec::new();
    collect_bundles(&dir, &mut files);
    let mut out = Vec::new();
    for bundle in files {
        let text = fs::read_to_string(&bundle).unwrap();
        let table: toml::Table = toml::from_str(&text).unwrap();
        let Some(header) = table.get("product").and_then(|v| v.as_table()) else {
            continue;
        };
        let Some(product) = header.get("product").and_then(|v| v.as_str()) else {
            continue;
        };
        let Some(series) = header.get("series").and_then(|v| v.as_str()) else {
            continue;
        };
        if header.get("tag").and_then(|v| v.as_str()) != Some("default") {
            continue;
        }
        out.push(format!("{product}@{series}"));
    }
    out.sort();
    out
}

#[test]
#[ignore = "slow: 逐个产品系列跑完整 plan；完整验收用 cargo test -- --include-ignored"]
fn every_product_series_plans() {
    let root = std::env::temp_dir().join(format!("phprt-recipe-smoke-{}", std::process::id()));
    let _ = fs::remove_dir_all(&root);
    fs::create_dir_all(&root).unwrap();
    let repo_root = Path::new(env!("CARGO_MANIFEST_DIR"));
    std::os::unix::fs::symlink(repo_root.join("packages"), root.join("packages")).unwrap();
    std::os::unix::fs::symlink(repo_root.join("bundles"), root.join("bundles")).unwrap();
    let all = product_series();
    assert!(!all.is_empty(), "bundles/product 下没有产品系列");
    let php_tree = fake_php_tree(&root);
    for target in all {
        let mut command = Command::new(env!("CARGO_BIN_EXE_phprt"));
        command.arg("--root").arg(&root).arg("plan").arg(&target);
        if target.starts_with("frankenphp@") {
            command.arg(format!("--php-path={}", php_tree.display()));
        }
        let out = command.output().expect("启动 phprt plan");
        assert!(
            out.status.success(),
            "{target} plan 失败：\n{}{}",
            String::from_utf8_lossy(&out.stdout),
            String::from_utf8_lossy(&out.stderr)
        );
    }
    let _ = fs::remove_dir_all(&root);
}

/// 假 PHP 树：只满足 FrankenPHP 的输入校验，不参与真实构建。
fn fake_php_tree(root: &Path) -> PathBuf {
    let tree = root.join("fake-php");
    fs::create_dir_all(tree.join("bin")).unwrap();
    fs::create_dir_all(tree.join("lib")).unwrap();
    let php_config = tree.join("bin/php-config");
    fs::write(&php_config, "#!/bin/sh\necho 8.5.13\n").unwrap();
    let php = tree.join("bin/php");
    fs::write(&php, "#!/bin/sh\necho 'Thread Safety => enabled'\n").unwrap();
    for path in [&php_config, &php] {
        let mut mode = fs::metadata(path).unwrap().permissions();
        mode.set_mode(0o755);
        fs::set_permissions(path, mode).unwrap();
    }
    fs::write(tree.join("lib/libphp.so"), "").unwrap();
    tree
}
