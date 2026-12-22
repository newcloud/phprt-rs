//! Strip 策略的端到端回归：Bundle 默认、CLI 覆盖、state 持久化、scheme 开关、
//! v12 旧 state、reinstall/reset 和 Strip 失败后的 marker / state 处理。
//!
//! 使用最小的 demo Product，构建步骤只把一个测试前编译好的 ELF 复制进安装树。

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

fn fixture(name: &str, product_bundle: &str) -> PathBuf {
    let root =
        std::env::temp_dir().join(format!("phprt-strip-policy-{name}-{}", std::process::id()));
    let _ = fs::remove_dir_all(&root);
    fs::create_dir_all(root.join("packages")).unwrap();
    for file in ["defs.star", "toolchain.toml", "images.toml"] {
        fs::copy(
            repo().join("packages").join(file),
            root.join("packages").join(file),
        )
        .unwrap();
    }
    write(
        &root,
        "bundles/platform/fedora43.toml",
        r#"name = "fedora43"
default = true

[toolchain]
linker = "system"

[build_environment.strip]
enabled = true

[build_environment.strip.gnu]
executable_args = "--strip-debug"
shared_library_args = "--strip-unneeded"
static_library_args = "--strip-debug"
"#,
    );

    // 编译一个未 Strip 的 ELF 供 Product 构建步骤复制。
    let source = root.join("demo.c");
    let binary = root.join("demo.elf");
    fs::write(
        &source,
        "int main(void) { return 0; }\nconst char *demo_text = \"strip fixture\";\n",
    )
    .unwrap();
    assert!(
        Command::new("cc")
            .args(["-g", "-O0", "-o"])
            .arg(&binary)
            .arg(&source)
            .status()
            .unwrap()
            .success()
    );

    write(
        &root,
        "packages/product/demo-1-0/package.toml",
        "schema = 1\nkind = \"product\"\nname = \"demo\"\nid = \"demo-1.0\"\nseries = \"1.0\"\nversion = \"1.0.0\"\nrecipe = \"demo.star\"\n",
    );
    write(
        &root,
        "packages/product/demo-1-0/demo.star",
        &format!(
            r#"PROFILE = product_profile(
    tools = ["sh"],
    audit = "none",
    modes = {{
        "shared": mode(strategy = "standalone", steps = ["true"], artifacts = ["lib/{{name}}.so"]),
    }},
    defaults = {{"bundled": "shared", "external": "shared"}},
)
TARGET = product(
    build = script(
        make = ["mkdir -p {{prefix}}/bin && cp '{}' {{prefix}}/bin/demo && chmod +x {{prefix}}/bin/demo"],
    ),
    artifacts = ["bin/demo"],
    profile = PROFILE,
    desc = "demo strip fixture",
)
"#,
            binary.display()
        ),
    );
    write(
        &root,
        "bundles/product/demo/demo@1.0.toml",
        &format!(
            "[product]\nproduct = \"demo\"\nseries = \"1.0\"\npackage_name = \"demo-1.0\"\ntag = \"default\"\n\n{product_bundle}"
        ),
    );
    root
}

impl Drop for Fixture {
    fn drop(&mut self) {
        let _ = fs::remove_dir_all(&self.root);
    }
}

struct Fixture {
    root: PathBuf,
}

impl Fixture {
    fn new(name: &str, product_bundle: &str) -> Self {
        Self {
            root: fixture(name, product_bundle),
        }
    }

    fn run_with_path(&self, args: &[&str], path: Option<&str>) -> Output {
        let mut command = Command::new(env!("CARGO_BIN_EXE_phprt"));
        command.arg("--root").arg(&self.root).args(args);
        if let Some(path) = path {
            command.env("PATH", path);
        }
        command.output().expect("启动 phprt")
    }

    fn run(&self, args: &[&str]) -> Output {
        self.run_with_path(args, None)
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
        format!(
            "{}{}",
            String::from_utf8_lossy(&out.stdout),
            String::from_utf8_lossy(&out.stderr)
        )
    }

    fn fail(&self, args: &[&str]) -> String {
        let out = self.run(args);
        assert!(
            !out.status.success(),
            "phprt {} 应该失败：\n{}",
            args.join(" "),
            String::from_utf8_lossy(&out.stdout)
        );
        String::from_utf8_lossy(&out.stderr).into_owned()
    }

    fn install(&self, extra: &[&str]) -> String {
        let mut args = vec!["install", "demo@1.0", "--offline", "--ui", "plain"];
        args.extend_from_slice(extra);
        self.ok(&args)
    }

    fn state(&self) -> Value {
        let text = fs::read_to_string(self.root.join(".phprt/demo-1.0/state.json")).unwrap();
        serde_json::from_str(&text).unwrap()
    }

    fn write_state(&self, state: &Value) {
        write(
            &self.root,
            ".phprt/demo-1.0/state.json",
            &serde_json::to_string_pretty(state).unwrap(),
        );
    }

    fn marker(&self) -> PathBuf {
        self.root.join(".phprt/demo-1.0.0/.phprt-installed")
    }

    fn built_binary(&self) -> PathBuf {
        self.root.join(".phprt/demo-1.0.0/bin/demo")
    }
}

#[test]
fn strip_policy_is_persisted_overridden_exported_and_reset() {
    let f = Fixture::new(
        "state",
        r#"# 覆盖 Product 的 enabled，gnu 参数继续继承 Platform 默认值
[product_build.strip]
enabled = false
"#,
    );

    f.install(&[]);
    let state = f.state();
    assert_eq!(state["version"], 13);
    assert_eq!(state["strip"]["product"]["enabled"], false);
    assert_eq!(state["strip"]["product"]["tool"], "gnu");
    assert_eq!(
        state["strip"]["product"]["gnu"]["executable_args"],
        "--strip-debug"
    );
    assert_eq!(
        state["strip"]["product"]["gnu"]["shared_library_args"],
        "--strip-unneeded"
    );
    assert_eq!(
        state["strip"]["product"]["gnu"]["static_library_args"],
        "--strip-debug"
    );
    assert_eq!(state["strip"]["build_environment"]["enabled"], true);
    assert!(
        f.marker().exists(),
        "Product Strip 关闭时仍应正常写入完成标记"
    );

    let scheme = f.ok(&["scheme", "demo@1.0"]);
    assert!(scheme.contains("--no-strip"), "{scheme}");
    assert!(scheme.contains("--strip-build-environment"), "{scheme}");
    let locked = f.ok(&["scheme", "demo@1.0", "--lock"]);
    assert!(locked.contains("--no-strip"), "{locked}");
    assert!(locked.contains("--strip-build-environment"), "{locked}");

    // CLI 只覆盖对应范围的 enabled，参数和其他范围不变。
    f.install(&["--strip"]);
    let state = f.state();
    assert_eq!(state["strip"]["product"]["enabled"], true);
    assert!(
        fs::metadata(f.built_binary()).unwrap().len()
            < fs::metadata(f.root.join("demo.elf")).unwrap().len(),
        "启用 Product Strip 后最终产物应变小"
    );
    assert_eq!(
        state["strip"]["product"]["gnu"]["executable_args"],
        "--strip-debug"
    );
    assert_eq!(state["strip"]["build_environment"]["enabled"], true);
    let scheme = f.ok(&["scheme", "demo@1.0"]);
    assert!(scheme.contains("--strip "), "{scheme}");
    assert!(scheme.contains("--strip-build-environment"), "{scheme}");

    // 显式关闭 Build Environment Strip 不影响 Product。
    f.install(&["--no-strip-build-environment"]);
    let state = f.state();
    assert_eq!(state["strip"]["product"]["enabled"], true);
    assert_eq!(state["strip"]["build_environment"]["enabled"], false);
    let scheme = f.ok(&["scheme", "demo@1.0"]);
    assert!(scheme.contains("--strip "), "{scheme}");
    assert!(scheme.contains("--no-strip-build-environment"), "{scheme}");

    // --reinstall 保留旧策略，即使当前 Bundle 默认是开启的。
    f.install(&["--reinstall"]);
    let state = f.state();
    assert_eq!(state["strip"]["product"]["enabled"], true);
    assert_eq!(state["strip"]["build_environment"]["enabled"], false);

    // --reset 按当前 Bundle + CLI 重新解析（Product Bundle 仍显式关闭）。
    f.install(&["--reset"]);
    let state = f.state();
    assert_eq!(state["strip"]["product"]["enabled"], false);
    assert_eq!(state["strip"]["build_environment"]["enabled"], true);

    // v12 旧 state 缺少 strip：已安装实例按两个范围关闭导出。
    let mut old = state.clone();
    old["version"] = Value::from(12);
    old.as_object_mut().unwrap().remove("strip");
    f.write_state(&old);
    let scheme = f.ok(&["scheme", "demo@1.0"]);
    assert!(scheme.contains("--no-strip"), "{scheme}");
    assert!(scheme.contains("--no-strip-build-environment"), "{scheme}");

    // 旧 state 的 --reinstall 仍按关闭策略处理。
    f.install(&["--reinstall"]);
    let state = f.state();
    assert_eq!(state["strip"]["product"]["enabled"], false);
    assert_eq!(state["strip"]["build_environment"]["enabled"], false);

    // 显式 CLI 开关可以重新打开对应范围。
    f.install(&["--strip"]);
    assert_eq!(f.state()["strip"]["product"]["enabled"], true);

    // add / remove 不接受 Strip 参数；同一范围的冲突开关在 CLI 解析时报错。
    for args in [
        &["add", "demo@1.0", "plugin", "--strip"][..],
        &["remove", "demo@1.0", "plugin", "--strip"][..],
        &["install", "demo@1.0", "--strip", "--strip"][..],
    ] {
        let _ = f.fail(args);
    }
    let err = f.fail(&["install", "demo@1.0", "--strip", "--no-strip"]);
    assert!(
        err.contains("cannot be used with") || err.contains("不能同时"),
        "{err}"
    );
}

#[test]
fn failed_product_strip_invalidates_marker_and_keeps_old_state() {
    let f = Fixture::new("failure", "");
    // 先安装并关闭 Product Strip，留下一个完整的旧安装和旧策略。
    f.install(&["--no-strip"]);
    assert_eq!(f.state()["strip"]["product"]["enabled"], false);
    assert!(f.marker().exists());
    assert!(f.built_binary().exists());

    // 伪造一个能通过 GNU 版本识别、但实际执行必失败的 strip。
    let fake_bin = f.root.join("fake-bin");
    fs::create_dir_all(&fake_bin).unwrap();
    let fake_strip = fake_bin.join("strip");
    fs::write(
        &fake_strip,
        "#!/bin/sh\nif [ \"$1\" = \"--version\" ]; then\n  echo 'GNU strip (GNU Binutils) 2.43'\n  exit 0\nfi\necho 'fake strip failure' >&2\nexit 1\n",
    )
    .unwrap();
    fs::set_permissions(&fake_strip, fs::Permissions::from_mode(0o755)).unwrap();
    let path = format!(
        "{}:{}",
        fake_bin.display(),
        std::env::var("PATH").unwrap_or_default()
    );

    let out = f.run_with_path(
        &[
            "install",
            "demo@1.0",
            "--offline",
            "--ui",
            "plain",
            "--strip",
        ],
        Some(&path),
    );
    assert!(
        !out.status.success(),
        "fake strip 应导致安装失败：\n{}\n{}",
        String::from_utf8_lossy(&out.stdout),
        String::from_utf8_lossy(&out.stderr)
    );
    let stderr = String::from_utf8_lossy(&out.stderr);
    assert!(stderr.contains("fake strip failure"), "{stderr}");

    assert!(!f.marker().exists(), "Strip 失败后不能留下可用的完成标记");
    assert_eq!(
        f.state()["strip"]["product"]["enabled"],
        false,
        "失败的策略修改不能写回 state"
    );
}
