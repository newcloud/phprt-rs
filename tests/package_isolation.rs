//! 第一阶段迁移边界：Nginx 的 Package 路径不读取旧 `recipes/`。
//!
//! 隔离资源根里 `recipes/` 只有一个空 `catalog.toml`，没有任何旧 Nginx
//! recipe/bundle；`packages/` 与 `bundles/` 指向仓库的新布局。Nginx 命令仍
//! 必须成功，证明事实来源只来自 Package/Source/Bundle 索引与包内 Recipe。

use std::fs;
use std::os::unix::fs::symlink;
use std::path::{Path, PathBuf};
use std::process::{Command, Output};

fn repo() -> PathBuf {
    PathBuf::from(env!("CARGO_MANIFEST_DIR"))
}

fn isolated_root() -> PathBuf {
    let root = std::env::temp_dir().join(format!(
        "phprt-package-isolation-{}-{}",
        std::process::id(),
        std::time::SystemTime::now()
            .duration_since(std::time::UNIX_EPOCH)
            .unwrap()
            .as_nanos()
    ));
    let _ = fs::remove_dir_all(&root);
    fs::create_dir_all(root.join("recipes")).unwrap();
    // recipes/ 里只有空 catalog 占位，没有旧 Nginx recipe、组件或 bundle。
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
fn nginx_commands_work_without_legacy_recipes() {
    let root = isolated_root();
    for target in ["nginx@1.29", "nginx@1.30", "nginx@1.31"] {
        let plan = ok(&root, &["plan", target]);
        assert!(plan.contains("product:nginx@"), "{plan}");
        assert!(plan.contains("dep:libxcrypt"), "{plan}");
    }

    let plan = ok(&root, &["plan", "nginx@1.29", "--feature=-xcrypt"]);
    assert!(!plan.contains("dep:libxcrypt"), "{plan}");
    assert!(
        !plan
            .lines()
            .any(|line| line.contains("--with-ld-opt") && line.contains("libxcrypt")),
        "{plan}"
    );

    let plan = ok(
        &root,
        &[
            "plan",
            "nginx@1.29",
            "--component",
            "lua-nginx-module",
            "--component",
            "ngx-brotli",
        ],
    );
    assert!(plan.contains("component:lua-nginx-module"), "{plan}");
    assert!(plan.contains("component:ngx-brotli"), "{plan}");
    assert!(plan.contains("--add-dynamic-module="), "{plan}");

    let list = ok(&root, &["list", "nginx@1.29"]);
    assert!(list.contains("xcrypt"), "{list}");
    ok(&root, &["graph", "nginx@1.29"]);
    ok(&root, &["audit", "nginx@1.29"]);

    // add / remove 只改方案与 state，不访问旧 recipes。
    ok(&root, &["add", "nginx@1.29", "ngx-brotli"]);
    let plan = ok(&root, &["plan", "nginx@1.29"]);
    assert!(plan.contains("component:ngx-brotli"), "{plan}");
    ok(&root, &["remove", "nginx@1.29", "ngx-brotli"]);
    let plan = ok(&root, &["plan", "nginx@1.29"]);
    assert!(!plan.contains("component:ngx-brotli"), "{plan}");

    let _ = fs::remove_dir_all(&root);
}

#[test]
fn nginx_dynamic_constraint_still_uses_new_path() {
    let root = isolated_root();
    let out = run(
        &root,
        &[
            "plan",
            "nginx@1.29",
            "--component",
            "lua-nginx-module",
            "--dep",
            "pcre2=variant:static",
        ],
    );
    assert!(!out.status.success());
    let stderr = String::from_utf8_lossy(&out.stderr);
    assert!(stderr.contains("pcre2-dynamic-module"), "{stderr}");
    assert!(stderr.contains("component:lua-nginx-module"), "{stderr}");
    let _ = fs::remove_dir_all(&root);
}
