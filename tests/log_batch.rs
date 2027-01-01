//! `--log-batch`：一次运行的 console 输出和全部构建日志写进同一个批次目录，
//! `batch.json` 记录起止和退出码。

use std::fs;
use std::os::unix::fs::PermissionsExt;
use std::path::{Path, PathBuf};
use std::process::{Command, Output};

use serde_json::Value;

fn repo() -> PathBuf {
    PathBuf::from(env!("CARGO_MANIFEST_DIR"))
}

fn write(root: &Path, rel: &str, content: &str) {
    let path = root.join(rel);
    fs::create_dir_all(path.parent().unwrap()).unwrap();
    fs::write(path, content).unwrap();
}

/// 假编译器：`--version` / `-dumpmachine` 之外只认 `-o`，碰一下产物就退出。
fn fake_compiler(path: &Path) {
    let script = r#"#!/bin/sh
case "$1" in
  --version) echo "gcc (GCC) 15.3.1"; exit 0 ;;
  -dumpmachine) echo "x86_64-test-linux-gnu"; exit 0 ;;
esac
out=""
while [ "$#" -gt 0 ]; do
  if [ "$1" = "-o" ]; then shift; out="$1"; fi
  shift
done
[ -n "$out" ] && : > "$out"
exit 0
"#;
    fs::write(path, script).unwrap();
    fs::set_permissions(path, fs::Permissions::from_mode(0o755)).unwrap();
}

struct Fixture {
    root: PathBuf,
    logs: PathBuf,
}

impl Drop for Fixture {
    fn drop(&mut self) {
        let _ = fs::remove_dir_all(&self.root);
        let _ = fs::remove_dir_all(&self.logs);
    }
}

/// 最小可离线安装的产品 `demo@1.0`，构建步骤只有一条 `echo step-output`。
fn fixture(name: &str) -> Fixture {
    let tag = format!("phprt-log-batch-{name}-{}", std::process::id());
    let root = std::env::temp_dir().join(&tag);
    let logs = std::env::temp_dir().join(format!("{tag}-logs"));
    let _ = fs::remove_dir_all(&root);
    let _ = fs::remove_dir_all(&logs);
    fs::create_dir_all(root.join("packages")).unwrap();
    for file in [
        "defs.star",
        "toolchain.toml",
        "buildflow.toml",
        "images.toml",
    ] {
        fs::copy(
            repo().join("packages").join(file),
            root.join("packages").join(file),
        )
        .unwrap();
    }
    // 只测日志落点：安装期工具为空，不要求宿主有 patchelf。
    write(&root, "packages/install-tools.toml", "tools = []\n");
    write(
        &root,
        "bundles/platform/fedora43.toml",
        "name = \"fedora43\"\ndefault = true\n\n[toolchain.lto]\nenabled = false\n",
    );
    write(
        &root,
        "packages/product/demo-1-0/package.toml",
        "schema = 1\nkind = \"product\"\nname = \"demo\"\nseries = \"1.0\"\nversion = \"1.0.0\"\nrecipe = \"demo.star\"\n",
    );
    write(
        &root,
        "packages/product/demo-1-0/demo.star",
        r#"PROFILE = product_profile(
    tools = ["sh"],
    audit = "none",
    modes = {
        "shared": mode(strategy = "standalone", steps = ["true"], artifacts = ["lib/{name}.so"]),
    },
    defaults = {"bundled": "shared", "external": "shared"},
)
TARGET = product(
    toolchain = toolchain(gcc = [toolchain_range(min = "1")], gxx = [toolchain_range(min = "1")]),
    build = script(
        make = [
            "mkdir -p {prefix}/bin",
            "echo step-output",
            "touch {prefix}/bin/demo",
        ],
    ),
    artifacts = ["bin/demo"],
    profile = PROFILE,
    desc = "log batch fixture",
)
"#,
    );
    write(
        &root,
        "bundles/product/demo/demo@1.0.toml",
        "[product]\nproduct = \"demo\"\nseries = \"1.0\"\npackage_name = \"demo\"\ntag = \"default\"\n",
    );
    let bin = root.join("bin");
    fs::create_dir_all(&bin).unwrap();
    for name in ["gcc", "g++"] {
        fake_compiler(&bin.join(name));
    }
    Fixture { root, logs }
}

impl Fixture {
    fn run(&self, args: &[&str]) -> Output {
        let path = format!(
            "{}:{}",
            self.root.join("bin").display(),
            std::env::var("PATH").unwrap_or_default()
        );
        Command::new(env!("CARGO_BIN_EXE_phprt"))
            .arg("--root")
            .arg(&self.root)
            .args(args)
            .env("PATH", path)
            .env("PHPRT_LOG_ROOT", &self.logs)
            .output()
            .expect("启动 phprt")
    }

    /// 不设 PHPRT_LOG_ROOT，让 phprt 按 phprt.toml 的构建目录决定日志根。
    fn run_without_log_root(&self, args: &[&str]) -> Output {
        let path = format!(
            "{}:{}",
            self.root.join("bin").display(),
            std::env::var("PATH").unwrap_or_default()
        );
        Command::new(env!("CARGO_BIN_EXE_phprt"))
            .arg("--root")
            .arg(&self.root)
            .args(args)
            .env("PATH", path)
            .env_remove("PHPRT_LOG_ROOT")
            .output()
            .expect("启动 phprt")
    }

    fn read(&self, rel: &str) -> String {
        fs::read_to_string(self.logs.join(rel))
            .unwrap_or_else(|err| panic!("读 {} 失败: {err}", self.logs.join(rel).display()))
    }
}

#[test]
fn batch_collects_console_and_build_logs_in_one_directory() {
    let f = fixture("ok");
    let out = f.run(&[
        "install",
        "demo@1.0",
        "--offline",
        "--ui",
        "plain",
        "--no-lto",
        "--no-lto-build-environment",
        "--log-batch",
        "phptestredis",
    ]);
    assert!(
        out.status.success(),
        "phprt 失败：\n{}\n{}",
        String::from_utf8_lossy(&out.stdout),
        String::from_utf8_lossy(&out.stderr)
    );

    // console.log：tee 不影响调用方，原本的 stderr 照常拿得到。
    let console = f.read("phptestredis/console.log");
    assert!(console.contains("编译并安装"), "{console}");
    assert!(
        String::from_utf8_lossy(&out.stderr).contains("编译并安装"),
        "tee 后调用方拿不到 stderr"
    );

    // 构建日志进了批次目录，而不是 <build-dir>/logs/。
    let step = f.read("phptestredis/product-demo-1.0.0.log");
    assert!(step.contains("step-output"), "{step}");
    assert!(
        !f.root
            .join(".phprt/build/logs/product-demo-1.0.0.log")
            .exists()
    );

    let meta: Value = serde_json::from_str(&f.read("phptestredis/batch.json")).unwrap();
    assert_eq!(meta["status"], "ok");
    assert_eq!(meta["exit_code"], 0);
    assert!(
        meta["argv"]
            .as_array()
            .unwrap()
            .contains(&Value::from("--log-batch"))
    );
    assert!(meta["start"].is_u64());
    assert!(meta["end"].is_u64());
    assert_eq!(
        meta["dir"],
        fs::canonicalize(f.logs.join("phptestredis"))
            .unwrap()
            .display()
            .to_string()
    );
}

#[test]
fn failed_run_is_marked_failed_with_its_error_in_console() {
    let f = fixture("failed");
    let out = f.run(&["plan", "no-such-product@1.0", "--log-batch", "broken"]);
    assert!(!out.status.success());
    let console = f.read("broken/console.log");
    assert!(
        console.contains("error"),
        "错误信息没进 console.log：{console}"
    );
    let meta: Value = serde_json::from_str(&f.read("broken/batch.json")).unwrap();
    assert_eq!(meta["status"], "failed");
    assert_eq!(meta["exit_code"], 1);
}

#[test]
fn install_without_log_batch_uses_the_command_line_as_name() {
    let f = fixture("auto");
    let out = f.run(&[
        "install",
        "demo@1.0",
        "--offline",
        "--ui",
        "plain",
        "--no-lto",
        "--no-lto-build-environment",
    ]);
    assert!(
        out.status.success(),
        "{}",
        String::from_utf8_lossy(&out.stderr)
    );
    // 日志根目录下正好一个批次目录，名字是 <命令行哈希>-<时间>。
    let dirs: Vec<_> = fs::read_dir(&f.logs).unwrap().collect();
    assert_eq!(dirs.len(), 1);
    let dir = dirs.into_iter().next().unwrap().unwrap().path();
    let name = dir.file_name().unwrap().to_string_lossy().into_owned();
    let (hash, time) = name.split_once('-').unwrap();
    assert_eq!(hash.len(), 8, "{name}");
    assert!(hash.chars().all(|c| c.is_ascii_hexdigit()), "{name}");
    assert_eq!(time.len(), 15, "{name}");
    let meta: Value =
        serde_json::from_str(&fs::read_to_string(dir.join("batch.json")).unwrap()).unwrap();
    assert!(
        meta["name"].as_str().unwrap().contains("install demo@1.0"),
        "{meta}"
    );
    assert_eq!(meta["status"], "ok");
    assert!(dir.join("console.log").is_file());
    assert!(dir.join("product-demo-1.0.0.log").is_file());
}

#[test]
fn default_log_root_is_build_dir_logs_from_phprt_toml() {
    let f = fixture("toml-build");
    write(&f.root, "phprt.toml", "local_build_dir = \"build-out\"\n");
    let out = f.run_without_log_root(&[
        "install",
        "demo@1.0",
        "--offline",
        "--ui",
        "plain",
        "--no-lto",
        "--no-lto-build-environment",
    ]);
    assert!(
        out.status.success(),
        "{}",
        String::from_utf8_lossy(&out.stderr)
    );
    let logs = f.root.join("build-out/logs");
    let dirs: Vec<_> = fs::read_dir(&logs).unwrap().collect();
    assert_eq!(dirs.len(), 1, "{}", logs.display());
    let dir = dirs.into_iter().next().unwrap().unwrap().path();
    assert!(dir.join("console.log").is_file());
    assert!(dir.join("product-demo-1.0.0.log").is_file());
    assert!(!f.logs.exists(), "PHPRT_LOG_ROOT 没设时不该写默认全局目录");
}

#[test]
fn without_log_batch_plan_opens_no_batch() {
    let f = fixture("plain");
    let out = f.run(&["plan", "demo@1.0"]);
    assert!(
        out.status.success(),
        "{}",
        String::from_utf8_lossy(&out.stderr)
    );
    assert!(!f.logs.exists(), "plan 不产生构建日志，不该开批次");
}

#[test]
fn batch_name_must_be_a_directory_name() {
    let f = fixture("bad-name");
    let out = f.run(&["plan", "demo@1.0", "--log-batch", "a/b"]);
    assert!(!out.status.success());
    let stderr = String::from_utf8_lossy(&out.stderr);
    assert!(stderr.contains("--log-batch"), "{stderr}");
    assert!(!f.logs.join("a").exists(), "非法名字不该建目录");
}
