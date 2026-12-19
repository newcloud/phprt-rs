//! opcache 的默认组件和按系列区分的挂载方式。
//!
//! 7.4 ~ 8.4 只能 shared，8.5 起上游固定 static；这两个分支在 plan 里必须
//! 体现为不同的构建节点，不能只靠编译期碰运气。

use std::path::{Path, PathBuf};
use std::process::{Command, Output};
use std::sync::atomic::{AtomicUsize, Ordering};

static NEXT_ROOT: AtomicUsize = AtomicUsize::new(0);

fn repo() -> PathBuf {
    Path::new(env!("CARGO_MANIFEST_DIR")).to_path_buf()
}

fn root() -> PathBuf {
    let id = NEXT_ROOT.fetch_add(1, Ordering::Relaxed);
    let root = std::env::temp_dir().join(format!("phprt-opcache-{}-{id}", std::process::id()));
    let _ = std::fs::remove_dir_all(&root);
    std::fs::create_dir_all(&root).unwrap();
    std::os::unix::fs::symlink(repo().join("packages"), root.join("packages")).unwrap();
    std::os::unix::fs::symlink(repo().join("bundles"), root.join("bundles")).unwrap();
    root
}

fn plan(target: &str, extra: &[&str]) -> Output {
    let root = root();
    let mut command = Command::new(env!("CARGO_BIN_EXE_phprt"));
    command.arg("--root").arg(&root).arg("plan").arg(target);
    for arg in extra {
        command.arg(arg);
    }
    command.output().expect("启动 phprt plan")
}

fn stdout(output: &Output) -> String {
    String::from_utf8_lossy(&output.stdout).into_owned()
}

fn stderr(output: &Output) -> String {
    String::from_utf8_lossy(&output.stderr).into_owned()
}

#[test]
#[ignore = "slow: 覆盖 7.4–8.4 的全部系列；完整验收用 cargo test -- --include-ignored"]
fn legacy_series_plan_opcache_as_shared() {
    for series in ["7.4", "8.0", "8.1", "8.2", "8.3", "8.4"] {
        let target = format!("php@{series}");
        let output = plan(&target, &[]);
        assert!(
            output.status.success(),
            "{target} plan 失败：{}",
            stderr(&output)
        );
        let text = stdout(&output);
        assert!(
            text.lines()
                .any(|line| line.contains("component:opcache") && line.contains("bundled shared")),
            "{target} 没有 shared opcache 节点：\n{text}"
        );
        assert!(
            text.contains("--disable-opcache"),
            "{target} 的产品 configure 没有 --disable-opcache"
        );
        assert!(
            text.contains("--enable-opcache"),
            "{target} 的 opcache standalone configure 没有 --enable-opcache"
        );
    }
}

#[test]
fn new_series_plan_opcache_as_static() {
    for series in ["8.5", "8.6"] {
        let target = format!("php@{series}");
        let output = plan(&target, &[]);
        assert!(
            output.status.success(),
            "{target} plan 失败：{}",
            stderr(&output)
        );
        let text = stdout(&output);
        assert!(
            text.lines()
                .any(|line| line.contains("component:opcache") && line.contains("bundled static")),
            "{target} 没有 static opcache 节点：\n{text}"
        );
        assert!(
            !text.contains("--disable-opcache"),
            "{target} 不应生成 --disable-opcache"
        );
        assert!(
            !text.contains("--enable-opcache"),
            "{target} 不应生成 --enable-opcache"
        );
    }
}

#[test]
fn disabling_the_default_component_removes_opcache() {
    let output = plan("php@8.4", &["--disable-default-component", "opcache"]);
    assert!(output.status.success(), "{}", stderr(&output));
    let text = stdout(&output);
    assert!(
        !text.lines().any(|line| line.contains("component:opcache")),
        "禁用后仍有 opcache 节点：\n{text}"
    );
    assert!(
        text.contains("--disable-opcache"),
        "禁用后产品仍应带 --disable-opcache"
    );
}

#[test]
fn opcache_rejects_modes_outside_the_series_contract() {
    let output = plan("php@8.4", &["--component", "opcache=mode:static"]);
    assert!(!output.status.success(), "8.4 不应接受 static");
    assert!(
        stderr(&output).contains("契约不支持 mode:static"),
        "{}",
        stderr(&output)
    );

    let output = plan("php@8.5", &["--component", "opcache=mode:shared"]);
    assert!(!output.status.success(), "8.5 不应接受 shared");
    assert!(
        stderr(&output).contains("契约不支持 mode:shared"),
        "{}",
        stderr(&output)
    );
}
