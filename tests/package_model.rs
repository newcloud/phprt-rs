//! Package 路径多 Product Package 与内置组件模型回归。
//!
//! 临时资源根里放三个同名 `demo` 产品包：
//! - `demo-1-0`：系列 1.0，带一个有 Recipe 的内置组件和一个仅登记的内置组件；
//! - `demo-1-0-alt`：同系列 1.0 的另一个 Product Package（id 不同），用于验证
//!   Bundle 的 `package` 选择；
//! - `demo-2-0`：系列 2.0，与 1.0 共用同一个逻辑组件名 `builtin`。
//!
//! 不读取仓库根 `recipes/`，证明这批行为完全由 Package/Source/Bundle 驱动。

use std::fs;
use std::path::{Path, PathBuf};
use std::process::{Command, Output};

fn repo() -> PathBuf {
    PathBuf::from(env!("CARGO_MANIFEST_DIR"))
}

fn fixture() -> PathBuf {
    let root = std::env::temp_dir().join(format!(
        "phprt-package-model-{}-{}",
        std::process::id(),
        std::time::SystemTime::now()
            .duration_since(std::time::UNIX_EPOCH)
            .unwrap()
            .as_nanos()
    ));
    let _ = fs::remove_dir_all(&root);
    fs::create_dir_all(root.join("recipes")).unwrap();
    fs::write(root.join("recipes/catalog.toml"), "").unwrap();
    fs::create_dir_all(root.join("packages")).unwrap();
    fs::create_dir_all(root.join("bundles/platform")).unwrap();
    fs::create_dir_all(root.join("bundles/product/demo")).unwrap();

    // 公共 defs.star / toolchain.toml / images.toml 是仓库资源，直接复制。
    for name in ["defs.star", "toolchain.toml", "images.toml"] {
        fs::copy(
            repo().join("packages").join(name),
            root.join("packages").join(name),
        )
        .unwrap();
    }
    write(
        &root,
        "bundles/platform/default.toml",
        r#"name = "default"
default = true

[toolchain]
linker = "system"
"#,
    );

    // 共享依赖 libdemo 1.0。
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
        "packages/dep/libdemo/source.toml",
        r#"[versions."1.0"]
artifacts = [
  { version = "1.0.0", url = "https://example.invalid/libdemo-1.0.0.tar.gz", sha256 = "aaaa" },
]
"#,
    );
    write(
        &root,
        "packages/dep/libdemo/libdemo.star",
        r#"TARGET = dep(
    build = autoconf(
        configure = ["--prefix={tree}"],
        make = ["true", "true"],
    ),
    artifacts = ["lib/libdemo.a"],
    desc = "libdemo",
)
"#,
    );

    let product_recipe = |configure: &str| {
        format!(
            r#"PROFILE = product_profile(
    tools = ["make", "sh"],
    bundled_path = "ext/{{name}}",
    modes = {{
        "static": mode(strategy = "fold"),
        "shared": mode(strategy = "standalone", steps = ["true"], artifacts = ["lib/{{name}}.so"]),
    }},
    defaults = {{"bundled": "static", "external": "shared"}},
    audit = "none",
)

def target(ctx):
    return product(
        build = autoconf(
            configure = ["--prefix={{tree}}", "{configure}"],
            make = ["true", "true"],
        ),
        artifacts = ["bin/demo"],
        profile = PROFILE,
        desc = "demo " + ctx["product_series"] + " " + ctx["package"]["id"],
    )

TARGET = target
"#
        )
    };
    let component_recipe = |flag: &str| {
        format!(
            r#"def target(ctx):
    return component(
        modes = ["static", "shared"],
        needs = ["libdemo"],
        configure = ["--enable-{flag}"],
        artifacts = ["lib/demo-{flag}.so"],
        desc = "builtin {flag} " + ctx["product_series"],
    )

TARGET = target
"#
        )
    };

    // 产品包 demo-1-0：1.0 系列，登记 builtin（有 Recipe）和 index_only（无 Recipe）。
    write(
        &root,
        "packages/product/demo-1/package.toml",
        r#"schema = 1
kind = "product"
name = "demo"
id = "demo-1-0"
series = ["1.0"]
extendable = true
recipe = "demo.star"

[components.builtin]
recipe = "ext/builtin.star"

[components.builtin.deps."1.0"]
libdemo = ["1.0"]

[components.index_only]
"#,
    );
    write(
        &root,
        "packages/product/demo-1/source.toml",
        r#"[versions."1.0"]
artifacts = [
  { version = "1.0.0", url = "https://example.invalid/demo-1.0.0.tar.gz", sha256 = "bbbb" },
]
"#,
    );
    write(
        &root,
        "packages/product/demo-1/demo.star",
        &product_recipe("--one"),
    );
    write(
        &root,
        "packages/product/demo-1/ext/builtin.star",
        &component_recipe("one"),
    );

    // 同系列 1.0 的另一个 Product Package，靠 Bundle 的 package id 选择。
    // 不重复声明 source.toml，源码线由同逻辑名的 demo-1-0 提供。
    write(
        &root,
        "packages/product/demo-1-alt/package.toml",
        r#"schema = 1
kind = "product"
name = "demo"
id = "demo-1-0-alt"
series = ["1.0"]
extendable = true
recipe = "demo.star"

[components.builtin]
recipe = "ext/builtin.star"

[components.builtin.deps."1.0"]
libdemo = ["1.0"]
"#,
    );
    write(
        &root,
        "packages/product/demo-1-alt/demo.star",
        &product_recipe("--alt"),
    );
    write(
        &root,
        "packages/product/demo-1-alt/ext/builtin.star",
        &component_recipe("alt"),
    );

    // 产品包 demo-2-0：2.0 系列，复用同一个逻辑组件名 builtin。
    write(
        &root,
        "packages/product/demo-2/package.toml",
        r#"schema = 1
kind = "product"
name = "demo"
id = "demo-2-0"
series = ["2.0"]
extendable = true
recipe = "demo.star"

[components.builtin]
recipe = "ext/builtin.star"

[components.builtin.deps."2.0"]
libdemo = ["1.0"]
"#,
    );
    write(
        &root,
        "packages/product/demo-2/source.toml",
        r#"[versions."2.0"]
artifacts = [
  { version = "2.0.0", url = "https://example.invalid/demo-2.0.0.tar.gz", sha256 = "cccc" },
]
"#,
    );
    write(
        &root,
        "packages/product/demo-2/demo.star",
        &product_recipe("--two"),
    );
    write(
        &root,
        "packages/product/demo-2/ext/builtin.star",
        &component_recipe("two"),
    );

    // 1.0 默认 Bundle 选 demo-1-0；2.0 选 demo-2-0。
    write(
        &root,
        "bundles/product/demo/demo-1.0.toml",
        r#"product = "demo"
series = "1.0"
package = "demo-1-0"
name = "default"
default = true

[deps]
libdemo = "1.0"

[default_components]
builtin = {}
"#,
    );
    write(
        &root,
        "bundles/product/demo/demo-2.0.toml",
        r#"product = "demo"
series = "2.0"
package = "demo-2-0"
name = "default"
default = true

[deps]
libdemo = "1.0"

[default_components]
builtin = {}
"#,
    );
    root
}

fn write(root: &Path, rel: &str, content: &str) {
    let path = root.join(rel);
    fs::create_dir_all(path.parent().unwrap()).unwrap();
    fs::write(path, content).unwrap();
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
fn multiple_product_packages_select_by_series_and_bundle_package() {
    let root = fixture();
    let plan1 = ok(&root, &["plan", "demo@1.0"]);
    assert!(plan1.contains("product:demo@1.0.0"), "{plan1}");
    assert!(plan1.contains("component:builtin"), "{plan1}");
    assert!(plan1.contains("dep:libdemo"), "{plan1}");
    assert!(plan1.contains("--enable-one"), "{plan1}");
    assert!(plan1.contains("--one"), "{plan1}");
    assert!(!plan1.contains("--enable-two"), "{plan1}");

    let plan2 = ok(&root, &["plan", "demo@2.0"]);
    assert!(plan2.contains("product:demo@2.0.0"), "{plan2}");
    assert!(plan2.contains("component:builtin"), "{plan2}");
    assert!(plan2.contains("--enable-two"), "{plan2}");
    assert!(plan2.contains("--two"), "{plan2}");
    assert!(!plan2.contains("--enable-one"), "{plan2}");

    // Bundle 的 package 指向同系列另一个 Product Package 时，应选中该包的
    // Recipe 与内置组件定义，而不是按同名系列取第一个包。
    write(
        &root,
        "bundles/product/demo/demo-1.0.toml",
        r#"product = "demo"
series = "1.0"
package = "demo-1-0-alt"
name = "default"
default = true

[deps]
libdemo = "1.0"

[default_components]
builtin = {}
"#,
    );
    let alt = ok(&root, &["plan", "demo@1.0"]);
    assert!(alt.contains("--alt"), "{alt}");
    assert!(alt.contains("--enable-alt"), "{alt}");
    assert!(!alt.contains("--enable-one"), "{alt}");

    let _ = fs::remove_dir_all(&root);
}

#[test]
fn index_only_builtin_is_registered_but_not_a_selectable_component() {
    let root = fixture();
    let out = run(&root, &["plan", "demo@1.0", "--component", "index_only"]);
    assert!(!out.status.success());
    let stderr = String::from_utf8_lossy(&out.stderr);
    assert!(stderr.contains("没有独立 Component Recipe"), "{stderr}");
    assert!(stderr.contains("index_only"), "{stderr}");
    let _ = fs::remove_dir_all(&root);
}

#[test]
fn builtin_component_dep_constraints_apply_from_package_toml() {
    let root = fixture();
    // 把 2.0 产品包的内置组件约束改成不存在的 dependency 线，bundle 仍写
    // libdemo = 1.0；应因 Package [components.builtin.deps] 冲突失败。
    write(
        &root,
        "packages/product/demo-2/package.toml",
        r#"schema = 1
kind = "product"
name = "demo"
id = "demo-2-0"
series = ["2.0"]
extendable = true
recipe = "demo.star"

[components.builtin]
recipe = "ext/builtin.star"

[components.builtin.deps."2.0"]
libdemo = ["2.0"]
"#,
    );
    let out = run(&root, &["plan", "demo@2.0"]);
    assert!(!out.status.success());
    let stderr = String::from_utf8_lossy(&out.stderr);
    assert!(stderr.contains("libdemo"), "{stderr}");
    let _ = fs::remove_dir_all(&root);
}

#[test]
fn multiple_default_product_bundles_for_same_series_are_rejected() {
    let root = fixture();
    write(
        &root,
        "bundles/product/demo/alt-default.toml",
        r#"product = "demo"
series = "1.0"
package = "demo-1-0-alt"
name = "alt"
default = true
"#,
    );
    let out = run(&root, &["plan", "demo@1.0"]);
    assert!(!out.status.success());
    let stderr = String::from_utf8_lossy(&out.stderr);
    assert!(stderr.contains("多个默认 Product Bundle"), "{stderr}");
    let _ = fs::remove_dir_all(&root);
}
