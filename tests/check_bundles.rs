//! `scripts/check-bundles.py` 的仓库检查与错误夹具。

use std::fs;
use std::path::{Path, PathBuf};
use std::process::{Command, Output};

fn repo() -> PathBuf {
    PathBuf::from(env!("CARGO_MANIFEST_DIR"))
}

fn temp_root(name: &str) -> PathBuf {
    let root =
        std::env::temp_dir().join(format!("phprt-check-bundles-{name}-{}", std::process::id()));
    let _ = fs::remove_dir_all(&root);
    fs::create_dir_all(&root).unwrap();
    root
}

fn write(root: &Path, rel: &str, content: &str) {
    let path = root.join(rel);
    fs::create_dir_all(path.parent().unwrap()).unwrap();
    fs::write(path, content).unwrap();
}

fn fixture(name: &str) -> PathBuf {
    let root = temp_root(name);
    write(
        &root,
        "packages/product/demo/package.toml",
        r#"schema = 1
kind = "product"
name = "demo"
id = "demo-1.0"
series = "1.0"
recipe = "demo.star"
"#,
    );
    write(
        &root,
        "packages/product/demo-alt/package.toml",
        r#"schema = 1
kind = "product"
name = "demo"
id = "demo-1.0-alt"
series = "1.0"
recipe = "demo.star"
"#,
    );
    write(
        &root,
        "packages/dep/libdemo/package.toml",
        r#"schema = 1
kind = "dep"
name = "libdemo"
id = "libdemo"
recipe = "libdemo.star"
"#,
    );
    write(
        &root,
        "bundles/product/demo/demo@1.0.toml",
        r#"[product]
product = "demo"
series = "1.0"
package_name = "demo-1.0"
tag = "default"

[deps]
libdemo = "1.0"
"#,
    );
    root
}

fn run_script(cwd: &Path) -> Output {
    Command::new("python3")
        .arg(repo().join("scripts/check-bundles.py"))
        .current_dir(cwd)
        .output()
        .expect("运行 check-bundles.py")
}

fn assert_ok(cwd: &Path) {
    let out = run_script(cwd);
    assert!(
        out.status.success(),
        "脚本应该通过：\n{}\n{}",
        String::from_utf8_lossy(&out.stdout),
        String::from_utf8_lossy(&out.stderr)
    );
    assert!(
        out.stdout.is_empty(),
        "{}",
        String::from_utf8_lossy(&out.stdout)
    );
    assert!(
        out.stderr.is_empty(),
        "{}",
        String::from_utf8_lossy(&out.stderr)
    );
}

fn assert_fail(cwd: &Path, needles: &[&str]) {
    let out = run_script(cwd);
    assert_eq!(out.status.code(), Some(1), "脚本应该失败");
    let stderr = String::from_utf8_lossy(&out.stderr);
    assert!(
        stderr.contains("Product Bundle validation failed:"),
        "{stderr}"
    );
    for needle in needles {
        assert!(
            stderr.contains(needle),
            "stderr 缺少 {needle:?}：\n{stderr}"
        );
    }
}

#[test]
fn repository_bundles_pass() {
    assert_ok(&repo());
}

#[test]
fn bundled_component_recipes_and_core_components_reject_component_lines() {
    let root = fixture("bundled-components");
    write(
        &root,
        "packages/product/demo/package.toml",
        r#"schema = 1
kind = "product"
name = "demo"
id = "demo-1.0"
series = "1.0"
recipe = "demo.star"
core_components = ["core_only"]

[component_recipes]
gd = "ext/gd.star"
"#,
    );
    for bullet in ["gd", "core_only"] {
        write(
            &root,
            "bundles/product/demo/demo@1.0.toml",
            &format!(
                r#"[product]
product = "demo"
series = "1.0"
package_name = "demo-1.0"
tag = "default"

[components]
{bullet} = "1.0"
"#
            ),
        );
        assert_fail(&root, &[&format!("{bullet} 是 bundled 组件")]);
    }
    let _ = fs::remove_dir_all(&root);
}

#[test]
fn default_tag_cannot_keep_default_suffix() {
    let root = fixture("default-suffix");
    fs::rename(
        root.join("bundles/product/demo/demo@1.0.toml"),
        root.join("bundles/product/demo/demo-default@1.0.toml"),
    )
    .unwrap();
    assert_fail(&root, &["demo-default@1.0.toml", "省略 tag"]);
    let _ = fs::remove_dir_all(&root);
}

#[test]
fn non_default_tag_requires_suffix_and_header_match() {
    let root = fixture("non-default");
    write(
        &root,
        "bundles/product/demo/demo-minimal@1.0.toml",
        r#"[product]
product = "demo"
series = "1.0"
package_name = "demo-1.0-alt"
tag = "minimal"
"#,
    );
    assert_ok(&root);

    fs::rename(
        root.join("bundles/product/demo/demo-minimal@1.0.toml"),
        root.join("bundles/product/demo/demo@1.0-alt.toml"),
    )
    .unwrap();
    assert_fail(&root, &["demo@1.0-alt.toml", "demo-minimal@1.0.toml"]);
    let _ = fs::remove_dir_all(&root);
}

#[test]
fn directory_and_header_mismatch_are_rejected() {
    let root = fixture("dir");
    fs::create_dir_all(root.join("bundles/product/other")).unwrap();
    fs::rename(
        root.join("bundles/product/demo/demo@1.0.toml"),
        root.join("bundles/product/other/demo@1.0.toml"),
    )
    .unwrap();
    assert_fail(&root, &["所在目录 'other'", "product='demo'"]);
    let _ = fs::remove_dir_all(&root);
}

#[test]
fn legacy_fields_are_rejected() {
    let root = fixture("legacy");
    write(
        &root,
        "bundles/product/demo/demo@1.0.toml",
        r#"[product]
product = "demo"
series = "1.0"
package = "demo-1.0"
name = "default"
default = true
"#,
    );
    assert_fail(&root, &["旧字段 package", "旧字段 name", "旧字段 default"]);
    let _ = fs::remove_dir_all(&root);
}

#[test]
fn package_reference_errors_are_rejected() {
    let root = fixture("package");
    write(
        &root,
        "bundles/product/demo/demo@1.0.toml",
        r#"[product]
product = "demo"
series = "1.0"
package_name = "missing"
tag = "default"
"#,
    );
    assert_fail(&root, &["Product Package 'missing' 不存在"]);

    write(
        &root,
        "bundles/product/demo/demo@1.0.toml",
        r#"[product]
product = "demo"
series = "1.0"
package_name = "libdemo"
tag = "default"
"#,
    );
    assert_fail(&root, &["类型不是 product"]);

    write(
        &root,
        "bundles/product/demo/demo@1.0.toml",
        r#"[product]
product = "demo"
series = "2.0"
package_name = "demo-1.0"
tag = "default"
"#,
    );
    assert_fail(&root, &["不支持系列 '2.0'"]);
    let _ = fs::remove_dir_all(&root);
}

#[test]
fn duplicate_tag_and_target_are_rejected() {
    let root = fixture("duplicate");
    write(
        &root,
        "bundles/product/demo/demo-minimal@1.0.toml",
        r#"[product]
product = "demo"
series = "1.0"
package_name = "demo-1.0-alt"
tag = "default"
"#,
    );
    assert_fail(&root, &["tag 'default'", "重复", "demo@1.0"]);

    write(
        &root,
        "bundles/product/demo/demo-minimal@1.0.toml",
        r#"[product]
product = "demo"
series = "1.0"
package_name = "demo-1.0-alt"
tag = "minimal"
"#,
    );
    assert_ok(&root);

    write(
        &root,
        "packages/product/demo-minimal/package.toml",
        r#"schema = 1
kind = "product"
name = "demo-minimal"
id = "demo-minimal-1.0"
series = "1.0"
recipe = "demo.star"
"#,
    );
    write(
        &root,
        "bundles/product/demo-minimal/demo-minimal@1.0.toml",
        r#"[product]
product = "demo-minimal"
series = "1.0"
package_name = "demo-minimal-1.0"
tag = "default"
"#,
    );
    assert_fail(&root, &["安装目标 demo-minimal@1.0", "冲突"]);
    let _ = fs::remove_dir_all(&root);
}

#[test]
fn content_keys_are_not_treated_as_unknown_headers() {
    let root = fixture("content");
    write(
        &root,
        "bundles/product/demo/demo@1.0.toml",
        r#"[product]
product = "demo"
series = "1.0"
package_name = "demo-1.0"
tag = "default"
features = ["xcrypt"]

[components]
swoole = "6.2"

[deps]
libdemo = "1.0"

[component_options.curl."1.0"]
features = ["ssl"]

[default_components]
curl = {}
"#,
    );
    assert_ok(&root);
    let _ = fs::remove_dir_all(&root);
}
