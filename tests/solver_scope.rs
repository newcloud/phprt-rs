//! 激活集合决定依赖线约束与加载期校验的端到端行为。
//!
//! 夹具复制一份 recipes，并删掉 8.5 的 `libcurl` 默认线，模拟“没有默认线的多线依赖”：
//! 未选中的 curl 不应该再为 libcurl 提供约束，也不应该因为自己的声明阻断方案。

use std::fs;
use std::path::{Path, PathBuf};
use std::process::{Command, Output};

struct Fixture {
    root: PathBuf,
}

impl Fixture {
    fn new(name: &str) -> Self {
        let root =
            std::env::temp_dir().join(format!("phprt-solver-scope-{name}-{}", std::process::id()));
        let _ = fs::remove_dir_all(&root);
        let repo = Path::new(env!("CARGO_MANIFEST_DIR"));
        copy_dir(&repo.join("packages"), &root.join("packages"));
        copy_dir(&repo.join("bundles"), &root.join("bundles"));
        Self { root }
    }

    /// 删掉 bundle `[deps]` 里的默认线，只影响本夹具。
    fn remove_dep_default(&self, dep: &str, line: &str) {
        let path = self.root.join("bundles/product/php/php@8.5.toml");
        let text = fs::read_to_string(&path).unwrap();
        let needle = format!("{dep} = \"{line}\"\n");
        assert!(text.contains(&needle), "php@8.5.toml 里没有 {needle:?}");
        fs::write(&path, text.replacen(&needle, "", 1)).unwrap();
    }

    fn plan(&self, args: &[&str]) -> Output {
        Command::new(env!("CARGO_BIN_EXE_phprt"))
            .arg("--root")
            .arg(&self.root)
            .arg("plan")
            .args(args)
            .output()
            .expect("启动 phprt plan")
    }
}

fn stderr(out: &Output) -> String {
    String::from_utf8_lossy(&out.stderr).into_owned()
}

fn assert_ok(out: &Output, what: &str) {
    assert!(
        out.status.success(),
        "{what} 应该成功：\n{}{}",
        String::from_utf8_lossy(&out.stdout),
        stderr(out)
    );
}

#[test]
fn inactive_component_does_not_constrain_or_block() {
    let f = Fixture::new("inactive");
    f.remove_dep_default("libcurl", "8.23");

    // curl 被禁用后，libcurl 没有消费者；未激活组件的 needs / preset 都不阻断。
    let out = f.plan(&["php@8.5", "--disable-default-component", "curl"]);
    assert_ok(&out, "禁用 curl 的 plan");
    assert!(
        !stderr(&out).contains("libcurl 自动使用唯一可用线"),
        "未激活组件不该再产生幽灵绑定提示：\n{}",
        stderr(&out)
    );
}

#[test]
fn active_component_auto_binds_the_only_allowed_line() {
    let f = Fixture::new("auto");
    f.remove_dep_default("libcurl", "8.23");

    // curl 选中后，它的 PRODUCT_DEP_LINES 把候选收敛到 8.23，唯一候选自动使用。
    let out = f.plan(&["php@8.5"]);
    assert_ok(&out, "默认方案 plan");
    assert!(
        stderr(&out).contains("libcurl 自动使用唯一可用线 8.23"),
        "应该自动绑定唯一候选：\n{}",
        stderr(&out)
    );
}

#[test]
fn activated_component_without_candidate_gets_dep_hint() {
    let f = Fixture::new("hint");
    f.remove_dep_default("libcurl", "8.23");

    // swoole 需要 libcurl，但不约束它的线；候选有两条，要求 --dep。
    let out = f.plan(&[
        "php@8.5",
        "--disable-default-component",
        "curl",
        "--component",
        "swoole",
    ]);
    assert!(!out.status.success(), "缺少 libcurl 绑定时应该失败");
    let err = stderr(&out);
    assert!(err.contains("--dep libcurl=<线>"), "{err}");
    assert!(err.contains("7.88, 8.23"), "{err}");
}

#[test]
fn active_component_constraint_still_rejects_other_lines() {
    let f = Fixture::new("pin");
    let out = f.plan(&["php@8.5", "--component", "curl", "--dep", "libcurl=7.88"]);
    assert!(!out.status.success(), "显式 pin 与其他线冲突时应该失败");
    assert!(
        stderr(&out).contains("libcurl 7.88 与当前产品/组件选择冲突"),
        "{}",
        stderr(&out)
    );
}

#[test]
fn disabled_defaults_accept_comma_list() {
    let f = Fixture::new("comma");
    let out = f.plan(&["php@8.5", "--disable-default-component", "curl,zlib"]);
    assert_ok(&out, "逗号分隔禁用两个默认组件");
}

#[test]
fn disabled_defaults_trim_spaces_around_comma() {
    let f = Fixture::new("comma-space");
    let out = f.plan(&["php@8.5", "--disable-default-component", "curl, zlib"]);
    assert_ok(&out, "逗号后的空格应该被忽略");
}

#[test]
fn disabled_defaults_reject_empty_segment() {
    let f = Fixture::new("comma-empty");
    let out = f.plan(&["php@8.5", "--disable-default-component", "curl,,zlib"]);
    assert!(!out.status.success(), "连续逗号应该失败");
    assert!(
        stderr(&out).contains("--disable-default-component curl,,zlib 里有空的片段"),
        "{}",
        stderr(&out)
    );
}

#[test]
fn disabled_defaults_reject_duplicate_name() {
    let f = Fixture::new("comma-dup");
    let out = f.plan(&["php@8.5", "--disable-default-component", "curl, curl"]);
    assert!(!out.status.success(), "重复名字应该失败");
    assert!(
        stderr(&out).contains("--disable-default-component 重复指定了 curl"),
        "{}",
        stderr(&out)
    );
}

#[test]
fn disabled_defaults_report_missing_name_alone() {
    let f = Fixture::new("comma-bad");
    let out = f.plan(&["php@8.5", "--disable-default-component", "curl, nope"]);
    assert!(!out.status.success(), "不存在的默认组件应该失败");
    assert!(
        stderr(&out).contains("--disable-default-component nope 不是 php@8.5 的默认组件"),
        "{}",
        stderr(&out)
    );
}

#[test]
fn disabled_all_with_components_plans_only_requested_and_dependencies() {
    let f = Fixture::new("all-components");
    let out = f.plan(&[
        "php@8.5",
        "--disable-default-component",
        "all",
        "--component",
        "curl,mysqli,pdo_mysql",
    ]);
    assert_ok(&out, "all + 组件列表");
    let text = String::from_utf8_lossy(&out.stdout);
    for expected in [
        "component:curl",
        "component:mysqli",
        "component:pdo_mysql",
        "component:pdo",
    ] {
        assert!(text.contains(expected), "缺少 {expected}：\n{text}");
    }
    for removed in ["component:openssl", "component:opcache", "component:libxml"] {
        assert!(!text.contains(removed), "不该还有 {removed}：\n{text}");
    }
}

#[test]
fn disabled_all_rejects_mixing_name_and_duplicate_all() {
    let f = Fixture::new("all-errors");
    let out = f.plan(&["php@8.5", "--disable-default-component", "all,curl"]);
    assert!(!out.status.success(), "all 和具名混用应该失败");
    assert!(
        stderr(&out).contains("--disable-default-component all 只能单独使用"),
        "{}",
        stderr(&out)
    );

    let out = f.plan(&[
        "php@8.5",
        "--disable-default-component",
        "all",
        "--disable-default-component",
        "all",
    ]);
    assert!(!out.status.success(), "重复 all 应该失败");
    assert!(
        stderr(&out).contains("--disable-default-component 重复指定了 all"),
        "{}",
        stderr(&out)
    );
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
