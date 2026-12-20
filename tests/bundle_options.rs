//! Bundle 统一选择范围 Options DSL 的端到端回归：作用域、跨层合并、Provider、
//! State 迁移、离选校验与多阶段求解。只跑 plan / audit / show / add，不下载不编译。

use std::fs;
use std::path::{Path, PathBuf};
use std::process::{Command, Output};

use serde_json::Value;

fn repo() -> PathBuf {
    PathBuf::from(env!("CARGO_MANIFEST_DIR"))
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

struct Fixture {
    root: PathBuf,
}

impl Fixture {
    fn new(name: &str) -> Self {
        let root = std::env::temp_dir().join(format!(
            "phprt-bundle-options-{name}-{}",
            std::process::id()
        ));
        let _ = fs::remove_dir_all(&root);
        fs::create_dir_all(&root).unwrap();
        std::os::unix::fs::symlink(repo().join("packages"), root.join("packages")).unwrap();
        copy_dir(&repo().join("bundles"), &root.join("bundles"));
        Self { root }
    }

    fn run(&self, args: &[&str]) -> Output {
        Command::new(env!("CARGO_BIN_EXE_phprt"))
            .arg("--root")
            .arg(&self.root)
            .args(args)
            .output()
            .unwrap()
    }

    fn ok(&self, args: &[&str]) -> String {
        let out = self.run(args);
        assert!(
            out.status.success(),
            "phprt {} 失败：\n{}\n{}",
            args.join(" "),
            String::from_utf8_lossy(&out.stdout),
            String::from_utf8_lossy(&out.stderr)
        );
        String::from_utf8_lossy(&out.stdout).into_owned()
    }

    fn fail(&self, args: &[&str]) -> String {
        let out = self.run(args);
        assert!(
            !out.status.success(),
            "phprt {} 本应失败：\n{}",
            args.join(" "),
            String::from_utf8_lossy(&out.stdout)
        );
        String::from_utf8_lossy(&out.stderr).into_owned()
    }

    fn plan_json(&self, target: &str, args: &[&str]) -> Value {
        let mut full = vec!["plan", target, "--json"];
        full.extend_from_slice(args);
        let out = self.run(&full);
        assert!(
            out.status.success(),
            "plan {target} 失败：\n{}",
            String::from_utf8_lossy(&out.stderr)
        );
        serde_json::from_slice(&out.stdout).unwrap()
    }

    fn text(&self, rel: &str) -> String {
        fs::read_to_string(self.root.join(rel)).unwrap()
    }

    fn write(&self, rel: &str, text: &str) {
        fs::write(self.root.join(rel), text).unwrap();
    }

    fn append(&self, rel: &str, extra: &str) {
        let mut text = self.text(rel);
        if !text.ends_with('\n') {
            text.push('\n');
        }
        text.push_str(extra);
        self.write(rel, &text);
    }

    /// 在 `[default_components]` 之前插入新表；该表必须是 Bundle 文件最后一个表。
    fn insert_before_defaults(&self, rel: &str, extra: &str) {
        let text = self.text(rel);
        let Some(pos) = text.find("[default_components]") else {
            self.append(rel, extra);
            return;
        };
        let mut out = text[..pos].trim_end().to_owned();
        out.push('\n');
        out.push_str(extra.trim());
        out.push_str("\n\n");
        out.push_str(&text[pos..]);
        self.write(rel, &out);
    }

    fn replace(&self, rel: &str, from: &str, to: &str) {
        let text = self.text(rel);
        assert!(text.contains(from), "{rel} 缺少片段 {from:?}");
        self.write(rel, &text.replace(from, to));
    }

    fn write_state(&self, dir: &str, state: Value) {
        let path = self.root.join(".phprt").join(dir);
        fs::create_dir_all(&path).unwrap();
        fs::write(
            path.join("state.json"),
            serde_json::to_string_pretty(&state).unwrap(),
        )
        .unwrap();
    }
}

impl Drop for Fixture {
    fn drop(&mut self) {
        let _ = fs::remove_dir_all(&self.root);
    }
}

fn node<'a>(plan: &'a Value, id: &str) -> &'a Value {
    plan["order"]
        .as_array()
        .unwrap()
        .iter()
        .find(|node| node["id"] == id)
        .unwrap_or_else(|| panic!("计划里没有 {id}"))
}

fn has_node(plan: &Value, id: &str) -> bool {
    plan["order"]
        .as_array()
        .unwrap()
        .iter()
        .any(|node| node["id"] == id)
}

fn feature_set(node: &Value) -> Vec<String> {
    node["features"]
        .as_array()
        .map(|items| {
            items
                .iter()
                .map(|item| item.as_str().unwrap().to_owned())
                .collect()
        })
        .unwrap_or_default()
}

fn configure(node: &Value) -> String {
    node["configure"]
        .as_array()
        .map(|items| {
            items
                .iter()
                .map(|item| item.as_str().unwrap())
                .collect::<Vec<_>>()
                .join(" ")
        })
        .unwrap_or_default()
}

#[test]
fn component_options_are_scoped_to_the_selected_component_line() {
    let f = Fixture::new("component-scope");
    f.insert_before_defaults(
        "bundles/product/php/php@8.4.toml",
        r#"
[component_options.swoole."6.3"]
features = ["pgsql"]

[component_options.swoole."6.0"]
features = ["iouring"]
"#,
    );

    // 默认 6.2：6.3 / 6.0 两个块都不生效，也不因为 6.0 的错误 feature 报错。
    let plan = f.plan_json("php@8.4", &["--component", "swoole"]);
    assert_eq!(node(&plan, "component:swoole")["line"], "6.2");
    assert!(!has_node(&plan, "dep:libpq"), "{plan}");
    assert!(!has_node(&plan, "dep:liburing"), "{plan}");

    // 6.3 命中自己的作用域：pgsql 引入 libpq 并打开 configure。
    let plan = f.plan_json("php@8.4", &["--component", "swoole=version:6.3"]);
    assert_eq!(node(&plan, "component:swoole")["line"], "6.3");
    assert!(has_node(&plan, "dep:libpq"), "{plan}");
    assert!(
        configure(node(&plan, "component:swoole")).contains("--enable-swoole-pgsql="),
        "{plan}"
    );

    // 6.0 命中自己的错误块：未知 feature 必须报错并列出可用项与来源。
    let err = f.fail(&["plan", "php@8.4", "--component", "swoole=version:6.0"]);
    assert!(err.contains("没有 feature iouring"), "{err}");
    assert!(err.contains("cares"), "{err}");
    assert!(err.contains("php@8.4.toml"), "{err}");
    assert!(err.contains("component_options.swoole"), "{err}");
}

#[test]
fn state_options_do_not_follow_a_component_line_switch() {
    let f = Fixture::new("state-line-switch");
    f.insert_before_defaults(
        "bundles/product/php/php@8.4.toml",
        r#"
[component_options.swoole."6.3"]
features = ["pgsql"]
"#,
    );
    // 旧 State 迁移成 6.3 作用域的 migrated 快照。
    f.write_state(
        "php-8.4",
        serde_json::json!({
            "version": 11,
            "active": true,
            "product": "php",
            "series": "8.4",
            "installed_version": "",
            "features": [],
            "components": {
                "swoole": {
                    "line": "6.3",
                    "version": "6.3.0",
                    "mode": "shared",
                    "installed": false,
                    "deps": {},
                    "features": ["pgsql"]
                }
            },
            "deps": {},
            "bindings": { "swoole": { "line": "6.3" } }
        }),
    );

    let show = f.ok(&["show", "php@8.4"]);
    assert!(show.contains("migrated"), "{show}");
    assert!(show.contains("swoole"), "{show}");

    let plan = f.plan_json("php@8.4", &[]);
    assert_eq!(node(&plan, "component:swoole")["line"], "6.3");
    assert!(has_node(&plan, "dep:libpq"), "{plan}");

    // 指定 6.0 后旧 6.3 作用域不继承，也不报错；6.0 没有 pgsql。
    let plan = f.plan_json("php@8.4", &["--component", "swoole=version:6.0"]);
    assert_eq!(node(&plan, "component:swoole")["line"], "6.0");
    assert!(!has_node(&plan, "dep:libpq"), "{plan}");
    assert!(
        !configure(node(&plan, "component:swoole")).contains("--enable-swoole-pgsql"),
        "{plan}"
    );

    // 成功同步后清理旧作用域快照。
    f.ok(&["add", "php@8.4", "swoole=version:6.0", "--no-refresh"]);
    let state: Value = serde_json::from_str(&f.text(".phprt/php-8.4/state.json")).unwrap();
    let swoole = &state["components"]["swoole"];
    assert_eq!(swoole["line"], "6.0");
    assert_eq!(swoole["scope"], "6.0");
    assert_eq!(swoole["features"], serde_json::json!([]));
    assert!(swoole.get("options_source").is_none(), "{state}");
}

#[test]
fn migrated_component_snapshot_beats_bundle_defaults_and_cli_overrides_it() {
    let f = Fixture::new("migrated-component");
    f.write_state(
        "php-8.5",
        serde_json::json!({
            "version": 11,
            "active": true,
            "product": "php",
            "series": "8.5",
            "installed_version": "8.5.13",
            "features": [],
            "components": {
                "gd": {
                    "line": "",
                    "version": "8.5.13",
                    "mode": "shared",
                    "installed": true,
                    "deps": {},
                    "features": ["jpeg"]
                }
            },
            "deps": {}
        }),
    );

    // 旧 State 只保留 jpeg，不被当前 Bundle 的 freetype/webp 默认值重新填充。
    let plan = f.plan_json("php@8.5", &["--component", "gd"]);
    let gd = configure(node(&plan, "component:gd"));
    assert!(gd.contains("--with-jpeg"), "{gd}");
    assert!(!gd.contains("--with-webp"), "{gd}");
    assert!(!gd.contains("--with-freetype"), "{gd}");

    // CLI 显式 feature 覆盖迁移快照。
    let plan = f.plan_json("php@8.5", &["--component", "gd=feature:[webp]"]);
    let gd = configure(node(&plan, "component:gd"));
    assert!(gd.contains("--with-webp"), "{gd}");
    assert!(!gd.contains("--with-jpeg"), "{gd}");

    // 显式空集合 `[]` 保留“关闭 Bundle 默认值”的语义。
    f.write_state(
        "php-8.5",
        serde_json::json!({
            "version": 12,
            "active": true,
            "product": "php",
            "series": "8.5",
            "installed_version": "8.5.13",
            "features": [],
            "components": {
                "gd": {
                    "line": "",
                    "version": "8.5.13",
                    "mode": "shared",
                    "installed": true,
                    "deps": {},
                    "features": ["[]"],
                    "scope": "8.5"
                }
            },
            "deps": {}
        }),
    );
    let plan = f.plan_json("php@8.5", &["--component", "gd"]);
    let gd = configure(node(&plan, "component:gd"));
    assert!(!gd.contains("--with-jpeg"), "{gd}");
    assert!(!gd.contains("--with-webp"), "{gd}");
    assert!(!gd.contains("--with-freetype"), "{gd}");
    let show = f.ok(&["show", "php@8.5"]);
    assert!(!show.contains("migrated"), "{show}");
}

#[test]
fn dep_options_match_provider_scope_and_follow_pin_same_line() {
    let f = Fixture::new("dep-provider");
    f.insert_before_defaults(
        "bundles/product/nginx/nginx@1.31.toml",
        r#"
[dep_options.zlib."1.3"]
variant = "static"
"#,
    );

    // 默认包 zlib@1.3 的块不套到 Provider zlib-ng-compat@2.3 上。
    let plan = f.plan_json("nginx@1.31", &[]);
    assert_eq!(node(&plan, "dep:zlib")["line"], "2.3");
    assert_eq!(node(&plan, "dep:zlib")["variant"], "shared");

    f.insert_before_defaults(
        "bundles/product/nginx/nginx@1.31.toml",
        r#"
[dep_options.zlib."zlib-ng-compat@2.3"]
variant = "static"
"#,
    );
    let plan = f.plan_json("nginx@1.31", &[]);
    assert_eq!(node(&plan, "dep:zlib")["variant"], "static");

    // 同一版本线增加 pin 不改变 Options 作用域。
    f.replace(
        "bundles/product/nginx/nginx@1.31.toml",
        "libxcrypt = \"4.5\"",
        "libxcrypt = { version = \"4.5\", pin = \"4.5.2\" }",
    );
    let plan = f.plan_json("nginx@1.31", &[]);
    assert_eq!(node(&plan, "dep:libxcrypt")["variant"], "static");
    assert_eq!(node(&plan, "dep:libxcrypt")["version"], "4.5.2");
}

#[test]
fn dep_options_merge_across_layers_and_target_overrides() {
    let f = Fixture::new("dep-merge");
    f.insert_before_defaults(
        "bundles/product/php/php@8.5.toml",
        r#"
[dep_options.libcurl."8.23"]
features = ["...", "-zlib", "brotli"]

[target.'cfg(target_os = "linux")'.dep_options.libcurl."libcurl@8.23"]
features = ["...", "-ssl"]
"#,
    );

    let plan = f.plan_json("php@8.5", &[]);
    let libcurl = node(&plan, "dep:libcurl");
    assert_eq!(
        feature_set(libcurl),
        ["brotli", "libidn2", "nghttp2"],
        "{libcurl}"
    );
    assert!(has_node(&plan, "dep:libbrotli"), "{plan}");

    // 非当前平台的 target 块不参与合并，也不报错；离选校验会检查它。
    f.insert_before_defaults(
        "bundles/product/php/php@8.5.toml",
        r#"
[target.'cfg(target_os = "macos")'.dep_options.libcurl."8.23"]
features = ["no-such-feature"]
"#,
    );
    f.plan_json("php@8.5", &[]);
}

#[test]
fn non_managed_source_skips_dep_options_capability_checks() {
    let f = Fixture::new("dep-source");
    f.insert_before_defaults(
        "bundles/product/greatsql/greatsql@8.4.toml",
        r#"
[dep_options.icu."73.2"]
features = ["no-such-feature"]
"#,
    );

    // bundled / system 不应用 dep_options，也不因缺少该能力报错。
    let system = f.plan_json("greatsql@8.4", &["--dep", "icu=source:system"]);
    assert!(!has_node(&system, "dep:icu"), "{system}");
    let bundled = f.plan_json("greatsql@8.4", &["--dep", "icu=source:bundled"]);
    assert!(!has_node(&bundled, "dep:icu"), "{bundled}");

    // managed 时块生效，未知 feature 名始终报错。
    let err = f.fail(&["plan", "greatsql@8.4", "--dep", "icu=source:managed"]);
    assert!(err.contains("no-such-feature"), "{err}");
    assert!(err.contains("dep_options.icu"), "{err}");
}

#[test]
fn in_tree_bundles_pass_offline_validation_and_audit_catches_bad_unused_blocks() {
    let f = Fixture::new("audit");
    // audit 会遍历全部 Platform / Product Bundle 的所有 Options 块并做离选校验。
    f.ok(&["audit", "nginx@1.29"]);

    // 未命中平台的条件块：普通 plan 忽略，但 audit 必须发现坏 feature 名。
    f.insert_before_defaults(
        "bundles/product/php/php@8.5.toml",
        r#"
[target.'cfg(target_os = "macos")'.component_options.swoole."6.3"]
features = ["no-such-feature"]
"#,
    );
    f.plan_json("nginx@1.29", &[]);
    let err = f.fail(&["audit", "nginx@1.29"]);
    assert!(err.contains("no-such-feature"), "{err}");
    assert!(err.contains("php@8.5.toml"), "{err}");
    assert!(err.contains("component_options.swoole"), "{err}");
}

#[test]
fn offline_validation_rejects_bad_unused_mode_variant_and_forwarding() {
    let f = Fixture::new("offline-bad");

    // 未选中的组件线 mode 不存在。
    f.insert_before_defaults(
        "bundles/product/php/php@8.5.toml",
        r#"
[component_options.swoole."6.3"]
mode = "bogus"
"#,
    );
    f.plan_json("php@8.5", &[]);
    let err = f.fail(&["audit", "nginx@1.29"]);
    assert!(err.contains("mode=bogus"), "{err}");
    assert!(err.contains("shared"), "{err}");
    assert!(err.contains("php@8.5.toml"), "{err}");

    // 修掉 mode，换成未选中线的错误转发 feature：目标槽可达但 feature 不存在。
    f.replace(
        "bundles/product/php/php@8.5.toml",
        "[component_options.swoole.\"6.3\"]\nmode = \"bogus\"",
        "[component_options.swoole.\"6.3\"]\ndeps = { libcurl = [\"no-such-feature\"] }",
    );
    let err = f.fail(&["audit", "nginx@1.29"]);
    assert!(err.contains("no-such-feature"), "{err}");
    assert!(err.contains("libcurl"), "{err}");
    assert!(err.contains("php@8.5.toml"), "{err}");

    // 修掉转发，换成错误 Provider 槽（zlib-ng-compat 不提供 jpeg 槽）。
    f.replace(
        "bundles/product/php/php@8.5.toml",
        "[component_options.swoole.\"6.3\"]\ndeps = { libcurl = [\"no-such-feature\"] }",
        "[dep_options.jpeg.\"zlib-ng-compat@2.3\"]\nfeatures = [\"native-instructions\"]",
    );
    let err = f.fail(&["plan", "php@8.5"]);
    assert!(err.contains("没有声明提供槽 jpeg"), "{err}");
    assert!(err.contains("zlib-ng-compat@2.3"), "{err}");
}

#[test]
fn legacy_target_dep_features_is_rejected_with_migration_hint() {
    let f = Fixture::new("legacy-target");
    f.insert_before_defaults(
        "bundles/product/nginx/nginx@1.29.toml",
        r#"
[target.'cfg(target_os = "linux")'.dep_features]
zlib = ["x"]
"#,
    );
    let err = f.fail(&["plan", "nginx@1.29"]);
    assert!(err.contains("dep_features"), "{err}");
    assert!(err.contains("dep_options"), "{err}");
}

#[test]
fn dep_options_feature_needs_expand_into_the_final_closure() {
    let f = Fixture::new("multi-stage");
    f.insert_before_defaults(
        "bundles/product/php/php@8.5.toml",
        r#"
[dep_options.libcurl."8.23"]
features = ["brotli"]
"#,
    );
    let plan = f.plan_json("php@8.5", &[]);
    let libcurl = node(&plan, "dep:libcurl");
    assert!(
        feature_set(libcurl).contains(&"brotli".to_owned()),
        "{libcurl}"
    );
    assert!(has_node(&plan, "dep:libbrotli"), "{plan}");
    assert!(
        configure(libcurl).contains("--with-brotli"),
        "{}",
        configure(libcurl)
    );
}

#[test]
fn migrated_snapshot_invalid_feature_reports_migrated_source() {
    let f = Fixture::new("migrated-invalid");
    f.write_state(
        "php-8.5",
        serde_json::json!({
            "version": 11,
            "active": true,
            "product": "php",
            "series": "8.5",
            "installed_version": "",
            "features": [],
            "components": {
                "gd": {
                    "line": "",
                    "version": "8.5.13",
                    "mode": "shared",
                    "installed": false,
                    "deps": {},
                    "features": ["no-such-feature"]
                }
            },
            "deps": {}
        }),
    );
    let err = f.fail(&["plan", "php@8.5", "--component", "gd"]);
    assert!(err.contains("migrated"), "{err}");
    assert!(err.contains("no-such-feature"), "{err}");
}

#[test]
fn offline_validation_rejects_variant_on_variantless_dependency() {
    let f = Fixture::new("offline-variant");
    f.insert_before_defaults(
        "bundles/product/php/php@8.5.toml",
        r#"
[dep_options.rapidjson."1.1"]
variant = "static"
"#,
    );
    // rapidjson 不在 PHP 默认闭包里，普通 plan 不报错；audit 必须发现。
    f.plan_json("php@8.5", &[]);
    let err = f.fail(&["audit", "nginx@1.29"]);
    assert!(err.contains("不区分变体"), "{err}");
    assert!(err.contains("rapidjson"), "{err}");
    assert!(err.contains("php@8.5.toml"), "{err}");
}

#[test]
fn dependency_cycle_introduced_by_forwarded_feature_reports_chain() {
    let root =
        std::env::temp_dir().join(format!("phprt-bundle-options-cycle-{}", std::process::id()));
    let _ = fs::remove_dir_all(&root);
    fs::create_dir_all(&root).unwrap();
    copy_dir(&repo().join("packages"), &root.join("packages"));
    copy_dir(&repo().join("bundles"), &root.join("bundles"));
    let recipe = root.join("packages/dep/libzip/libzip.star");
    let text = fs::read_to_string(&recipe).unwrap();
    fs::write(
        &recipe,
        text.replace(
            "            \"encryption\": feature(\n                needs = [\"openssl\"],",
            "            \"encryption\": feature(\n                needs = [\"openssl\", \"libzip\"],",
        ),
    )
    .unwrap();
    let out = Command::new(env!("CARGO_BIN_EXE_phprt"))
        .args(["plan", "php@8.5"])
        .arg("--root")
        .arg(&root)
        .output()
        .unwrap();
    assert!(!out.status.success());
    let err = String::from_utf8_lossy(&out.stderr);
    assert!(err.contains("依赖成环"), "{err}");
    assert!(err.contains("dep:libzip"), "{err}");
    assert!(err.contains("->"), "{err}");
    let _ = fs::remove_dir_all(&root);
}

#[test]
fn default_components_must_be_the_last_table() {
    let f = Fixture::new("default-last");
    f.append(
        "bundles/product/nginx/nginx@1.29.toml",
        r#"
[sapi]
default = ["cli"]
"#,
    );
    let err = f.fail(&["plan", "nginx@1.29"]);
    assert!(err.contains("[default_components]"), "{err}");
    assert!(err.contains("最后一个表"), "{err}");
}
