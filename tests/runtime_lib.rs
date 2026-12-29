//! `--type=runtime-lib` 单独构建依赖库：版本来源、参数校验和命令拒绝（只跑 plan，不编译）。

use std::path::PathBuf;
use std::process::Command;

fn repo() -> PathBuf {
    PathBuf::from(env!("CARGO_MANIFEST_DIR"))
}

fn phprt(args: &[&str]) -> (bool, String) {
    let root = std::env::temp_dir().join(format!("phprt-lib-standalone-{}", std::process::id()));
    std::fs::create_dir_all(&root).unwrap();
    let output = Command::new(env!("CARGO_BIN_EXE_phprt"))
        .arg("--resources")
        .arg(repo())
        .arg("--root")
        .arg(&root)
        .args(args)
        .output()
        .unwrap();
    let text = format!(
        "{}{}",
        String::from_utf8_lossy(&output.stdout),
        String::from_utf8_lossy(&output.stderr)
    );
    (output.status.success(), text)
}

#[test]
fn explicit_line_plans_into_opt() {
    let (ok, text) = phprt(&["plan", "--type=runtime-lib", "lmdb@1.0"]);
    assert!(ok, "{text}");
    assert!(text.contains("runtime-lib lmdb"), "{text}");
    assert!(text.contains("[deps] lmdb 1.0."), "{text}");
    assert!(text.contains(".phprt/opt/lmdb-1.0."), "{text}");
}

#[test]
fn platform_main_line_and_lib_variant() {
    let (ok, text) = phprt(&[
        "plan",
        "--type=runtime-lib",
        "zstd",
        "--lib-variant",
        "static",
    ]);
    assert!(ok, "{text}");
    assert!(text.contains("(线 1.6, static)"), "{text}");
}

#[test]
fn lib_variant_and_deps_variant_are_separate() {
    for (args, root, deps) in [
        (vec![], "shared", "shared"),
        (vec!["--lib-variant", "static"], "static", "shared"),
        (vec!["--deps-variant", "static"], "shared", "static"),
        (
            vec!["--lib-variant", "static", "--deps-variant", "static"],
            "static",
            "static",
        ),
    ] {
        let mut full = vec![
            "plan",
            "--type=runtime-lib",
            "openssl@3.5",
            "--feature",
            "zlib",
        ];
        full.extend(args.iter().copied());
        let (ok, text) = phprt(&full);
        assert!(ok, "{full:?}: {text}");
        assert!(
            text.contains(&format!("(线 3.5, {root})")),
            "{full:?}: {text}"
        );
        assert!(
            text.contains(&format!("(线 2.3, {deps})")),
            "{full:?}: {text}"
        );
    }
    let (ok, text) = phprt(&[
        "plan",
        "--type=runtime-lib",
        "openssl@3.5",
        "--feature",
        "zlib",
        "--deps-variant",
        "static",
        "--dep",
        "zlib=variant:shared",
    ]);
    assert!(ok, "{text}");
    assert!(text.contains("(线 2.3, shared)"), "{text}");
}

#[test]
fn static_is_ambiguous_for_runtime_lib_and_variants_are_runtime_lib_only() {
    let (ok, text) = phprt(&["plan", "--type=runtime-lib", "zstd@1.6", "--static"]);
    assert!(!ok && text.contains("--lib-variant static"), "{text}");
    for flag in ["--lib-variant", "--deps-variant"] {
        let (ok, text) = phprt(&["plan", "php@8.5", flag, "static"]);
        assert!(!ok && text.contains("只用于 --type=runtime-lib"), "{text}");
    }
}

#[test]
fn missing_platform_main_line_is_an_error() {
    let (ok, text) = phprt(&["plan", "--type=runtime-lib", "lmdb"]);
    assert!(!ok, "{text}");
    assert!(text.contains("没有配置 lmdb 的主线"), "{text}");
    assert!(text.contains("可用：0.9, 1.0"), "{text}");
}

#[test]
fn platform_line_for_another_package_lists_both_commands() {
    let (ok, text) = phprt(&["plan", "--type=runtime-lib", "zlib"]);
    assert!(!ok, "{text}");
    assert!(
        text.contains("phprt install --type=runtime-lib zlib@<线>"),
        "{text}"
    );
    assert!(
        text.contains("phprt install --type=runtime-lib zlib-ng-compat@2.3"),
        "{text}"
    );
}

#[test]
fn wrong_type_suggests_runnable_commands() {
    let (ok, text) = phprt(&["plan", "--type=runtime-lib", "php@8.5"]);
    assert!(!ok && text.contains("去掉 --type=runtime-lib"), "{text}");
    let (ok, text) = phprt(&["plan", "--type=runtime-lib", "tirpc@1.3"]);
    assert!(
        !ok && text.contains("--type=runtime-lib libtirpc@<线>"),
        "{text}"
    );
    let (ok, text) = phprt(&["plan", "--type=runtime-lib", "tirpc@libtirpc@1.3"]);
    assert!(!ok, "{text}");
}

#[test]
fn dep_naming_the_root_is_an_error() {
    for value in ["lmdb=0.9", "lmdb=variant:static", "lmdb=feature:[x]"] {
        let (ok, text) = phprt(&["plan", "--type=runtime-lib", "lmdb@1.0", "--dep", value]);
        assert!(!ok, "{value}: {text}");
        assert!(text.contains("写的是本次安装的库本身"), "{value}: {text}");
    }
}

#[test]
fn feature_applies_to_the_root() {
    let (ok, text) = phprt(&[
        "plan",
        "--type=runtime-lib",
        "openssl@3.5",
        "--feature",
        "zlib",
    ]);
    assert!(ok, "{text}");
    assert!(
        text.contains("dep:zlib") || text.contains("zlib-ng"),
        "{text}"
    );
    let (ok, text) = phprt(&["plan", "--type=runtime-lib", "openssl@3.5"]);
    assert!(ok, "{text}");
}

#[test]
fn dep_outside_the_closure_is_an_error() {
    let (ok, text) = phprt(&[
        "plan",
        "--type=runtime-lib",
        "lmdb@1.0",
        "--dep",
        "openssl=3.5",
    ]);
    assert!(!ok, "{text}");
    assert!(text.contains("不在 lmdb 的依赖闭包里"), "{text}");
}

#[test]
fn undeclared_and_state_arguments_are_rejected() {
    for (extra, want) in [
        (&["--sapi", "cli"][..], "dep:lmdb 没有声明 sapi 段"),
        (
            &["--thread-safety", "zts"],
            "dep:lmdb 没有声明 thread_safety 段",
        ),
        (&["--php-path", "/x"], "dep:lmdb 没有声明 php_path 输入"),
        (&["--component", "gd"], "dep:lmdb 没有组件"),
        (&["--reset"], "没有 state"),
        (&["--runtime-lib", "zstd@1.6"], "--runtime-lib"),
    ] {
        let mut args = vec!["install", "--type=runtime-lib", "lmdb@1.0"];
        args.extend_from_slice(extra);
        let (ok, text) = phprt(&args);
        assert!(!ok && text.contains(want), "{args:?}: {text}");
    }
    let (ok, text) = phprt(&["plan", "--type=runtime-lib", "lmdb@1.0", "--json"]);
    assert!(ok, "{text}");
}

#[test]
fn other_commands_reject_runtime_lib_type() {
    for args in [
        vec!["show", "--type=runtime-lib", "lmdb@1.0"],
        vec!["remove", "--type=runtime-lib", "lmdb@1.0", "x"],
        vec!["scheme", "--type=runtime-lib", "lmdb@1.0"],
        vec!["update", "--type=runtime-lib", "lmdb@1.0"],
        vec!["add", "--type=runtime-lib", "lmdb@1.0", "x"],
    ] {
        let (ok, text) = phprt(&args);
        assert!(!ok, "{text}");
        assert!(text.contains("单独装的库没有 state"), "{text}");
    }
}

fn dep_line<'a>(text: &'a str, name: &str) -> Vec<&'a str> {
    text.lines()
        .filter(|line| {
            line.split_whitespace().nth(1) == Some(&format!("dep:{name}"))
                && line.contains(". dep:")
        })
        .collect()
}

#[test]
fn product_runtime_lib_joins_the_plan_as_shared() {
    let (ok, text) = phprt(&["plan", "php@8.5", "--runtime-lib", "libvips@8.19"]);
    assert!(ok, "{text}");
    assert!(dep_line(&text, "libvips")[0].ends_with("shared"), "{text}");
    assert!(dep_line(&text, "glib")[0].ends_with("shared"), "{text}");
}

#[test]
fn deps_variant_only_touches_runtime_lib_exclusive_deps() {
    let (ok, text) = phprt(&[
        "plan",
        "php@8.5",
        "--runtime-lib",
        "libvips@8.19=deps-variant:static",
    ]);
    assert!(ok, "{text}");
    assert!(dep_line(&text, "libvips")[0].ends_with("shared"), "{text}");
    assert!(dep_line(&text, "glib")[0].ends_with("static"), "{text}");
    assert!(dep_line(&text, "expat")[0].ends_with("static"), "{text}");
    // zlib / pcre2 / libffi 产品也用：固定 shared
    for name in ["pcre2", "libffi"] {
        assert!(
            dep_line(&text, name)[0].ends_with("shared"),
            "{name}: {text}"
        );
    }
}

#[test]
fn shared_deps_must_be_shared_on_both_sides() {
    let (ok, text) = phprt(&[
        "plan",
        "php@8.5",
        "--static",
        "--runtime-lib",
        "libvips@8.19",
    ]);
    assert!(!ok, "{text}");
    assert!(text.contains("两边都是 shared"), "{text}");
    assert!(text.contains("--dep zlib=variant:shared"), "{text}");
    assert!(text.contains("不写 --runtime-lib libvips"), "{text}");
    let (ok, text) = phprt(&[
        "plan",
        "php@8.5",
        "--static",
        "--runtime-lib",
        "libvips@8.19",
        "--dep",
        "zlib=variant:shared",
        "--dep",
        "pcre2=variant:shared",
        "--dep",
        "libffi=variant:shared",
        // libvips 默认 feature 带 libtiff，libtiff 用 xz / zstd，和 zip 扩展的 libzip 共用。
        "--dep",
        "xz=variant:shared",
        // zip 扩展的 libzip 是 static，不能链 shared zstd（dep constraints），关掉它的 zstd；
        // 这样 zstd 只在 libvips 那边，不再写 --dep zstd。
        "--dep",
        "libzip=feature:[-zstd]",
    ]);
    assert!(ok, "{text}");
}

#[test]
fn two_runtime_libs_must_agree_on_a_shared_exclusive_dep() {
    let (ok, text) = phprt(&[
        "plan",
        "php@8.5",
        "--runtime-lib",
        "libvips@8.19=deps-variant:static",
        "--runtime-lib",
        "glib@2.86",
    ]);
    assert!(!ok && text.contains("要求的形态不同"), "{text}");
}

#[test]
fn product_runtime_lib_errors() {
    for (args, want) in [
        (
            vec!["--runtime-lib", "zstd@1.6"],
            "产品已经链接了依赖槽 zstd",
        ),
        (
            vec!["--runtime-lib", "tirpc@1.3"],
            "--runtime-lib libtirpc@<线>",
        ),
        (vec!["--runtime-lib", "libvips"], "没有配置 libvips 的主线"),
        (
            vec!["--runtime-lib", "libvips@8.19", "--dep", "libvips=8.19"],
            "版本只从 --runtime-lib libvips@<线> 给",
        ),
        (
            vec![
                "--runtime-lib",
                "libvips@8.19",
                "--dep",
                "glib=variant:static",
            ],
            "deps-variant:static",
        ),
        (
            vec!["--runtime-lib", "libvips@8.19", "--runtime-lib", "libvips"],
            "重复写了 libvips",
        ),
        (
            vec!["--runtime-lib", "libvips@8.19=lib-variant:static"],
            "固定 shared",
        ),
        (
            vec!["--runtime-lib", "libvips@8.19=source:system"],
            "必须由 phprt 构建",
        ),
        (
            vec!["--runtime-lib", "lmdb@1.0=feature:[x]"],
            "dep:lmdb 没有 feature x",
        ),
    ] {
        let mut full = vec!["plan", "php@8.5"];
        full.extend(args.iter().copied());
        let (ok, text) = phprt(&full);
        assert!(!ok, "{full:?}: {text}");
        assert!(text.contains(want), "{full:?}: {text}");
    }
}

#[test]
fn add_and_remove_need_a_component_or_runtime_lib() {
    let (ok, text) = phprt(&["add", "php@8.5"]);
    assert!(!ok && text.contains("<COMPONENT>"), "{text}");
    let (ok, text) = phprt(&["remove", "php@8.5", "swoole", "--runtime-lib", "lmdb"]);
    assert!(!ok && text.contains("cannot be used with"), "{text}");
    let (ok, text) = phprt(&["remove", "php@8.5", "--runtime-lib", "lmdb"]);
    assert!(!ok && text.contains("不是 php@8.5 的运行时库"), "{text}");
}

#[test]
fn dep_constraints_feature_requires_another_feature() {
    // libvips：cgif 只在 imagequant 也开时生效（recipe 的 constraints）。
    let (ok, text) = phprt(&[
        "plan",
        "--type=runtime-lib",
        "libvips@8.19",
        "--feature=-*,png,cgif",
    ]);
    assert!(!ok, "{text}");
    assert!(
        text.contains("error[libvips-cgif-needs-imagequant]"),
        "{text}"
    );
    assert!(text.contains("去掉 cgif：--feature=-cgif"), "{text}");
    assert!(
        text.contains("加上 imagequant：--feature=imagequant"),
        "{text}"
    );
    let (ok, text) = phprt(&[
        "plan",
        "--type=runtime-lib",
        "libvips@8.19",
        "--feature=-*,imagequant,cgif",
    ]);
    assert!(ok, "{text}");
    let (ok, text) = phprt(&[
        "plan",
        "--type=runtime-lib",
        "libvips@8.19",
        "--feature=-*,uhdr",
    ]);
    assert!(
        !ok && text.contains("error[libvips-uhdr-needs-jpeg]"),
        "{text}"
    );
    // 在默认上去掉 imagequant：cgif 还开着，命中。
    let (ok, text) = phprt(&[
        "plan",
        "--type=runtime-lib",
        "libvips@8.19",
        "--feature=-imagequant",
    ]);
    assert!(
        !ok && text.contains("error[libvips-cgif-needs-imagequant]"),
        "{text}"
    );
    // 默认集合两个都开，不命中。
    let (ok, text) = phprt(&["plan", "--type=runtime-lib", "libvips@8.19"]);
    assert!(ok, "{text}");
}

#[test]
fn dep_constraints_link_variant() {
    // libzip static + zstd feature 不能链 shared zstd（libzip 1.12.1 CMakeLists.txt 第 265～269 行）。
    let (ok, text) = phprt(&[
        "plan",
        "--type=runtime-lib",
        "libzip@1.12",
        "--lib-variant",
        "static",
    ]);
    assert!(!ok, "{text}");
    assert!(
        text.contains("error[libzip-static-needs-static-zstd]"),
        "{text}"
    );
    assert!(text.contains("去掉 zstd：--feature=-zstd"), "{text}");
    assert!(
        text.contains("zstd 改 static：--dep zstd=variant:static"),
        "{text}"
    );
    assert!(
        text.contains("libzip 改 shared：--lib-variant shared"),
        "{text}"
    );
    for extra in [
        vec!["--deps-variant", "static"],
        vec!["--dep", "zstd=variant:static"],
        vec!["--feature=-zstd"],
    ] {
        let mut args = vec![
            "plan",
            "--type=runtime-lib",
            "libzip@1.12",
            "--lib-variant",
            "static",
        ];
        args.extend(extra);
        let (ok, text) = phprt(&args);
        assert!(ok, "{args:?}\n{text}");
    }
    // 和 --runtime-lib 共用的 zstd 只能 shared：改法里不给 zstd 改 static。
    let (ok, text) = phprt(&[
        "plan",
        "php@8.5",
        "--static",
        "--runtime-lib",
        "libvips@8.19",
        "--dep",
        "zlib=variant:shared",
        "--dep",
        "pcre2=variant:shared",
        "--dep",
        "libffi=variant:shared",
        "--dep",
        "xz=variant:shared",
        "--dep",
        "zstd=variant:shared",
    ]);
    assert!(!ok, "{text}");
    assert!(
        text.contains("error[libzip-static-needs-static-zstd]"),
        "{text}"
    );
    assert!(text.contains("zstd 改不了 static"), "{text}");
    // 平常的 --static：zstd 也是 static，不命中。
    let (ok, text) = phprt(&["plan", "php@8.5", "--static"]);
    assert!(ok, "{text}");
}
