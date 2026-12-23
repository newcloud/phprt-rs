//! 主 link unit 的静态意向：只跑 `plan --json`，不下载、不编译。

use std::fs;
use std::path::{Path, PathBuf};
use std::process::Command;

use serde_json::Value;

struct Fixture {
    root: PathBuf,
}

impl Fixture {
    fn new(name: &str) -> Self {
        let root =
            std::env::temp_dir().join(format!("phprt-static-plan-{name}-{}", std::process::id()));
        let _ = fs::remove_dir_all(&root);
        fs::create_dir_all(&root).unwrap();
        let repo = Path::new(env!("CARGO_MANIFEST_DIR"));
        copy_dir(&repo.join("packages"), &root.join("packages"));
        copy_dir(&repo.join("bundles"), &root.join("bundles"));
        Self { root }
    }

    fn plan(&self, args: &[&str]) -> Value {
        let output = Command::new(env!("CARGO_BIN_EXE_phprt"))
            .args(["plan", "php@8.5", "--json"])
            .args(args)
            .arg("--root")
            .arg(&self.root)
            .output()
            .unwrap();
        assert!(
            output.status.success(),
            "plan 失败:\n{}",
            String::from_utf8_lossy(&output.stderr)
        );
        serde_json::from_slice(&output.stdout).unwrap()
    }
}

impl Drop for Fixture {
    fn drop(&mut self) {
        let _ = fs::remove_dir_all(&self.root);
    }
}

fn nodes<'a>(plan: &'a Value, id: &str) -> Vec<&'a Value> {
    plan["order"]
        .as_array()
        .unwrap()
        .iter()
        .filter(|node| node["id"] == id)
        .collect()
}

fn node<'a>(plan: &'a Value, id: &str) -> &'a Value {
    nodes(plan, id)
        .into_iter()
        .next()
        .unwrap_or_else(|| panic!("plan 里没有 {id}"))
}

fn node_variant<'a>(plan: &'a Value, id: &str, variant: &str) -> &'a Value {
    nodes(plan, id)
        .into_iter()
        .find(|node| node["variant"] == variant)
        .unwrap_or_else(|| panic!("plan 里没有 {id}@{}", variant))
}

fn strings(value: &Value, key: &str) -> Vec<String> {
    value[key]
        .as_array()
        .map(|items| {
            items
                .iter()
                .map(|item| item.as_str().unwrap().to_owned())
                .collect()
        })
        .unwrap_or_default()
}

#[test]
fn static_plan_builds_only_static_deps() {
    let fixture = Fixture::new("static");
    let plan = fixture.plan(&["--static"]);

    let openssl = node_variant(&plan, "dep:openssl", "static");
    let configure = strings(openssl, "configure");
    assert!(
        configure.iter().any(|arg| arg == "no-shared"),
        "{configure:?}"
    );
    assert!(
        !configure.iter().any(|arg| arg == "shared"),
        "{configure:?}"
    );
    let outputs = strings(openssl, "artifacts");
    assert!(
        outputs.iter().any(|path| path.ends_with("lib/libssl.a")),
        "{outputs:?}"
    );
    assert!(
        !outputs.iter().any(|path| path.contains("libssl.so")),
        "{outputs:?}"
    );
    assert_eq!(nodes(&plan, "dep:openssl").len(), 1);

    // bundle 里的 ffi=mode:shared 只是默认值，--static 意图把它改成 fold。
    let ffi = node(&plan, "component:ffi");
    assert_eq!(ffi["mode"], "static");
    assert_eq!(ffi["strategy"], "fold");
    assert_eq!(node(&plan, "dep:libffi")["variant"], "static");

    let product = plan["order"]
        .as_array()
        .unwrap()
        .iter()
        .find(|node| node["kind"] == "product")
        .unwrap();
    let configure = strings(product, "configure");
    assert!(
        !configure.iter().any(|arg| arg.contains("--enable-embed")),
        "--static 不触发 embed SAPI: {configure:?}"
    );
}

#[test]
fn default_plan_builds_only_shared_deps() {
    let fixture = Fixture::new("shared");
    let plan = fixture.plan(&[]);

    let openssl = node_variant(&plan, "dep:openssl", "shared");
    let configure = strings(openssl, "configure");
    assert!(configure.iter().any(|arg| arg == "shared"), "{configure:?}");
    assert!(
        !configure.iter().any(|arg| arg == "no-shared"),
        "{configure:?}"
    );
    let outputs = strings(openssl, "artifacts");
    assert!(
        outputs.iter().any(|path| path.contains("libssl.so.")),
        "{outputs:?}"
    );
    assert!(
        !outputs.iter().any(|path| path.ends_with("libssl.a")),
        "{outputs:?}"
    );
    assert_eq!(nodes(&plan, "dep:openssl").len(), 1);

    let ffi = node(&plan, "component:ffi");
    assert_eq!(ffi["mode"], "shared");
    assert_eq!(ffi["strategy"], "standalone");
}

fn plan_product(product: &str, root: &Path, args: &[&str]) -> std::process::Output {
    Command::new(env!("CARGO_BIN_EXE_phprt"))
        .args(["plan", product, "--json"])
        .args(args)
        .arg("--root")
        .arg(root)
        .output()
        .unwrap()
}

#[test]
fn nginx_bundle_selects_libxcrypt_static() {
    let root =
        std::env::temp_dir().join(format!("phprt-dep-variants-nginx-{}", std::process::id()));
    let _ = fs::remove_dir_all(&root);
    fs::create_dir_all(&root).unwrap();
    link_repo(&root);

    let output = plan_product("nginx@1.31", &root, &[]);
    assert!(
        output.status.success(),
        "plan 失败:\n{}",
        String::from_utf8_lossy(&output.stderr)
    );
    let plan: Value = serde_json::from_slice(&output.stdout).unwrap();
    assert_eq!(node(&plan, "dep:libxcrypt")["variant"], "static");
    assert_eq!(nodes(&plan, "dep:libxcrypt").len(), 1);
    assert_eq!(node(&plan, "dep:openssl")["variant"], "shared");
    assert_eq!(node(&plan, "dep:pcre2")["variant"], "shared");
    assert_eq!(node(&plan, "dep:zlib")["variant"], "shared");

    let _ = fs::remove_dir_all(&root);
}

#[test]
fn cli_dep_variant_overrides_bundle_default() {
    let root = std::env::temp_dir().join(format!("phprt-dep-variants-cli-{}", std::process::id()));
    let _ = fs::remove_dir_all(&root);
    fs::create_dir_all(&root).unwrap();
    link_repo(&root);

    for product in ["nginx@1.29", "nginx@1.30", "nginx@1.31"] {
        for (arg, expected) in [
            ("libxcrypt=variant:static", "static"),
            ("libxcrypt=variant:shared", "shared"),
        ] {
            let output = plan_product(product, &root, &["--dep", arg]);
            assert!(
                output.status.success(),
                "{product} --dep {arg} plan 失败:\n{}",
                String::from_utf8_lossy(&output.stderr)
            );
            let plan: Value = serde_json::from_slice(&output.stdout).unwrap();
            assert_eq!(
                nodes(&plan, "dep:libxcrypt").len(),
                1,
                "{product} --dep {arg}"
            );
            assert_eq!(
                node(&plan, "dep:libxcrypt")["variant"],
                expected,
                "{product} --dep {arg}"
            );
        }
    }

    let _ = fs::remove_dir_all(&root);
}

#[test]
fn xcrypt_disabled_ignores_bundle_dep_variant() {
    let root = std::env::temp_dir().join(format!("phprt-dep-variants-off-{}", std::process::id()));
    let _ = fs::remove_dir_all(&root);
    fs::create_dir_all(&root).unwrap();
    link_repo(&root);

    let output = plan_product("nginx@1.31", &root, &["--feature=-xcrypt"]);
    assert!(
        output.status.success(),
        "plan 失败:\n{}",
        String::from_utf8_lossy(&output.stderr)
    );
    let plan: Value = serde_json::from_slice(&output.stdout).unwrap();
    assert!(nodes(&plan, "dep:libxcrypt").is_empty());

    let _ = fs::remove_dir_all(&root);
}

#[test]
fn php_legacy_bundles_keep_libxcrypt_static() {
    let root = std::env::temp_dir().join(format!("phprt-dep-variants-php-{}", std::process::id()));
    let _ = fs::remove_dir_all(&root);
    fs::create_dir_all(&root).unwrap();
    link_repo(&root);

    for product in ["php@7.4", "php@8.0", "php@8.1"] {
        let output = plan_product(product, &root, &[]);
        assert!(
            output.status.success(),
            "{product} plan 失败:\n{}",
            String::from_utf8_lossy(&output.stderr)
        );
        let plan: Value = serde_json::from_slice(&output.stdout).unwrap();
        assert_eq!(
            node(&plan, "dep:libxcrypt")["variant"],
            "static",
            "{product}"
        );
    }

    let _ = fs::remove_dir_all(&root);
}

#[test]
fn shared_component_keeps_shared_deps_under_static() {
    let fixture = Fixture::new("mixed");
    let plan = fixture.plan(&["--static", "--component", "curl=mode:shared"]);

    let openssl_variants: Vec<&str> = nodes(&plan, "dep:openssl")
        .into_iter()
        .map(node_variant_name)
        .collect();
    assert_eq!(openssl_variants.len(), 2);
    assert!(openssl_variants.contains(&"shared"), "{openssl_variants:?}");
    assert!(openssl_variants.contains(&"static"), "{openssl_variants:?}");

    let shared = node_variant(&plan, "dep:openssl", "shared");
    let configure = strings(shared, "configure");
    assert!(configure.iter().any(|arg| arg == "shared"), "{configure:?}");
    assert!(
        !configure.iter().any(|arg| arg == "no-shared"),
        "{configure:?}"
    );

    let static_ = node_variant(&plan, "dep:openssl", "static");
    let configure = strings(static_, "configure");
    assert!(
        configure.iter().any(|arg| arg == "no-shared"),
        "{configure:?}"
    );

    // libcurl 只被 shared 组件需要，只建 shared 变体。
    assert_eq!(nodes(&plan, "dep:libcurl").len(), 1);
    assert_eq!(node(&plan, "dep:libcurl")["variant"], "shared");

    let curl = node(&plan, "component:curl");
    assert_eq!(curl["mode"], "shared");
    assert_eq!(curl["strategy"], "standalone");
}

#[test]
fn cli_mode_wins_over_static_intent() {
    let fixture = Fixture::new("explicit");
    let plan = fixture.plan(&["--static", "--component", "ffi=mode:shared"]);

    // CLI 显式 shared 优先于 --static；bundle 默认的 shared 则会被 --static 覆盖。
    let ffi = node(&plan, "component:ffi");
    assert_eq!(ffi["mode"], "shared");
    assert_eq!(ffi["strategy"], "standalone");
    assert_eq!(node(&plan, "dep:libffi")["variant"], "shared");

    assert_eq!(nodes(&plan, "dep:openssl").len(), 1);
    assert_eq!(node(&plan, "dep:openssl")["variant"], "static");
}

#[test]
fn add_before_install_uses_bundle_dep_defaults() {
    // 未安装树时 add 只记方案；bundle 的 [dep_options] 默认值（libzip 的
    // bzip2 / lzma / zstd）也会给 order 带进 bzip2 / xz / libzstd，变体计算必须用
    // 合并后的 feature 集合，否则会报“依赖 bzip2 不属于任何 link unit”。
    let fixture = Fixture::new("add-absent");
    let output = Command::new(env!("CARGO_BIN_EXE_phprt"))
        .args(["add", "php@8.5", "swoole=version:6.3"])
        .arg("--root")
        .arg(&fixture.root)
        .output()
        .unwrap();
    assert!(
        output.status.success(),
        "add 失败:\n{}",
        String::from_utf8_lossy(&output.stderr)
    );
}

#[test]
fn add_that_changes_dep_features_applies_to_an_existing_component() {
    let fixture = Fixture::new("add-dep-change");
    let run = |args: &[&str]| {
        Command::new(env!("CARGO_BIN_EXE_phprt"))
            .args(args)
            .arg("--root")
            .arg(&fixture.root)
            .output()
            .unwrap()
    };

    let out = run(&["add", "php@8.5", "gd=mode:shared"]);
    assert!(
        out.status.success(),
        "首次 add 失败:
{}",
        String::from_utf8_lossy(&out.stderr)
    );

    // 组件已在方案里，但依赖 feature 变了：必须生效，不能提前返回。
    let out = run(&["add", "php@8.5", "gd=mode:shared,dep:jpeg[-simd]"]);
    assert!(
        out.status.success(),
        "改写 dep feature 失败:
{}",
        String::from_utf8_lossy(&out.stderr)
    );
    let state: Value = serde_json::from_str(
        &fs::read_to_string(fixture.root.join(".phprt/php-8.5/state.json")).unwrap(),
    )
    .unwrap();
    assert_eq!(
        state["components"]["gd"]["deps"]["jpeg"],
        serde_json::json!(["-simd"])
    );

    // 同样的输入再来一次：没有变化，按 no-op 返回。
    let out = run(&["add", "php@8.5", "gd=mode:shared,dep:jpeg[-simd]"]);
    assert!(out.status.success());
    let stdout = String::from_utf8_lossy(&out.stdout);
    assert!(stdout.contains("已在方案里"), "{stdout}");
}

#[test]
fn greatsql_icu_source_switches_graph_and_configure() {
    let root = std::env::temp_dir().join(format!("phprt-icu-source-{}", std::process::id()));
    let _ = fs::remove_dir_all(&root);
    fs::create_dir_all(&root).unwrap();
    link_repo(&root);
    let plan = |source: Option<&str>| {
        let mut command = Command::new(env!("CARGO_BIN_EXE_phprt"));
        command
            .args(["plan", "greatsql@8.4", "--json"])
            .arg("--root")
            .arg(&root);
        if let Some(source) = source {
            command.args(["--dep", &format!("icu=source:{source}")]);
        }
        let output = command.output().unwrap();
        assert!(
            output.status.success(),
            "plan 失败:\n{}",
            String::from_utf8_lossy(&output.stderr)
        );
        serde_json::from_slice::<Value>(&output.stdout).unwrap()
    };
    let icu_arg = |plan: &Value| -> String {
        let product = plan["order"]
            .as_array()
            .unwrap()
            .iter()
            .find(|node| node["kind"] == "product")
            .unwrap();
        strings(product, "configure")
            .into_iter()
            .find(|arg| arg.starts_with("-DWITH_ICU="))
            .unwrap()
    };

    // 默认 managed：进构建图，版本跟随 bundle 的 73.2；不使用精确路径断言。
    let managed = plan(None);
    assert_eq!(nodes(&managed, "dep:icu").len(), 1);
    assert!(icu_arg(&managed).starts_with("-DWITH_ICU=.phprt/opt/icu-"));

    // bundled：不生成 dep:icu 节点。
    let bundled = plan(Some("bundled"));
    assert!(nodes(&bundled, "dep:icu").is_empty());
    assert_eq!(icu_arg(&bundled), "-DWITH_ICU=bundled");

    // system：不生成节点，交给 CMake。
    let system = plan(Some("system"));
    assert!(nodes(&system, "dep:icu").is_empty());
    assert_eq!(icu_arg(&system), "-DWITH_ICU=system");
    let _ = fs::remove_dir_all(&root);
}

#[test]
fn variantless_deps_are_planned_once_without_variant() {
    // lua-resty-core / lua-resty-lrucache 是纯 Lua 包：没有 .a / .so，
    // shared / static 都不声明。plan 要能成功，并且只出现一个不带变体的节点。
    let root = std::env::temp_dir().join(format!("phprt-variantless-plan-{}", std::process::id()));
    let _ = fs::remove_dir_all(&root);
    fs::create_dir_all(&root).unwrap();
    link_repo(&root);
    let output = Command::new(env!("CARGO_BIN_EXE_phprt"))
        .args([
            "plan",
            "nginx@1.29",
            "--component",
            "lua-nginx-module",
            "--json",
        ])
        .arg("--root")
        .arg(&root)
        .output()
        .unwrap();
    assert!(
        output.status.success(),
        "plan 失败:\n{}",
        String::from_utf8_lossy(&output.stderr)
    );
    let plan: Value = serde_json::from_slice(&output.stdout).unwrap();
    for id in ["dep:lua-resty-core", "dep:lua-resty-lrucache"] {
        let found = nodes(&plan, id);
        assert_eq!(found.len(), 1, "{id} 应该只有一个节点: {found:?}");
        assert!(
            found[0].get("variant").is_none(),
            "{id} 不应该带变体: {}",
            found[0]
        );
    }
    let _ = fs::remove_dir_all(&root);
}

fn node_variant_name(node: &Value) -> &str {
    node["variant"].as_str().unwrap()
}

/// 夹具 root 的 `plan --json`；`--component` 等参数原样透传。
fn plan_json(root: &Path, args: &[&str]) -> std::process::Output {
    Command::new(env!("CARGO_BIN_EXE_phprt"))
        .args(["plan", "nginx@1.30", "--json"])
        .args(args)
        .arg("--root")
        .arg(root)
        .output()
        .unwrap()
}

#[test]
fn conflicts_reject_static_intent() {
    // lua-nginx-module 显式选了 dynamic：`--static` 违反 recipe 的约束，必须报错；
    // 不能把依赖悄悄改成 shared 继续构建。
    let root = std::env::temp_dir().join(format!("phprt-conflicts-{}", std::process::id()));
    let _ = fs::remove_dir_all(&root);
    fs::create_dir_all(&root).unwrap();
    link_repo(&root);

    let output = plan_json(
        &root,
        &["--static", "--component", "lua-nginx-module=mode:dynamic"],
    );
    assert!(
        !output.status.success(),
        "违反约束时必须报错，不能自动换变体"
    );
    let stderr = String::from_utf8_lossy(&output.stderr);
    assert!(stderr.contains("error[pcre2-dynamic-module]"), "{stderr}");
    assert!(stderr.contains("dep:pcre2 只支持 shared 变体"), "{stderr}");
    assert!(stderr.contains("父产品主 unit"), "{stderr}");
    assert!(
        stderr.contains("lua-nginx-module 的 dynamic 约束"),
        "{stderr}"
    );
    assert!(stderr.contains("本次请求：static（主 unit）"), "{stderr}");
    assert!(stderr.contains("原因：Nginx 使用 --static"), "{stderr}");
    // 组件还支持 static，报错里要给出这条出路。
    assert!(stderr.contains("mode:static"), "{stderr}");

    let _ = fs::remove_dir_all(&root);
}

#[test]
fn conflicts_from_two_components_report_only_the_first() {
    // 同一事实由两个组件声明：按 (dep, id) 排序只报第一条；
    // 第二条没有 reason，只输出「规则」行。
    let fixture = Fixture::new("conflicts-two");
    let brotli = fixture
        .root
        .join("packages/components/nginx/ngx-brotli/ngx-brotli.star");
    let text = fs::read_to_string(&brotli).unwrap();
    fs::write(
        &brotli,
        text.replace(
            "        prepare = prepare,\n",
            "        prepare = prepare,\n        constraints = [\n            conflicts(\n                id = \"a-brotli-pcre2\",\n                when = {\"mode\": \"dynamic\"},\n                fact = {\"unit\": \"parent\", \"dep\": \"pcre2\", \"variant\": \"static\"},\n            ),\n        ],\n",
        ),
    )
    .unwrap();

    let output = plan_json(
        &fixture.root,
        &[
            "--static",
            "--component",
            "lua-nginx-module=mode:dynamic",
            "--component",
            "ngx-brotli=mode:dynamic",
        ],
    );
    assert!(!output.status.success(), "命中约束时必须报错");
    let stderr = String::from_utf8_lossy(&output.stderr);
    assert!(stderr.contains("error[a-brotli-pcre2]"), "{stderr}");
    assert!(!stderr.contains("error[pcre2-dynamic-module]"), "{stderr}");
    assert!(
        stderr.contains("规则：") && stderr.contains("a-brotli-pcre2"),
        "{stderr}"
    );
    assert!(!stderr.contains("原因："), "{stderr}");
}

#[test]
fn static_intent_folds_nginx_component_into_product() {
    // nginx 的 static mode 就是 `--add-module`；`--static` 直接选中它，
    // pcre2 照旧 static，不会触发 dynamic 约束。
    let root = std::env::temp_dir().join(format!("phprt-static-fold-{}", std::process::id()));
    let _ = fs::remove_dir_all(&root);
    fs::create_dir_all(&root).unwrap();
    link_repo(&root);

    let output = plan_json(&root, &["--static", "--component", "lua-nginx-module"]);
    assert!(
        output.status.success(),
        "plan 失败:\n{}",
        String::from_utf8_lossy(&output.stderr)
    );
    let plan: Value = serde_json::from_slice(&output.stdout).unwrap();

    assert!(
        plan.get("constraints").is_none(),
        "static mode 不应触发 dynamic 约束: {}",
        plan["constraints"]
    );
    assert_eq!(node(&plan, "component:lua-nginx-module")["mode"], "static");
    assert_eq!(node(&plan, "dep:pcre2")["variant"], "static");

    let _ = fs::remove_dir_all(&root);
}

#[test]
fn constraints_are_reported_with_direction_and_identity() {
    // 约束只否定 static：默认（shared）安装天然满足，pcre2 只有 shared 一份；
    // plan 里保留 only 预览，并带上 id / 方向 / 不允许的链接方式。
    let root = std::env::temp_dir().join(format!("phprt-conflicts-shared-{}", std::process::id()));
    let _ = fs::remove_dir_all(&root);
    fs::create_dir_all(&root).unwrap();
    link_repo(&root);

    let output = plan_json(&root, &["--component", "lua-nginx-module"]);
    assert!(
        output.status.success(),
        "plan 失败:\n{}",
        String::from_utf8_lossy(&output.stderr)
    );
    let plan: Value = serde_json::from_slice(&output.stdout).unwrap();

    let constraints = plan["constraints"].as_array().unwrap();
    assert_eq!(constraints.len(), 1, "{constraints:?}");
    assert_eq!(constraints[0]["id"], "pcre2-dynamic-module");
    assert_eq!(constraints[0]["dep"], "pcre2");
    assert_eq!(constraints[0]["unit"], "parent");
    assert_eq!(constraints[0]["variant"], "static");
    assert_eq!(constraints[0]["by"], "lua-nginx-module");
    assert_eq!(constraints[0]["mode"], "dynamic");
    assert_eq!(strings(&constraints[0], "only"), ["shared"]);

    let pcre2 = nodes(&plan, "dep:pcre2");
    assert_eq!(pcre2.len(), 1, "{pcre2:?}");
    assert_eq!(pcre2[0]["variant"], "shared");

    let _ = fs::remove_dir_all(&root);
}

#[test]
fn constraints_only_apply_to_the_declaring_mode() {
    // 约束只挂在 dynamic 上；static（编进本体）时 pcre2 仍按 --static 静态构建。
    let root = std::env::temp_dir().join(format!(
        "phprt-conflicts-static-mode-{}",
        std::process::id()
    ));
    let _ = fs::remove_dir_all(&root);
    fs::create_dir_all(&root).unwrap();
    link_repo(&root);

    let output = plan_json(
        &root,
        &["--static", "--component", "lua-nginx-module=mode:static"],
    );
    assert!(
        output.status.success(),
        "plan 失败:\n{}",
        String::from_utf8_lossy(&output.stderr)
    );
    let plan: Value = serde_json::from_slice(&output.stdout).unwrap();
    assert!(
        plan.get("constraints").is_none(),
        "static 不应带上约束: {}",
        plan["constraints"]
    );
    assert_eq!(node(&plan, "dep:pcre2")["variant"], "static");
    assert_eq!(node(&plan, "component:lua-nginx-module")["mode"], "static");

    let _ = fs::remove_dir_all(&root);
}

#[test]
fn conflicts_fire_for_static_only_dep() {
    // 把 libxcrypt 改回只声明 static，构造真正的单变体 dep。
    let fixture = Fixture::new("conflicts-no-shared");
    let dep = fixture.root.join("packages/dep/libxcrypt/libxcrypt.star");
    let text = fs::read_to_string(&dep).unwrap();
    let start = text.find("            shared = {").unwrap();
    let end = text[start..].find("            },\n").unwrap() + start + "            },\n".len();
    fs::write(&dep, format!("{}{}", &text[..start], &text[end..])).unwrap();
    let component = fixture
        .root
        .join("packages/components/nginx/lua-nginx-module/lua-nginx-module.star");
    let text = fs::read_to_string(&component).unwrap();
    fs::write(
        &component,
        text.replace(
            r#"fact = {"unit": "parent", "dep": "pcre2", "variant": "static"}"#,
            r#"fact = {"unit": "parent", "dep": "libxcrypt", "variant": "static"}"#,
        ),
    )
    .unwrap();

    let output = plan_json(
        &fixture.root,
        &["--static", "--component", "lua-nginx-module=mode:dynamic"],
    );
    assert!(!output.status.success(), "缺 shared 变体时应该报错");
    let stderr = String::from_utf8_lossy(&output.stderr);
    assert!(
        stderr.contains("dep:libxcrypt 不能再以 static 构建"),
        "{stderr}"
    );
}

#[test]
#[ignore = "slow: 逐个坏 recipe 跑一次完整加载；完整验收用 cargo test -- --include-ignored"]
fn constraint_declarations_are_validated() {
    // (用例名, 原文, 替换后, 期望错误片段)
    let cases = [
        (
            "empty-id",
            r#"id = "pcre2-dynamic-module""#,
            r#"id = """#,
            "constraints 里有空 id",
        ),
        (
            "bad-mode",
            r#"when = {"mode": "dynamic"}"#,
            r#"when = {"mode": "shared"}"#,
            "里的 mode shared 不在 modes 里",
        ),
        (
            "unknown-when-key",
            r#"when = {"mode": "dynamic"}"#,
            r#"when = {"mode": "dynamic", "extra": "x"}"#,
            "unknown field",
        ),
        (
            "unit-self",
            r#"fact = {"unit": "parent", "dep": "pcre2", "variant": "static"}"#,
            r#"fact = {"unit": "self", "dep": "pcre2", "variant": "static"}"#,
            "fact.unit=self 暂不支持",
        ),
        (
            "unknown-fact-key",
            r#"fact = {"unit": "parent", "dep": "pcre2", "variant": "static"}"#,
            r#"fact = {"unit": "parent", "dep": "pcre2", "variant": "static", "extra": "x"}"#,
            "unknown field",
        ),
        (
            "bad-variant",
            r#"fact = {"unit": "parent", "dep": "pcre2", "variant": "static"}"#,
            r#"fact = {"unit": "parent", "dep": "pcre2", "variant": "both"}"#,
            "fact.variant=both 不合法",
        ),
        (
            "dep-not-in-slots",
            r#"fact = {"unit": "parent", "dep": "pcre2", "variant": "static"}"#,
            r#"fact = {"unit": "parent", "dep": "brotli", "variant": "static"}"#,
            "不在产品 nginx 的依赖槽里",
        ),
        (
            "duplicate-id",
            "        constraints = [\n",
            "        constraints = [\n            conflicts(id = \"pcre2-dynamic-module\", when = {\"mode\": \"dynamic\"}, fact = {\"unit\": \"parent\", \"dep\": \"pcre2\", \"variant\": \"static\"}),\n",
            "约束 id 重复",
        ),
    ];

    for (name, from, to, expected) in cases {
        let fixture = Fixture::new(name);
        let component = fixture
            .root
            .join("packages/components/nginx/lua-nginx-module/lua-nginx-module.star");
        let text = fs::read_to_string(&component).unwrap();
        assert!(text.contains(from), "{name}: 原文没找到 {from}");
        fs::write(&component, text.replace(from, to)).unwrap();

        let output = plan_json(
            &fixture.root,
            &["--static", "--component", "lua-nginx-module=mode:dynamic"],
        );
        assert!(!output.status.success(), "{name}: 应该报错");
        let stderr = String::from_utf8_lossy(&output.stderr);
        assert!(stderr.contains(expected), "{name}: {stderr}");
    }
}

#[test]
fn constraint_reason_does_not_change_the_plan() {
    // 约束只做校验：改 reason 不影响构建计划，只改 plan 的 constraints 文本。
    let fixture = Fixture::new("reason-digest");
    let component = fixture
        .root
        .join("packages/components/nginx/lua-nginx-module/lua-nginx-module.star");
    let text = fs::read_to_string(&component).unwrap();

    let args = ["--component", "lua-nginx-module"];
    let first: Value = {
        let output = plan_json(&fixture.root, &args);
        assert!(
            output.status.success(),
            "{}",
            String::from_utf8_lossy(&output.stderr)
        );
        serde_json::from_slice(&output.stdout).unwrap()
    };

    fs::write(
        &component,
        text.replace(
            "请移除 --static，或单独将 PCRE2 配置为 shared。",
            "改过的原因文本。",
        ),
    )
    .unwrap();
    let second: Value = {
        let output = plan_json(&fixture.root, &args);
        assert!(
            output.status.success(),
            "{}",
            String::from_utf8_lossy(&output.stderr)
        );
        serde_json::from_slice(&output.stdout).unwrap()
    };

    assert_eq!(first["order"], second["order"]);
    assert_eq!(
        first["constraints"][0]["only"],
        second["constraints"][0]["only"]
    );
    assert_ne!(
        first["constraints"][0]["reason"],
        second["constraints"][0]["reason"]
    );
}

#[test]
fn dep_build_type_is_rejected() {
    let fixture = Fixture::new("rejected");
    let defaults = fixture.root.join("bundles/platform/fedora43.toml");
    let text = fs::read_to_string(&defaults).unwrap();
    fs::write(
        &defaults,
        format!("dep_build_type = \"static+shared\"\n{text}"),
    )
    .unwrap();

    let output = Command::new(env!("CARGO_BIN_EXE_phprt"))
        .args(["plan", "php@8.5", "--json"])
        .arg("--root")
        .arg(&fixture.root)
        .output()
        .unwrap();
    assert!(!output.status.success(), "dep_build_type 应该被拒绝");
    let stderr = String::from_utf8_lossy(&output.stderr);
    assert!(stderr.contains("dep_build_type"), "{stderr}");
}

#[test]
fn parallel_constraint_rejects_nts_and_allows_zts() {
    let fixture = Fixture::new("parallel-zts");
    let out = plan_product("php@8.5", &fixture.root, &["--component", "parallel"]);
    assert!(!out.status.success(), "NTS 下选择 parallel 应该报错");
    let stderr = String::from_utf8_lossy(&out.stderr);
    assert!(stderr.contains("error[parallel-zts]"), "{stderr}");
    assert!(stderr.contains("parallel"), "{stderr}");
    assert!(stderr.contains("zts"), "{stderr}");
    assert!(stderr.contains("nts"), "{stderr}");
    assert!(stderr.contains("--thread-safety zts"), "{stderr}");

    let out = plan_product(
        "php@8.5",
        &fixture.root,
        &["--thread-safety", "zts", "--component", "parallel"],
    );
    assert!(
        out.status.success(),
        "ZTS 下应该能求解 parallel：\n{}",
        String::from_utf8_lossy(&out.stderr)
    );
    let plan: Value = serde_json::from_slice(&out.stdout).unwrap();
    let constraints = plan["constraints"].as_array().unwrap();
    assert_eq!(constraints.len(), 1, "{constraints:?}");
    assert_eq!(constraints[0]["id"], "parallel-zts");
    assert_eq!(constraints[0]["unit"], "parent");
    assert_eq!(constraints[0]["thread_safety"], "nts");
    assert_eq!(constraints[0]["by"], "parallel");
    assert_eq!(constraints[0]["mode"], "shared");
    assert_eq!(strings(&constraints[0], "only"), ["zts"]);
    assert!(constraints[0].get("dep").is_none(), "{constraints:?}");
    assert!(constraints[0].get("variant").is_none(), "{constraints:?}");
    let product = plan["order"]
        .as_array()
        .unwrap()
        .iter()
        .find(|node| node["kind"] == "product")
        .unwrap();
    assert!(
        strings(product, "configure")
            .iter()
            .any(|arg| arg == "--enable-zts"),
        "{product:?}"
    );
    let parallel = node(&plan, "component:parallel");
    assert!(
        strings(parallel, "configure")
            .iter()
            .any(|arg| arg == "--enable-parallel"),
        "{parallel:?}"
    );

    let out = plan_product(
        "php-zts-embed@8.6",
        &fixture.root,
        &["--component", "parallel"],
    );
    assert!(
        out.status.success(),
        "php-zts-embed 默认 ZTS，应该能求解 parallel：\n{}",
        String::from_utf8_lossy(&out.stderr)
    );
    let plan: Value = serde_json::from_slice(&out.stdout).unwrap();
    let product = plan["order"]
        .as_array()
        .unwrap()
        .iter()
        .find(|node| node["kind"] == "product")
        .unwrap();
    assert!(
        strings(product, "configure")
            .iter()
            .any(|arg| arg == "--enable-zts"),
        "{product:?}"
    );
    assert_eq!(plan["constraints"][0]["thread_safety"], "nts");
}

#[test]
fn builtin_gmp_tidy_pgsql_readline_plan_for_every_series() {
    let fixture = Fixture::new("php-builtins");
    for series in ["7.4", "8.0", "8.1", "8.2", "8.3", "8.4", "8.5", "8.6"] {
        let product = format!("php@{series}");
        for (component, dep, flag) in [
            ("gmp", "dep:gmp", "--with-gmp="),
            ("tidy", "dep:tidy", "--with-tidy="),
            ("pgsql", "dep:libpq", "--with-pgsql="),
            ("pdo_pgsql", "dep:libpq", "--with-pdo-pgsql="),
            ("readline", "dep:editline", "--with-libedit"),
        ] {
            let out = plan_product(&product, &fixture.root, &["--component", component]);
            assert!(
                out.status.success(),
                "{product} 选择 {component} 失败：\n{}",
                String::from_utf8_lossy(&out.stderr)
            );
            let plan: Value = serde_json::from_slice(&out.stdout).unwrap();
            let ids: Vec<&str> = plan["order"]
                .as_array()
                .unwrap()
                .iter()
                .filter_map(|node| node["id"].as_str())
                .collect();
            assert!(
                ids.contains(&dep),
                "{product} {component} 缺少 {dep}：{ids:?}"
            );
            let component_node = node(&plan, &format!("component:{component}"));
            assert!(
                strings(component_node, "configure")
                    .iter()
                    .any(|arg| arg == flag || arg.starts_with(flag)),
                "{product} {component} 缺少 {flag}：{component_node:?}"
            );
        }
    }
}

#[test]
fn builtin_bz2_ldap_ftp_soap_snmp_xsl_plan_for_every_series() {
    let fixture = Fixture::new("php-builtins-2");
    for series in ["7.4", "8.0", "8.1", "8.2", "8.3", "8.4", "8.5", "8.6"] {
        let product = format!("php@{series}");
        for (component, dep, flag) in [
            ("bz2", Some("dep:bzip2"), "--with-bz2="),
            ("ldap", Some("dep:openldap"), "--with-ldap="),
            ("ftp", None, "--enable-ftp"),
            ("soap", None, "--enable-soap"),
            ("snmp", Some("dep:net-snmp"), "--with-snmp="),
            ("xsl", Some("dep:libxslt"), "--with-xsl"),
        ] {
            let mut args = vec!["--component", component];
            if component == "xsl" {
                args.extend(["--component", "dom"]);
            }
            let out = plan_product(&product, &fixture.root, &args);
            assert!(
                out.status.success(),
                "{product} 选择 {component} 失败：\n{}",
                String::from_utf8_lossy(&out.stderr)
            );
            let plan: Value = serde_json::from_slice(&out.stdout).unwrap();
            let ids: Vec<&str> = plan["order"]
                .as_array()
                .unwrap()
                .iter()
                .filter_map(|node| node["id"].as_str())
                .collect();
            if let Some(dep) = dep {
                assert!(
                    ids.contains(&dep),
                    "{product} {component} 缺少 {dep}：{ids:?}"
                );
            }
            let component_node = node(&plan, &format!("component:{component}"));
            assert!(
                strings(component_node, "configure")
                    .iter()
                    .any(|arg| arg == flag || arg.starts_with(flag)),
                "{product} {component} 缺少 {flag}：{component_node:?}"
            );
            if component == "xsl" {
                assert!(
                    ids.contains(&"component:dom"),
                    "{product} xsl 缺少 dom：{ids:?}"
                );
                let dom = node(&plan, "component:dom");
                assert!(
                    strings(dom, "configure")
                        .iter()
                        .any(|arg| arg == "--enable-dom"),
                    "{product} dom 缺少 --enable-dom：{dom:?}"
                );
            }
        }
    }
}

#[test]
fn builtin_xml_and_pie_zstd_brotli_plan_for_every_series() {
    let fixture = Fixture::new("php-builtins-xml-zstd-brotli");
    for series in ["7.4", "8.0", "8.1", "8.2", "8.3", "8.4", "8.5", "8.6"] {
        let product = format!("php@{series}");
        for (component, dep, flag) in [
            ("simplexml", "dep:libxml2", "--enable-simplexml"),
            ("xml", "dep:libxml2", "--enable-xml"),
            ("xmlreader", "dep:libxml2", "--enable-xmlreader"),
            ("xmlwriter", "dep:libxml2", "--enable-xmlwriter"),
            ("zstd", "dep:libzstd", "--enable-zstd"),
            ("brotli", "dep:libbrotli", "--enable-brotli"),
        ] {
            let out = plan_product(&product, &fixture.root, &["--component", component]);
            assert!(
                out.status.success(),
                "{product} 选择 {component} 失败：\n{}",
                String::from_utf8_lossy(&out.stderr)
            );
            let plan: Value = serde_json::from_slice(&out.stdout).unwrap();
            let ids: Vec<&str> = plan["order"]
                .as_array()
                .unwrap()
                .iter()
                .filter_map(|node| node["id"].as_str())
                .collect();
            assert!(
                ids.contains(&dep),
                "{product} {component} 缺少 {dep}：{ids:?}"
            );
            let component_node = node(&plan, &format!("component:{component}"));
            assert!(
                strings(component_node, "configure")
                    .iter()
                    .any(|arg| arg == flag || arg.starts_with(flag)),
                "{product} {component} 缺少 {flag}：{component_node:?}"
            );
            if component == "zstd" {
                assert!(
                    strings(component_node, "configure")
                        .iter()
                        .any(|arg| arg == "--with-libzstd"),
                    "{product} zstd 缺少 --with-libzstd：{component_node:?}"
                );
            }
            if component == "brotli" {
                assert!(
                    strings(component_node, "configure")
                        .iter()
                        .any(|arg| arg == "--with-libbrotli"),
                    "{product} brotli 缺少 --with-libbrotli：{component_node:?}"
                );
            }
        }
    }
}

#[test]
fn ext_c1_plan_for_declared_series() {
    let fixture = Fixture::new("php-ext-c1");
    let components = [
        (
            "inotify",
            "--enable-inotify",
            vec!["7.4", "8.0", "8.1", "8.2", "8.3", "8.4", "8.5", "8.6"],
        ),
        (
            "dio",
            "--enable-dio",
            vec!["7.4", "8.0", "8.1", "8.2", "8.3", "8.4", "8.5", "8.6"],
        ),
        (
            "ev",
            "--enable-ev",
            vec!["7.4", "8.0", "8.1", "8.2", "8.3", "8.4", "8.5", "8.6"],
        ),
        (
            "excimer",
            "--enable-excimer",
            vec!["7.4", "8.0", "8.1", "8.2", "8.3", "8.4", "8.5", "8.6"],
        ),
        (
            "deepclone",
            "--enable-deepclone",
            vec!["8.2", "8.3", "8.4", "8.5", "8.6"],
        ),
        (
            "spx",
            "--enable-spx",
            vec!["7.4", "8.0", "8.1", "8.2", "8.3", "8.4", "8.5"],
        ),
        (
            "xhprof",
            "--enable-xhprof",
            vec!["7.4", "8.0", "8.1", "8.2", "8.3", "8.4", "8.5", "8.6"],
        ),
    ];
    for series in ["7.4", "8.0", "8.1", "8.2", "8.3", "8.4", "8.5", "8.6"] {
        let product = format!("php@{series}");
        for (component, flag, supported) in &components {
            if supported.contains(&series) {
                let out = plan_product(&product, &fixture.root, &["--component", component]);
                assert!(
                    out.status.success(),
                    "{product} 选择 {component} 失败：\n{}",
                    String::from_utf8_lossy(&out.stderr)
                );
                let plan: Value = serde_json::from_slice(&out.stdout).unwrap();
                let component_node = node(&plan, &format!("component:{component}"));
                assert!(
                    strings(component_node, "configure")
                        .iter()
                        .any(|arg| arg == flag || arg.starts_with(flag)),
                    "{product} {component} 缺少 {flag}：{component_node:?}"
                );
                if series == "7.4" && *component == "dio" {
                    assert_eq!(component_node["line"], "0.2");
                }
                if series == "7.4" && *component == "ev" {
                    assert_eq!(component_node["line"], "1.1");
                }
                if *component == "spx" {
                    let ids: Vec<&str> = plan["order"]
                        .as_array()
                        .unwrap()
                        .iter()
                        .filter_map(|node| node["id"].as_str())
                        .collect();
                    assert!(
                        ids.contains(&"dep:zlib"),
                        "{product} spx 缺少 zlib：{ids:?}"
                    );
                    assert!(
                        strings(component_node, "configure")
                            .iter()
                            .any(|arg| arg.starts_with("--with-zlib-dir=")),
                        "{product} spx 缺少 --with-zlib-dir：{component_node:?}"
                    );
                }
            } else {
                let out = plan_product(&product, &fixture.root, &["--component", component]);
                assert!(!out.status.success(), "{product} 不应接受 {component}");
            }
        }
    }
}

#[test]
fn parallel_thread_safety_constraint_is_validated() {
    let fixture = Fixture::new("parallel-validation");
    let path = fixture
        .root
        .join("packages/components/php/parallel/parallel.star");
    let text = fs::read_to_string(&path).unwrap();

    fs::write(
        &path,
        text.replace(
            r#"fact = {"unit": "parent", "thread_safety": "nts"}"#,
            r#"fact = {"unit": "parent", "dep": "openssl", "variant": "static", "thread_safety": "nts"}"#,
        ),
    )
    .unwrap();
    let out = plan_product(
        "php@8.5",
        &fixture.root,
        &["--thread-safety", "zts", "--component", "parallel"],
    );
    assert!(!out.status.success(), "混写两种 fact 应该报错");
    let stderr = String::from_utf8_lossy(&out.stderr);
    assert!(
        stderr.contains("不能同时写 thread_safety 和 dep/variant"),
        "{stderr}"
    );

    fs::write(
        &path,
        text.replace(r#""thread_safety": "nts""#, r#""thread_safety": "bogus""#),
    )
    .unwrap();
    let out = plan_product(
        "php@8.5",
        &fixture.root,
        &["--thread-safety", "zts", "--component", "parallel"],
    );
    assert!(!out.status.success(), "不支持的线程模型值应该报错");
    let stderr = String::from_utf8_lossy(&out.stderr);
    assert!(
        stderr.contains("不在产品 php 的 thread_safety.support 里"),
        "{stderr}"
    );
}

fn link_repo(root: &Path) {
    let repo = Path::new(env!("CARGO_MANIFEST_DIR"));
    std::os::unix::fs::symlink(repo.join("packages"), root.join("packages")).unwrap();
    std::os::unix::fs::symlink(repo.join("bundles"), root.join("bundles")).unwrap();
}

fn copy_dir(from: &Path, to: &Path) {
    fs::create_dir_all(to).unwrap();
    for entry in fs::read_dir(from).unwrap() {
        let entry = entry.unwrap();
        let target = to.join(entry.file_name());
        if entry.file_type().unwrap().is_dir() {
            copy_dir(&entry.path(), &target);
        } else {
            fs::copy(entry.path(), target).unwrap();
        }
    }
}

#[test]
fn php_default_bundles_declare_every_external_compat_line() {
    let repo = Path::new(env!("CARGO_MANIFEST_DIR"));
    let mut components: Vec<(String, toml::Value)> = Vec::new();
    for entry in fs::read_dir(repo.join("packages/components/php")).unwrap() {
        let path = entry.unwrap().path().join("package.toml");
        if !path.is_file() {
            continue;
        }
        let table: toml::Value = toml::from_str(&fs::read_to_string(&path).unwrap()).unwrap();
        let name = table["name"].as_str().unwrap().to_owned();
        components.push((name, table));
    }
    assert!(!components.is_empty());
    for series in ["7.4", "8.0", "8.1", "8.2", "8.3", "8.4", "8.5", "8.6"] {
        let bundle_path = repo.join(format!("bundles/product/php/php@{series}.toml"));
        let bundle: toml::Value =
            toml::from_str(&fs::read_to_string(&bundle_path).unwrap()).unwrap();
        let components_table = bundle.get("components").and_then(|value| value.as_table());
        for (name, package) in &components {
            let lines: Vec<String> = package
                .get("compat")
                .and_then(|compat| compat.as_table())
                .map(|compat| {
                    compat
                        .iter()
                        .filter(|(_, entry)| {
                            entry["series"].as_array().is_some_and(|items| {
                                items.iter().any(|s| s.as_str() == Some(series))
                            })
                        })
                        .map(|(line, _)| line.clone())
                        .collect()
                })
                .unwrap_or_default();
            if lines.is_empty() {
                assert!(
                    components_table.and_then(|table| table.get(name)).is_none(),
                    "php@{series} [components] 不应为不兼容的 {name} 写默认线"
                );
                continue;
            }
            let line = components_table
                .and_then(|table| table.get(name))
                .unwrap_or_else(|| {
                    panic!("php@{series} [components] 缺少 {name} 的默认线（可选：{lines:?}）")
                })
                .as_str()
                .unwrap_or_else(|| {
                    panic!("php@{series} 的 [components].{name} 默认线必须是字符串")
                });
            assert!(
                lines.iter().any(|item| item == line),
                "php@{series} 的 [components].{name}={line} 不在兼容线 {lines:?} 里"
            );
        }
    }
}

#[test]
fn opentelemetry_8_0_plan_and_7_4_rejected() {
    let fixture = Fixture::new("php-opentelemetry-80");
    let out = plan_product("php@8.0", &fixture.root, &["--component", "opentelemetry"]);
    assert!(
        out.status.success(),
        "php@8.0 应支持 opentelemetry（package.xml 最低 8.1，但 8.0 实测可用）：\n{}",
        String::from_utf8_lossy(&out.stderr)
    );
    let plan: Value = serde_json::from_slice(&out.stdout).unwrap();
    let component = node(&plan, "component:opentelemetry");
    assert!(
        strings(component, "configure")
            .iter()
            .any(|arg| arg == "--enable-opentelemetry"),
        "{component:?}"
    );
    let out = plan_product("php@7.4", &fixture.root, &["--component", "opentelemetry"]);
    assert!(!out.status.success(), "php@7.4 不应接受 opentelemetry");
}

#[test]
fn ext_g0_every_external_component_plans_both_modes() {
    let fixture = Fixture::new("php-ext-g0-modes");
    let component_dir = fixture.root.join("packages/components/php");
    let mut names = Vec::new();
    for entry in fs::read_dir(&component_dir).unwrap() {
        let path = entry.unwrap().path().join("package.toml");
        if !path.is_file() {
            continue;
        }
        let table: toml::Value = toml::from_str(&fs::read_to_string(&path).unwrap()).unwrap();
        let name = table["name"].as_str().unwrap().to_owned();
        let supports_85 = table
            .get("compat")
            .and_then(|compat| compat.as_table())
            .is_some_and(|compat| {
                compat.values().any(|entry| {
                    entry["series"]
                        .as_array()
                        .is_some_and(|items| items.iter().any(|s| s.as_str() == Some("8.5")))
                })
            });
        if supports_85 {
            names.push(name);
        }
    }
    names.sort();
    assert!(names.len() >= 29, "{names:?}");
    for name in &names {
        for mode in ["shared", "static"] {
            let mut args = vec!["--component".to_owned(), format!("{name}=mode:{mode}")];
            if name == "parallel" {
                args.extend(["--thread-safety".to_owned(), "zts".to_owned()]);
            }
            let refs: Vec<&str> = args.iter().map(String::as_str).collect();
            let out = plan_product("php@8.5", &fixture.root, &refs);
            assert!(
                out.status.success(),
                "php@8.5 {name}={mode} 应可求解：\n{}",
                String::from_utf8_lossy(&out.stderr)
            );
            let plan: Value = serde_json::from_slice(&out.stdout).unwrap();
            let component = node(&plan, &format!("component:{name}"));
            assert_eq!(component["mode"], mode, "{name}: {component:?}");
        }
    }
    // parallel 在 NTS 上两种模式都必须被约束拒绝。
    for mode in ["shared", "static"] {
        let spec = format!("parallel=mode:{mode}");
        let out = plan_product("php@8.5", &fixture.root, &["--component", &spec]);
        assert!(!out.status.success(), "php@8.5 NTS 应拒绝 {spec}");
    }
}

#[test]
fn swoole_recipe_is_selected_by_version_line() {
    let fixture = Fixture::new("swoole-per-line");

    // 8.5 默认线 6.2 加载 swoole-6.2.star。
    let plan = fixture.plan(&["--component", "swoole"]);
    let swoole = node(&plan, "component:swoole");
    assert_eq!(swoole["name"], "swoole");
    assert_eq!(swoole["line"], "6.2");
    assert_eq!(swoole["modules"], serde_json::json!(["swoole"]));
    assert_eq!(swoole["ini"], "27-swoole.ini");
    assert_eq!(swoole["source_path"], "");
    assert_eq!(
        swoole["artifacts"],
        serde_json::json!(["lib/php/extensions/*/swoole.so"])
    );
    let configure = strings(swoole, "configure");
    assert!(
        configure.iter().any(|arg| arg == "--enable-swoole"),
        "{configure:?}"
    );
    assert!(
        configure
            .iter()
            .any(|arg| arg.starts_with("--with-openssl-dir=")),
        "{configure:?}"
    );
    assert!(
        configure
            .iter()
            .any(|arg| arg.starts_with("--with-nghttp2-dir=")),
        "{configure:?}"
    );
    assert!(
        !configure.iter().any(|arg| arg == "--enable-openssl"),
        "{configure:?}"
    );

    // 8.5 显式 6.3 加载 swoole-6.3.star，configure 与 6.2 同属 6.x 分支。
    let plan = fixture.plan(&["--component", "swoole=version:6.3"]);
    let swoole = node(&plan, "component:swoole");
    assert_eq!(swoole["line"], "6.3");
    let configure = strings(swoole, "configure");
    assert!(
        configure.iter().any(|arg| arg == "--enable-swoole"),
        "{configure:?}"
    );
    assert!(
        configure
            .iter()
            .any(|arg| arg.starts_with("--with-openssl-dir=")),
        "{configure:?}"
    );

    // 8.2 的 5.1 与 4.8 分别加载各自的 Star：5.1 有外部 nghttp2，4.8 只有 --enable-openssl。
    let out = plan_product(
        "php@8.2",
        &fixture.root,
        &["--component", "swoole=version:5.1"],
    );
    assert!(
        out.status.success(),
        "{}",
        String::from_utf8_lossy(&out.stderr)
    );
    let plan: Value = serde_json::from_slice(&out.stdout).unwrap();
    let swoole = node(&plan, "component:swoole");
    assert_eq!(swoole["line"], "5.1");
    let configure = strings(swoole, "configure");
    assert!(
        configure.iter().any(|arg| arg == "--enable-openssl"),
        "{configure:?}"
    );
    assert!(
        configure
            .iter()
            .any(|arg| arg.starts_with("--with-nghttp2-dir=")),
        "{configure:?}"
    );
    assert!(
        swoole["needs"]
            .as_array()
            .unwrap()
            .iter()
            .any(|need| need == "dep:nghttp2")
    );

    let out = plan_product(
        "php@8.2",
        &fixture.root,
        &[
            "--component",
            "swoole=version:4.8",
            "--dep",
            "openssl=1.1.1",
        ],
    );
    assert!(
        out.status.success(),
        "{}",
        String::from_utf8_lossy(&out.stderr)
    );
    let plan: Value = serde_json::from_slice(&out.stdout).unwrap();
    let swoole = node(&plan, "component:swoole");
    assert_eq!(swoole["line"], "4.8");
    let configure = strings(swoole, "configure");
    assert_eq!(configure, ["--enable-openssl"]);
    assert!(
        !swoole["needs"]
            .as_array()
            .unwrap()
            .iter()
            .any(|need| need == "dep:nghttp2")
    );

    // 不兼容的线仍然在求解阶段拒绝；8.6 没有 swoole 组件。
    let out = plan_product(
        "php@8.5",
        &fixture.root,
        &["--component", "swoole=version:4.8"],
    );
    assert!(!out.status.success());
    let out = plan_product("php@8.6", &fixture.root, &["--component", "swoole"]);
    assert!(!out.status.success());
}

#[test]
fn swoole_63_features_select_dependencies_and_thread_requires_zts() {
    let fixture = Fixture::new("swoole-63-features");

    // 6.3 的 feature 各自引入对应依赖，configure 带上上游开关。
    let plan = fixture.plan(&[
        "--component",
        "swoole=version:6.3,feature:[nghttp2,sockets,mysqlnd,sqlite,pgsql,ssh2,ftp,brotli,zstd,iouring,uring-socket,coro-time]",
    ]);
    let swoole = node(&plan, "component:swoole");
    let configure = strings(swoole, "configure");
    for flag in [
        "--enable-sockets",
        "--enable-mysqlnd",
        "--enable-swoole-sqlite",
        "--enable-swoole-ftp",
        "--enable-brotli",
        "--enable-zstd",
        "--enable-iouring",
        "--enable-uring-socket",
        "--enable-swoole-coro-time",
    ] {
        assert!(
            configure.iter().any(|arg| arg == flag),
            "缺少 {flag}: {configure:?}"
        );
    }
    assert!(
        configure
            .iter()
            .any(|arg| arg.starts_with("--enable-swoole-pgsql=")),
        "{configure:?}"
    );
    assert!(
        configure
            .iter()
            .any(|arg| arg.starts_with("--with-swoole-ssh2=")),
        "{configure:?}"
    );
    assert!(
        configure
            .iter()
            .any(|arg| arg.starts_with("--with-nghttp2-dir=")),
        "{configure:?}"
    );
    for dep in [
        "dep:nghttp2",
        "dep:sqlite",
        "dep:libpq",
        "dep:libssh2",
        "dep:libbrotli",
        "dep:libzstd",
        "dep:liburing",
    ] {
        assert!(!nodes(&plan, dep).is_empty(), "选中 feature 后缺少 {dep}");
    }

    // 未选 nghttp2 feature 时不传 --with-nghttp2-dir，走 swoole 随包源码。
    let plan = fixture.plan(&["--component", "swoole=version:6.3"]);
    let configure = strings(node(&plan, "component:swoole"), "configure");
    assert!(
        !configure
            .iter()
            .any(|arg| arg.starts_with("--with-nghttp2-dir=")),
        "{configure:?}"
    );

    // thread 只允许 ZTS PHP：NTS 报错，zts 通过。
    let out = plan_product(
        "php@8.5",
        &fixture.root,
        &["--component", "swoole=version:6.3,feature:[thread]"],
    );
    assert!(!out.status.success());
    let err = String::from_utf8_lossy(&out.stderr);
    assert!(
        err.contains("thread_safety=zts") && err.contains("nts"),
        "{err}"
    );

    let plan = fixture.plan(&[
        "--thread-safety",
        "zts",
        "--component",
        "swoole=version:6.3,feature:[thread]",
    ]);
    let swoole = node(&plan, "component:swoole");
    assert!(
        strings(swoole, "configure")
            .iter()
            .any(|arg| arg == "--enable-swoole-thread"),
        "{:?}",
        strings(swoole, "configure")
    );
}

fn plan_series(fixture: &Fixture, product: &str, args: &[&str]) -> Value {
    let out = plan_product(product, &fixture.root, args);
    assert!(
        out.status.success(),
        "{product} {args:?} plan 失败:\n{}",
        String::from_utf8_lossy(&out.stderr)
    );
    serde_json::from_slice(&out.stdout).unwrap()
}

fn order_ids(plan: &Value) -> Vec<&str> {
    plan["order"]
        .as_array()
        .unwrap()
        .iter()
        .filter_map(|node| node["id"].as_str())
        .collect()
}

fn order_pos(plan: &Value, id: &str) -> usize {
    order_ids(plan)
        .iter()
        .position(|item| *item == id)
        .unwrap_or_else(|| panic!("order 里没有 {id}: {:?}", order_ids(plan)))
}

#[test]
fn component_dependencies_plan_xml_stack_for_every_series() {
    let fixture = Fixture::new("component-deps-xml");
    for series in ["7.4", "8.0", "8.1", "8.2", "8.3", "8.4", "8.5", "8.6"] {
        let product = format!("php@{series}");
        let plan = plan_series(
            &fixture,
            &product,
            &[
                "--disable-default-component",
                "libxml",
                "--component",
                "xml;dom;simplexml;xmlreader;xmlwriter;soap;xsl",
            ],
        );
        let ids = order_ids(&plan);
        assert!(ids.contains(&"component:libxml"), "{product}: {ids:?}");
        let libxml = order_pos(&plan, "component:libxml");
        for component in [
            "xml",
            "dom",
            "simplexml",
            "xmlreader",
            "xmlwriter",
            "soap",
            "xsl",
        ] {
            let id = format!("component:{component}");
            assert!(ids.contains(&id.as_str()), "{product} 缺少 {id}: {ids:?}");
            assert!(
                libxml < order_pos(&plan, &id),
                "{product} {component} 应在 libxml 之后: {ids:?}"
            );
        }
        assert!(
            order_pos(&plan, "component:dom") < order_pos(&plan, "component:xsl"),
            "{product} xsl 应在 dom 之后: {ids:?}"
        );
        let xsl_needs = strings(node(&plan, "component:xsl"), "needs");
        assert!(
            xsl_needs.iter().any(|need| need == "component:dom")
                && xsl_needs.iter().any(|need| need == "component:libxml"),
            "{product} xsl needs 应显示组件依赖: {xsl_needs:?}"
        );

        // xmlreader 不强制带入 dom。
        let plan = plan_series(
            &fixture,
            &product,
            &[
                "--disable-default-component",
                "libxml",
                "--component",
                "xmlreader",
            ],
        );
        let ids = order_ids(&plan);
        assert!(ids.contains(&"component:libxml"), "{product}: {ids:?}");
        assert!(
            !ids.contains(&"component:dom"),
            "{product} xmlreader 不应带入 dom: {ids:?}"
        );
    }
}

#[test]
fn component_dependencies_plan_pdo_drivers_for_every_series() {
    let fixture = Fixture::new("component-deps-pdo");
    for series in ["7.4", "8.0", "8.1", "8.2", "8.3", "8.4", "8.5", "8.6"] {
        let product = format!("php@{series}");
        let plan = plan_series(
            &fixture,
            &product,
            &[
                "--disable-default-component",
                "pdo,sqlite3",
                "--component",
                "pdo_pgsql",
            ],
        );
        let ids = order_ids(&plan);
        assert!(ids.contains(&"component:pdo"), "{product}: {ids:?}");
        let pdo = order_pos(&plan, "component:pdo");
        for driver in ["pdo_mysql", "pdo_pgsql", "pdo_sqlite"] {
            let id = format!("component:{driver}");
            assert!(ids.contains(&id.as_str()), "{product} 缺少 {id}: {ids:?}");
            assert!(
                pdo < order_pos(&plan, &id),
                "{product} {driver} 应在 pdo 之后: {ids:?}"
            );
        }
        let pgsql_needs = strings(node(&plan, "component:pdo_pgsql"), "needs");
        assert!(
            pgsql_needs.iter().any(|need| need == "component:pdo"),
            "{product} pdo_pgsql needs 应显示 component:pdo: {pgsql_needs:?}"
        );
        for absent in ["component:pgsql", "component:mysqlnd", "component:sqlite3"] {
            assert!(
                !ids.contains(&absent),
                "{product} 不应带入 {absent}: {ids:?}"
            );
        }
    }
}

#[test]
fn component_dependencies_feature_toggles_for_redis_and_memcached() {
    let fixture = Fixture::new("component-deps-redis-memcached");
    for series in ["7.4", "8.0", "8.1", "8.2", "8.3", "8.4", "8.5"] {
        let product = format!("php@{series}");
        // bundle 默认启用 session feature：带入 session 和参数。
        let plan = plan_series(
            &fixture,
            &product,
            &[
                "--disable-default-component",
                "session",
                "--component",
                "redis;memcached=feature:[-session]",
            ],
        );
        let ids = order_ids(&plan);
        assert!(ids.contains(&"component:session"), "{product}: {ids:?}");
        assert!(
            order_pos(&plan, "component:session") < order_pos(&plan, "component:redis"),
            "{product}: {ids:?}"
        );
        let redis_configure = strings(node(&plan, "component:redis"), "configure");
        assert!(
            redis_configure
                .iter()
                .any(|arg| arg == "--enable-redis-session"),
            "{product} redis 缺少 session 参数: {redis_configure:?}"
        );
        let memcached_configure = strings(node(&plan, "component:memcached"), "configure");
        assert!(
            !memcached_configure
                .iter()
                .any(|arg| arg == "--enable-memcached-session"),
            "{product} memcached 不应启用 session 参数: {memcached_configure:?}"
        );

        // 显式关闭 session feature 后不带入 session，也不追加参数。
        let plan = plan_series(
            &fixture,
            &product,
            &[
                "--disable-default-component",
                "session",
                "--component",
                "redis=feature:[-session];memcached=feature:[-session]",
            ],
        );
        let ids = order_ids(&plan);
        assert!(
            !ids.contains(&"component:session"),
            "{product} 关闭 session 后不应带入 session: {ids:?}"
        );
        for component in ["redis", "memcached"] {
            let configure = strings(node(&plan, &format!("component:{component}")), "configure");
            assert!(
                !configure.iter().any(|arg| arg.ends_with("-session")),
                "{product} {component} 关闭 session 后仍有参数: {configure:?}"
            );
        }
    }

    // igbinary / msgpack 仅在选中对应 feature 时带入组件并追加 configure。
    let plan = plan_series(
        &fixture,
        "php@8.5",
        &[
            "--disable-default-component",
            "session",
            "--component",
            "redis=feature:[session,igbinary,msgpack];memcached=feature:[igbinary,msgpack]",
        ],
    );
    let ids = order_ids(&plan);
    for component in ["session", "igbinary", "msgpack"] {
        let id = format!("component:{component}");
        assert!(ids.contains(&id.as_str()), "缺少 {id}: {ids:?}");
    }
    for component in ["redis", "memcached"] {
        let node = node(&plan, &format!("component:{component}"));
        let configure = strings(node, "configure");
        assert!(
            configure
                .iter()
                .any(|arg| arg == &format!("--enable-{component}-igbinary")),
            "{component} 缺少 igbinary 参数: {configure:?}"
        );
        assert!(
            configure
                .iter()
                .any(|arg| arg == &format!("--enable-{component}-msgpack")),
            "{component} 缺少 msgpack 参数: {configure:?}"
        );
    }

    let plan = plan_series(
        &fixture,
        "php@8.5",
        &[
            "--disable-default-component",
            "session",
            "--component",
            "redis=feature:[-session];memcached=feature:[-session]",
        ],
    );
    let ids = order_ids(&plan);
    assert!(!ids.contains(&"component:igbinary"), "{ids:?}");
    assert!(!ids.contains(&"component:msgpack"), "{ids:?}");
}

#[test]
fn component_dependencies_swoole_all_lines_and_63_features() {
    let fixture = Fixture::new("component-deps-swoole");
    for (series, line) in [
        ("7.4", "4.8"),
        ("8.0", "5.1"),
        ("8.1", "6.0"),
        ("8.4", "6.2"),
        ("8.2", "6.3"),
    ] {
        let product = format!("php@{series}");
        let spec = format!("swoole=version:{line}");
        let plan = plan_series(
            &fixture,
            &product,
            &[
                "--disable-default-component",
                "curl",
                "--component",
                &spec,
            ],
        );
        let ids = order_ids(&plan);
        assert!(ids.contains(&"component:curl"), "{product} {line}: {ids:?}");
        assert!(
            order_pos(&plan, "component:curl") < order_pos(&plan, "component:swoole"),
            "{product} {line}: {ids:?}"
        );
        let needs = strings(node(&plan, "component:swoole"), "needs");
        assert!(
            needs.iter().any(|need| need == "component:curl"),
            "{product} {line} swoole needs 应显示 component:curl: {needs:?}"
        );
    }

    let plan = plan_series(
        &fixture,
        "php@8.5",
        &[
            "--disable-default-component",
            "curl,sockets,pdo,pdo_mysql,pdo_sqlite,sqlite3",
            "--component",
            "swoole=version:6.3,feature:[sockets,mysqlnd,sqlite,pgsql]",
        ],
    );
    let ids = order_ids(&plan);
    let swoole = order_pos(&plan, "component:swoole");
    for component in ["curl", "sockets", "pdo"] {
        let id = format!("component:{component}");
        assert!(ids.contains(&id.as_str()), "缺少 {id}: {ids:?}");
        assert!(
            order_pos(&plan, &id) < swoole,
            "{id} 应在 swoole 之前: {ids:?}"
        );
    }
    assert!(
        !ids.contains(&"component:mysqlnd"),
        "mysqlnd 不是组件目标: {ids:?}"
    );
    assert!(
        !ids.contains(&"component:pgsql"),
        "pgsql 不是组件目标: {ids:?}"
    );
    let needs = strings(node(&plan, "component:swoole"), "needs");
    for component in ["curl", "sockets", "pdo"] {
        let expected = format!("component:{component}");
        assert!(
            needs.iter().any(|need| need == &expected),
            "swoole needs 应显示 {expected}: {needs:?}"
        );
    }
}

#[test]
fn component_dependencies_do_not_add_for_optional_or_c_library_integrations() {
    let fixture = Fixture::new("component-deps-reverse");
    for (component, absent) in [
        ("ssh2", vec!["component:openssl", "component:zlib"]),
        ("spx", vec!["component:zlib"]),
        ("xhprof", vec!["component:ctype"]),
    ] {
        let disabled = absent
            .iter()
            .map(|id| id.trim_start_matches("component:"))
            .collect::<Vec<_>>()
            .join(",");
        let plan = plan_series(
            &fixture,
            "php@8.5",
            &["--disable-default-component", &disabled, "--component", component],
        );
        let ids = order_ids(&plan);
        for id in absent {
            assert!(
                !ids.contains(&id),
                "{component} 不应带入 {id}: {ids:?}"
            );
        }
    }

    let plan = plan_series(&fixture, "php@8.5", &["--component", "redis"]);
    let ids = order_ids(&plan);
    assert!(!ids.contains(&"component:zstd"), "{ids:?}");
    assert!(!ids.contains(&"component:lz4"), "{ids:?}");
}

#[test]
fn component_dependency_forwarding_applies_features_and_configure_flags() {
    let fixture = Fixture::new("component-forwarding");
    let pdo = fixture.root.join("packages/product/php-8.5/ext/pdo.star");
    let text = fs::read_to_string(&pdo).unwrap();
    let text = text.replace(
        "        configure = [\"--enable-pdo\"],",
        r#"        features = {
            "extra": feature(configure = ["--with-pdo-extra"]),
            "other": feature(configure = ["--with-pdo-other"]),
        },
        configure = ["--enable-pdo"],"#,
    );
    fs::write(&pdo, text).unwrap();

    let swoole = fixture.root.join("packages/components/php/swoole/swoole-6.3.star");
    let text = fs::read_to_string(&swoole).unwrap();
    let text = text.replace(
        r#"        dep_configure = {"libcurl": ["--enable-swoole-curl"]},"#,
        r#"        dep_configure = {"libcurl": ["--enable-swoole-curl"]},
        component_configure = {"pdo": ["--enable-swoole-pdo"]},"#,
    );
    fs::write(&swoole, text).unwrap();

    let bundle = fixture.root.join("bundles/product/php/php@8.5.toml");
    let text = fs::read_to_string(&bundle).unwrap();
    let text = text.replace(
        "[default_components]",
        r#"[component_options.swoole."6.3"]
component_deps = { pdo = ["extra"] }

[default_components]"#,
    );
    fs::write(&bundle, text).unwrap();

    // bundle 默认转发 pdo[extra]；swoole feature 带入 pdo，固定 configure 参数生效。
    let plan = plan_series(
        &fixture,
        "php@8.5",
        &[
            "--disable-default-component",
            "pdo,pdo_mysql,pdo_sqlite,sqlite3",
            "--component",
            "swoole=version:6.3,feature:[sqlite]",
        ],
    );
    let pdo_node = node(&plan, "component:pdo");
    let pdo_configure = strings(pdo_node, "configure");
    assert!(
        pdo_configure.iter().any(|arg| arg == "--with-pdo-extra"),
        "{pdo_configure:?}"
    );
    assert!(
        !pdo_configure.iter().any(|arg| arg == "--with-pdo-other"),
        "{pdo_configure:?}"
    );
    let swoole_configure = strings(node(&plan, "component:swoole"), "configure");
    assert!(
        swoole_configure
            .iter()
            .any(|arg| arg == "--enable-swoole-pdo"),
        "{swoole_configure:?}"
    );

    // CLI component:pdo[other] 替换 bundle 默认转发，仍带固定参数。
    let plan = plan_series(
        &fixture,
        "php@8.5",
        &[
            "--disable-default-component",
            "pdo,pdo_mysql,pdo_sqlite,sqlite3",
            "--component",
            "swoole=version:6.3,feature:[sqlite],component:pdo[other]",
        ],
    );
    let pdo_configure = strings(node(&plan, "component:pdo"), "configure");
    assert!(
        pdo_configure.iter().any(|arg| arg == "--with-pdo-other"),
        "{pdo_configure:?}"
    );
    assert!(
        !pdo_configure.iter().any(|arg| arg == "--with-pdo-extra"),
        "{pdo_configure:?}"
    );

    // 依赖组件没有进入方案时，component:pdo 转发报错。
    let out = plan_product(
        "php@8.5",
        &fixture.root,
        &[
            "--disable-default-component",
            "pdo,pdo_mysql,pdo_sqlite,sqlite3",
            "--component",
            "swoole=version:6.3,component:pdo[extra]",
        ],
    );
    assert!(!out.status.success());
    let err = String::from_utf8_lossy(&out.stderr);
    assert!(err.contains("component:pdo") && err.contains("进入方案"), "{err}");

    // 目标组件没有 feature 时报错。
    let out = plan_product(
        "php@8.5",
        &fixture.root,
        &[
            "--disable-default-component",
            "pdo,pdo_mysql,pdo_sqlite,sqlite3",
            "--component",
            "swoole=version:6.3,feature:[sqlite],component:pdo[nope]",
        ],
    );
    assert!(!out.status.success());
    let err = String::from_utf8_lossy(&out.stderr);
    assert!(err.contains("nope"), "{err}");
}

#[test]
fn component_dependencies_plan_lz4() {
    let fixture = Fixture::new("component-deps-lz4");

    // lz4 0.8 支持 PHP 7.4～8.6；shared 与 --static 都使用树内 liblz4 1.10。
    for series in ["7.4", "8.0", "8.1", "8.2", "8.3", "8.4", "8.5", "8.6"] {
        let product = format!("php@{series}");
        for static_args in [&[][..], &["--static"][..]] {
            let mut args = vec![
                "--disable-default-component",
                "all",
                "--component",
                "lz4",
            ];
            args.extend_from_slice(static_args);
            let plan = plan_series(&fixture, &product, &args);
            let ids = order_ids(&plan);
            assert!(ids.contains(&"component:lz4"), "{product} {args:?}: {ids:?}");
            let dep_variant = if static_args.is_empty() {
                "shared"
            } else {
                "static"
            };
            assert!(
                nodes(&plan, "dep:liblz4")
                    .iter()
                    .any(|node| node["variant"] == dep_variant),
                "{product} {args:?} 缺少 dep:liblz4 {dep_variant}: {plan}"
            );

            let lz4 = node(&plan, "component:lz4");
            let needs = strings(lz4, "needs");
            assert!(
                needs.iter().any(|need| need == "dep:liblz4"),
                "{product} {args:?} lz4 needs 应包含 dep:liblz4: {needs:?}"
            );
            let configure = strings(lz4, "configure");
            for flag in ["--enable-lz4", "--with-lz4-includedir="] {
                assert!(
                    configure.iter().any(|arg| arg.starts_with(flag)),
                    "{product} {args:?} lz4 configure 缺少 {flag}: {configure:?}"
                );
            }
            let expected_mode = if static_args.is_empty() {
                "shared"
            } else {
                "static"
            };
            assert_eq!(lz4["mode"], expected_mode, "{product} {args:?}");
            if static_args.is_empty() {
                assert_eq!(lz4["ini"], "20-lz4.ini", "{product} {args:?}");
            } else {
                assert_eq!(lz4["strategy"], "fold", "{product} {args:?}");
            }
        }
    }
}

#[test]
fn component_dependencies_plan_http_raphf() {
    let fixture = Fixture::new("component-deps-http-raphf");

    // http 4.x 只支持 PHP 8.0+，每个系列 shared 与 static 都要自动带入 raphf。
    for series in ["8.0", "8.1", "8.2", "8.3", "8.4", "8.5", "8.6"] {
        let product = format!("php@{series}");
        for static_args in [&[][..], &["--static"][..]] {
            let mut args = vec![
                "--disable-default-component",
                "all",
                "--component",
                "http",
            ];
            args.extend_from_slice(static_args);
            let plan = plan_series(&fixture, &product, &args);
            let ids = order_ids(&plan);
            assert!(ids.contains(&"component:raphf"), "{product} {args:?}: {ids:?}");
            assert!(ids.contains(&"component:http"), "{product} {args:?}: {ids:?}");
            assert!(
                order_pos(&plan, "component:raphf") < order_pos(&plan, "component:http"),
                "{product} {args:?}: raphf 应在 http 前: {ids:?}"
            );
            for dep in ["dep:libcurl", "dep:zlib", "dep:libbrotli"] {
                assert!(ids.contains(&dep), "{product} {args:?} 缺少 {dep}: {ids:?}");
            }
            assert!(
                !ids.contains(&"component:curl"),
                "{product} {args:?} http 不应依赖 PHP curl 组件: {ids:?}"
            );

            let http = node(&plan, "component:http");
            let needs = strings(http, "needs");
            assert!(
                needs.iter().any(|need| need == "component:raphf"),
                "{product} {args:?} http needs 应为组件依赖: {needs:?}"
            );
            let configure = strings(http, "configure");
            for flag in [
                "--with-http",
                "--with-http-zlib-dir=",
                "--with-http-libbrotli-dir=",
                "--with-http-libcurl-dir=",
                "--without-http-libevent-dir",
            ] {
                assert!(
                    configure.iter().any(|arg| arg.starts_with(flag)),
                    "{product} {args:?} http configure 缺少 {flag}: {configure:?}"
                );
            }
            let raphf = node(&plan, "component:raphf");
            let expected_mode = if static_args.is_empty() {
                "shared"
            } else {
                "static"
            };
            assert_eq!(http["mode"], expected_mode, "{product} {args:?}");
            assert_eq!(raphf["mode"], expected_mode, "{product} {args:?}");
            if static_args.is_empty() {
                assert_eq!(http["ini"], "21-http.ini", "{product} {args:?}");
                assert_eq!(raphf["ini"], "20-raphf.ini", "{product} {args:?}");
            } else {
                assert_eq!(http["strategy"], "fold", "{product} {args:?}");
                assert_eq!(raphf["strategy"], "fold", "{product} {args:?}");
            }
        }
    }

    // raphf 7.4 可用，且不会反向带入 http；http 7.4 不支持。
    let plan = plan_series(
        &fixture,
        "php@7.4",
        &["--disable-default-component", "all", "--component", "raphf"],
    );
    let ids = order_ids(&plan);
    assert!(ids.contains(&"component:raphf"), "{ids:?}");
    assert!(!ids.contains(&"component:http"), "{ids:?}");
    let out = plan_product(
        "php@7.4",
        &fixture.root,
        &["--disable-default-component", "all", "--component", "http"],
    );
    assert!(!out.status.success(), "php@7.4 不应接受 http");
}
