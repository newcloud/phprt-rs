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
        Self { root }
    }

    fn plan(&self, args: &[&str]) -> Value {
        let recipes = Path::new(env!("CARGO_MANIFEST_DIR")).join("recipes");
        let output = Command::new(env!("CARGO_BIN_EXE_phprt"))
            .args(["plan", "php@8.5", "--json"])
            .args(args)
            .arg("--root")
            .arg(&self.root)
            .arg("--recipes")
            .arg(&recipes)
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
    // 未安装树时 add 只记方案；bundle 的 [dep_features] 默认值（libzip 的
    // compression）也会给 order 带进 bzip2 / xz / zstd，变体计算必须用合并后的
    // feature 集合，否则会报“依赖 bzip2 不属于任何 link unit”。
    let fixture = Fixture::new("add-absent");
    let recipes = Path::new(env!("CARGO_MANIFEST_DIR")).join("recipes");
    let output = Command::new(env!("CARGO_BIN_EXE_phprt"))
        .args(["add", "php@8.5", "swoole=version:6.3"])
        .arg("--root")
        .arg(&fixture.root)
        .arg("--recipes")
        .arg(&recipes)
        .output()
        .unwrap();
    assert!(
        output.status.success(),
        "add 失败:\n{}",
        String::from_utf8_lossy(&output.stderr)
    );
}

#[test]
fn variantless_deps_are_planned_once_without_variant() {
    // lua-resty-core / lua-resty-lrucache 是纯 Lua 包：没有 .a / .so，
    // shared / static 都不声明。plan 要能成功，并且只出现一个不带变体的节点。
    let root = std::env::temp_dir().join(format!("phprt-variantless-plan-{}", std::process::id()));
    let _ = fs::remove_dir_all(&root);
    fs::create_dir_all(&root).unwrap();
    let recipes = Path::new(env!("CARGO_MANIFEST_DIR")).join("recipes");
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
        .arg("--recipes")
        .arg(&recipes)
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

/// 干净 root + 仓库 recipes 的 `plan --json`；`--component` 等参数原样透传。
fn plan_json(root: &Path, recipes: &Path, args: &[&str]) -> std::process::Output {
    Command::new(env!("CARGO_BIN_EXE_phprt"))
        .args(["plan", "nginx@1.30", "--json"])
        .args(args)
        .arg("--root")
        .arg(root)
        .arg("--recipes")
        .arg(recipes)
        .output()
        .unwrap()
}

#[test]
fn forbid_static_rejects_static_intent() {
    // lua-nginx-module 显式选了 dynamic：`--static` 违反 recipe 的约束，必须报错；
    // 不能把依赖悄悄改成 shared 继续构建。
    let root = std::env::temp_dir().join(format!("phprt-forbid-static-{}", std::process::id()));
    let _ = fs::remove_dir_all(&root);
    fs::create_dir_all(&root).unwrap();
    let recipes = Path::new(env!("CARGO_MANIFEST_DIR")).join("recipes");

    let output = plan_json(
        &root,
        &recipes,
        &["--static", "--component", "lua-nginx-module=mode:dynamic"],
    );
    assert!(
        !output.status.success(),
        "违反约束时必须报错，不能自动换变体"
    );
    let stderr = String::from_utf8_lossy(&output.stderr);
    assert!(stderr.contains("dep:pcre2 只支持 shared 变体"), "{stderr}");
    assert!(
        stderr.contains("lua-nginx-module 的 dynamic 约束"),
        "{stderr}"
    );
    assert!(stderr.contains("本次请求：static（主 unit）"), "{stderr}");
    // 组件还支持 static，报错里要给出这条出路。
    assert!(stderr.contains("mode:static"), "{stderr}");

    let _ = fs::remove_dir_all(&root);
}

#[test]
fn static_intent_folds_nginx_component_into_product() {
    // nginx 的 static mode 就是 `--add-module`；`--static` 直接选中它，
    // pcre2 照旧 static，不会触发 dynamic 约束。
    let root = std::env::temp_dir().join(format!("phprt-static-fold-{}", std::process::id()));
    let _ = fs::remove_dir_all(&root);
    fs::create_dir_all(&root).unwrap();
    let recipes = Path::new(env!("CARGO_MANIFEST_DIR")).join("recipes");

    let output = plan_json(
        &root,
        &recipes,
        &["--static", "--component", "lua-nginx-module"],
    );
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
fn forbid_static_is_satisfied_without_static_intent() {
    // 约束只否定 static：默认（shared）安装天然满足，pcre2 只有 shared 一份。
    let root = std::env::temp_dir().join(format!("phprt-forbid-shared-{}", std::process::id()));
    let _ = fs::remove_dir_all(&root);
    fs::create_dir_all(&root).unwrap();
    let recipes = Path::new(env!("CARGO_MANIFEST_DIR")).join("recipes");

    let output = plan_json(&root, &recipes, &["--component", "lua-nginx-module"]);
    assert!(
        output.status.success(),
        "plan 失败:\n{}",
        String::from_utf8_lossy(&output.stderr)
    );
    let plan: Value = serde_json::from_slice(&output.stdout).unwrap();

    let constraints = plan["constraints"].as_array().unwrap();
    assert_eq!(constraints.len(), 1, "{constraints:?}");
    assert_eq!(constraints[0]["dep"], "pcre2");
    assert_eq!(strings(&constraints[0], "only"), ["shared"]);

    let pcre2 = nodes(&plan, "dep:pcre2");
    assert_eq!(pcre2.len(), 1, "{pcre2:?}");
    assert_eq!(pcre2[0]["variant"], "shared");

    let _ = fs::remove_dir_all(&root);
}

#[test]
fn forbid_static_only_applies_to_the_declaring_mode() {
    // 约束只挂在 dynamic 上；static（编进本体）时 pcre2 仍按 --static 静态构建。
    let root =
        std::env::temp_dir().join(format!("phprt-forbid-static-mode-{}", std::process::id()));
    let _ = fs::remove_dir_all(&root);
    fs::create_dir_all(&root).unwrap();
    let recipes = Path::new(env!("CARGO_MANIFEST_DIR")).join("recipes");

    let output = plan_json(
        &root,
        &recipes,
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
fn forbid_static_requires_shared_variant() {
    // libxcrypt 只声明 static；禁止它 static 时必须报错，不能悄悄退回 static。
    let fixture = Fixture::new("forbid-no-shared");
    let recipes = fixture.root.join("recipes");
    copy_dir(
        &Path::new(env!("CARGO_MANIFEST_DIR")).join("recipes"),
        &recipes,
    );
    let component = recipes.join("components/nginx/lua-nginx-module.star");
    let text = fs::read_to_string(&component).unwrap();
    fs::write(
        &component,
        text.replace(
            r#"parent_forbid_static = {"dynamic": ["pcre2"]}"#,
            r#"parent_forbid_static = {"dynamic": ["libxcrypt"]}"#,
        ),
    )
    .unwrap();

    let output = plan_json(
        &fixture.root,
        &recipes,
        &["--static", "--component", "lua-nginx-module=mode:dynamic"],
    );
    assert!(!output.status.success(), "缺 shared 变体时应该报错");
    let stderr = String::from_utf8_lossy(&output.stderr);
    assert!(stderr.contains("只有 static 变体"), "{stderr}");
}

#[test]
fn forbid_static_mode_must_be_declared() {
    // mode 不在组件的 modes 里是声明错误，加载阶段就要报。
    let fixture = Fixture::new("forbid-bad-mode");
    let recipes = fixture.root.join("recipes");
    copy_dir(
        &Path::new(env!("CARGO_MANIFEST_DIR")).join("recipes"),
        &recipes,
    );
    let component = recipes.join("components/nginx/lua-nginx-module.star");
    let text = fs::read_to_string(&component).unwrap();
    fs::write(
        &component,
        text.replace(
            r#"parent_forbid_static = {"dynamic": ["pcre2"]}"#,
            r#"parent_forbid_static = {"shared": ["pcre2"]}"#,
        ),
    )
    .unwrap();

    let output = plan_json(
        &fixture.root,
        &recipes,
        &["--static", "--component", "lua-nginx-module"],
    );
    assert!(!output.status.success(), "未声明的 mode 应该报错");
    let stderr = String::from_utf8_lossy(&output.stderr);
    assert!(
        stderr.contains("parent_forbid_static 里的 mode shared"),
        "{stderr}"
    );
}

#[test]
fn dep_build_type_is_rejected() {
    let fixture = Fixture::new("rejected");
    let recipes = fixture.root.join("recipes");
    copy_dir(
        &Path::new(env!("CARGO_MANIFEST_DIR")).join("recipes"),
        &recipes,
    );
    let defaults = recipes.join("bundles/defaults.toml");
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
        .arg("--recipes")
        .arg(&recipes)
        .output()
        .unwrap();
    assert!(!output.status.success(), "dep_build_type 应该被拒绝");
    let stderr = String::from_utf8_lossy(&output.stderr);
    assert!(stderr.contains("dep_build_type"), "{stderr}");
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
