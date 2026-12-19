//! PHP 8.6 的 Package 路径回归：完整闭包不依赖旧 `recipes/`。
//!
//! 临时资源根的 `recipes/` 只有空 `catalog.toml`，`packages/` 和 `bundles/`
//! 指向仓库新布局，用来证明 `php@8.6` 的 plan/list/add/remove 都走新路径。

use std::fs;
use std::os::unix::fs::symlink;
use std::path::{Path, PathBuf};
use std::process::{Command, Output};

fn repo() -> PathBuf {
    PathBuf::from(env!("CARGO_MANIFEST_DIR"))
}

fn isolated_root() -> PathBuf {
    let root = std::env::temp_dir().join(format!(
        "phprt-php86-package-{}-{}",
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
fn php_86_commands_work_without_legacy_recipes() {
    let root = isolated_root();
    let plan = ok(&root, &["plan", "php@8.6"]);
    assert!(plan.contains("product:php@8.6.0"), "{plan}");
    assert!(plan.contains("component:openssl"), "{plan}");
    assert!(plan.contains("--with-openssl-argon2"), "{plan}");
    assert!(plan.contains("dep:libcurl"), "{plan}");
    assert!(plan.contains("dep:sqlite"), "{plan}");
    assert!(plan.contains("dep:libzip"), "{plan}");
    assert!(plan.contains("--disable-gd"), "{plan}");
    assert!(plan.contains("--disable-intl"), "{plan}");
    assert!(plan.contains("sed -i"), "{plan}");
    assert!(plan.contains("$LDFLAGS"), "{plan}");
    assert!(plan.contains("bin/php-config"), "{plan}");

    let list = ok(&root, &["list", "php@8.6"]);
    assert!(list.contains("ssh2"), "{list}");
    assert!(list.contains("available"), "{list}");
    assert!(list.contains("gd"), "{list}");
    assert!(list.contains("intl"), "{list}");
    assert!(list.contains("bundled"), "{list}");

    ok(&root, &["graph", "php@8.6"]);

    // 可选内置组件与外部组件同时选择，依赖闭包完整。
    let plan = ok(
        &root,
        &[
            "plan",
            "php@8.6",
            "--component",
            "intl",
            "--component",
            "gd",
            "--component",
            "ssh2",
        ],
    );
    assert!(plan.contains("component:intl"), "{plan}");
    assert!(plan.contains("dep:icu"), "{plan}");
    assert!(plan.contains("component:gd"), "{plan}");
    assert!(plan.contains("dep:libpng"), "{plan}");
    assert!(plan.contains("component:ssh2"), "{plan}");
    assert!(plan.contains("dep:libssh2"), "{plan}");
    assert!(plan.contains("dep:libcurl"), "{plan}");

    // gd 的 PHP 8.6 新 feature 拉入 libtiff 时，平台默认的 libtiff 后端生效。
    let plan = ok(
        &root,
        &["plan", "php@8.6", "--component", "gd=feature:[tiff]"],
    );
    assert!(plan.contains("dep:libtiff"), "{plan}");
    assert!(plan.contains("--with-tiff"), "{plan}");
    for dep in ["dep:webp", "dep:zstd", "dep:jbig", "dep:lerc"] {
        assert!(plan.contains(dep), "缺少 {dep}：\n{plan}");
    }

    // 外部组件 add/remove 只改方案与 state，不访问旧 recipes。
    ok(&root, &["add", "php@8.6", "ssh2"]);
    let plan = ok(&root, &["plan", "php@8.6"]);
    assert!(plan.contains("component:ssh2"), "{plan}");
    ok(&root, &["remove", "php@8.6", "ssh2"]);
    let plan = ok(&root, &["plan", "php@8.6"]);
    assert!(!plan.contains("component:ssh2"), "{plan}");

    // 内置组件需要显式选择编译方式；shared 模式不折叠进产品但进入构建顺序。
    ok(&root, &["add", "php@8.6", "gd=mode:shared"]);
    let plan = ok(&root, &["plan", "php@8.6"]);
    assert!(plan.contains("component:gd"), "{plan}");
    assert!(plan.contains("--enable-gd"), "{plan}");
    assert!(
        plan.find("product:php@8.6.0").unwrap() < plan.find("component:gd").unwrap(),
        "{plan}"
    );
    ok(&root, &["remove", "php@8.6", "gd"]);

    // 只登记、没有独立 Recipe 的内置扩展不能单独选择。
    let out = run(&root, &["plan", "php@8.6", "--component", "bcmath"]);
    assert!(!out.status.success());
    let stderr = String::from_utf8_lossy(&out.stderr);
    assert!(stderr.contains("没有独立 Component Recipe"), "{stderr}");

    // 产品 domain（SAPI / 线程模型）继续工作。
    let plan = ok(
        &root,
        &[
            "plan",
            "php@8.6",
            "--sapi",
            "cli,embed",
            "--thread-safety",
            "zts",
        ],
    );
    assert!(plan.contains("--enable-zts"), "{plan}");
    assert!(plan.contains("--enable-embed"), "{plan}");
    assert!(!plan.contains("--enable-fpm"), "{plan}");

    let _ = fs::remove_dir_all(&root);
}
