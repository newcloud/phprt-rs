//! LTO 开关端到端回归：Bundle 默认、CLI 覆盖、state/scheme、PHP 拒绝声明与来源。

use std::fs;
use std::path::{Path, PathBuf};
use std::process::Command;

use serde_json::Value;

fn repo() -> PathBuf {
    PathBuf::from(env!("CARGO_MANIFEST_DIR"))
}

fn write(root: &Path, rel: &str, content: &str) {
    let path = root.join(rel);
    fs::create_dir_all(path.parent().unwrap()).unwrap();
    fs::write(path, content).unwrap();
}

fn fixture(
    name: &str,
    platform_lto: bool,
    product_bundle: &str,
    product_lto_false: bool,
) -> Fixture {
    let root = std::env::temp_dir().join(format!("phprt-lto-policy-{name}-{}", std::process::id()));
    let _ = fs::remove_dir_all(&root);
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
    // 这些用例只测编译器 / LTO，不测 rpath：安装期工具为空，不要求宿主有 patchelf。
    write(&root, "packages/install-tools.toml", "tools = []\n");
    write(
        &root,
        "bundles/platform/fedora43.toml",
        &format!(
            "name = \"fedora43\"\ndefault = true\n\n[toolchain]\n\n[toolchain.lto]\nenabled = {platform_lto}\n"
        ),
    );
    write(
        &root,
        "packages/product/demo-1-0/package.toml",
        "schema = 1\nkind = \"product\"\nname = \"demo\"\nseries = \"1.0\"\nversion = \"1.0.0\"\nrecipe = \"demo.star\"\n",
    );
    write(&root, "main.c", "int main(void){return 0;}\n");
    let source = root.join("main.c");
    let product_lto = if product_lto_false {
        "    lto = \"off\",\n"
    } else {
        ""
    };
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
    toolchain = toolchain(gcc = [toolchain_range(min = "1")], gxx = [toolchain_range(min = "1")]),
{product_lto}    build = script(
        make = [
            "cp '{}' main.c",
            "mkdir -p {{prefix}}/bin",
            "printf '%s' \"$CFLAGS\" > {{prefix}}/lto_flags",
            "gcc $CFLAGS -o {{prefix}}/bin/demo main.c",
        ],
    ),
    artifacts = ["bin/demo"],
    profile = PROFILE,
    desc = "demo lto fixture",
)
"#,
            source.display()
        ),
    );
    // 这里看 $CFLAGS 里的 LTO 注入，测的是环境变量路径；wrapper 路径见 tests/ccwrap_policy.rs。
    write(
        &root,
        "bundles/product/demo/demo@1.0.toml",
        &format!(
            "[product]\nproduct = \"demo\"\nseries = \"1.0\"\npackage_name = \"demo\"\ntag = \"default\"\n\n[product_build.ccwrap]\nenabled = false\n\n{product_bundle}"
        ),
    );
    Fixture { root }
}

struct Fixture {
    root: PathBuf,
}

impl Drop for Fixture {
    fn drop(&mut self) {
        let _ = fs::remove_dir_all(&self.root);
    }
}

impl Fixture {
    fn run(&self, args: &[&str]) -> std::process::Output {
        self.run_env(args, &[])
    }

    fn run_env(&self, args: &[&str], envs: &[(&str, &str)]) -> std::process::Output {
        let mut command = Command::new(env!("CARGO_BIN_EXE_phprt"));
        command.arg("--root").arg(&self.root).args(args);
        for (key, value) in envs {
            command.env(key, value);
        }
        command.output().expect("启动 phprt")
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

    fn flags(&self) -> String {
        fs::read_to_string(self.root.join(".phprt/demo-1.0.0/lto_flags")).unwrap()
    }

    fn plan_json(&self, extra: &[&str]) -> Value {
        let mut args = vec!["plan", "demo@1.0", "--json"];
        args.extend_from_slice(extra);
        serde_json::from_str(&self.ok(&args)).unwrap()
    }

    fn use_self_recipe(&self) {
        let source = self.root.join("main.c");
        write(
            &self.root,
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
def target(ctx):
    lto = "-DWITH_LTO=ON" if ctx["lto"] else "-DWITH_LTO=OFF"
    return product(
        toolchain = toolchain(gcc = [toolchain_range(min = "1")], gxx = [toolchain_range(min = "1")]),
        lto = "self",
        build = script(
            make = [
                "cp '{}' main.c",
                "mkdir -p {{prefix}}/bin",
                "printf '%s' '" + lto + "' > {{prefix}}/lto_marker",
                "printf '%s' \"$CFLAGS\" > {{prefix}}/lto_flags",
                "printf '%s' \"$AR\" > {{prefix}}/lto_ar",
                "printf '%s' \"$RANLIB\" > {{prefix}}/lto_ranlib",
                "gcc $CFLAGS -o {{prefix}}/bin/demo main.c",
            ],
        ),
        artifacts = ["bin/demo"],
        profile = PROFILE,
        desc = "self lto fixture",
    )
TARGET = target
"#,
                source.display(),
            ),
        );
    }

    fn read_artifact(&self, name: &str) -> String {
        fs::read_to_string(self.root.join(".phprt/demo-1.0.0").join(name)).unwrap()
    }
}

#[test]
fn lto_toggle_is_persisted_exported_and_rebuilds() {
    let f = fixture(
        "toggle",
        true,
        "[product_build.lto]\nenabled = true\n",
        false,
    );
    let plan = f.plan_json(&[]);
    assert_eq!(plan["lto"]["product"]["enabled"], true, "{plan}");
    assert_eq!(plan["lto"]["product"]["source"], "product_bundle", "{plan}");
    assert_eq!(plan["lto"]["build_environment"]["enabled"], true, "{plan}");
    assert_eq!(
        plan["lto"]["build_environment"]["source"], "platform_bundle",
        "{plan}"
    );
    let plugin = plan["lto"]["product"]["plugin"].as_str().unwrap();
    assert!(plugin.starts_with("liblto_plugin.so#"), "{plugin}");
    let text = f.ok(&["plan", "demo@1.0"]);
    assert!(text.contains("  product\n"), "{text}");
    assert!(text.contains("  build_environment\n"), "{text}");
    assert!(text.contains("    plugin    liblto_plugin.so#"), "{text}");

    f.install(&[]);
    let state = f.state();
    assert_eq!(state["lto"]["product"]["enabled"], true);
    assert_eq!(state["lto"]["build_environment"]["enabled"], true);
    assert!(f.flags().contains("-flto=auto"), "{}", f.flags());
    assert!(f.flags().contains("-ffat-lto-objects"), "{}", f.flags());

    let scheme = f.ok(&["scheme", "demo@1.0"]);
    assert!(scheme.contains("--lto"), "{scheme}");
    assert!(scheme.contains("--lto-build-environment"), "{scheme}");
    assert!(!scheme.contains("--no-lto"), "{scheme}");
    let locked = f.ok(&["scheme", "demo@1.0", "--lock"]);
    assert!(locked.contains("--lto"), "{locked}");
    assert!(locked.contains("--lto-build-environment"), "{locked}");

    f.install(&["--no-lto"]);
    let state = f.state();
    assert_eq!(state["lto"]["product"]["enabled"], false);
    assert_eq!(state["lto"]["build_environment"]["enabled"], true);
    assert!(!f.flags().contains("-flto"), "{}", f.flags());
    let scheme = f.ok(&["scheme", "demo@1.0"]);
    assert!(scheme.contains("--no-lto"), "{scheme}");
    assert!(!scheme.contains("--no-lto-build-environment"), "{scheme}");
    assert!(scheme.contains("--lto-build-environment"), "{scheme}");

    f.install(&["--no-lto", "--no-lto-build-environment"]);
    let state = f.state();
    assert_eq!(state["lto"]["product"]["enabled"], false);
    assert_eq!(state["lto"]["build_environment"]["enabled"], false);
    let scheme = f.ok(&["scheme", "demo@1.0"]);
    assert!(scheme.contains("--no-lto "), "{scheme}");
    assert!(scheme.contains("--no-lto-build-environment"), "{scheme}");

    // --reinstall 保留关闭策略；--reset 重新采用 Bundle 默认开启。
    f.install(&["--reinstall"]);
    assert_eq!(f.state()["lto"]["product"]["enabled"], false);
    assert_eq!(f.state()["lto"]["build_environment"]["enabled"], false);
    f.install(&["--reset"]);
    assert_eq!(f.state()["lto"]["product"]["enabled"], true);
    assert_eq!(f.state()["lto"]["build_environment"]["enabled"], true);
    assert!(f.flags().contains("-flto=auto"), "{}", f.flags());
}

#[test]
fn platform_lto_only_affects_build_environment_not_product() {
    let f = fixture("platform-only", true, "", false);
    let plan = f.plan_json(&[]);
    assert_eq!(plan["lto"]["product"]["enabled"], false, "{plan}");
    assert_eq!(plan["lto"]["product"]["source"], "default", "{plan}");
    assert_eq!(plan["lto"]["build_environment"]["enabled"], true, "{plan}");
    assert_eq!(
        plan["lto"]["build_environment"]["source"], "platform_bundle",
        "{plan}"
    );
    f.install(&[]);
    assert!(!f.flags().contains("-flto"), "{}", f.flags());
    let state = f.state();
    assert_eq!(state["lto"]["product"]["enabled"], false);
    assert_eq!(state["lto"]["build_environment"]["enabled"], true);
}

#[test]
fn product_bundle_lto_is_independent_of_platform() {
    let f = fixture(
        "product-only",
        false,
        "[product_build.lto]\nenabled = true\n",
        false,
    );
    let plan = f.plan_json(&[]);
    assert_eq!(plan["lto"]["product"]["enabled"], true, "{plan}");
    assert_eq!(plan["lto"]["product"]["source"], "product_bundle", "{plan}");
    assert_eq!(plan["lto"]["build_environment"]["enabled"], false, "{plan}");
    assert_eq!(
        plan["lto"]["build_environment"]["source"], "platform_bundle",
        "{plan}"
    );
    f.install(&[]);
    assert!(f.flags().contains("-flto=auto"), "{}", f.flags());
    let state = f.state();
    assert_eq!(state["lto"]["product"]["enabled"], true);
    assert_eq!(state["lto"]["build_environment"]["enabled"], false);
}

#[test]
fn self_mode_uses_ctx_lto_without_phprt_injection() {
    let f = fixture("self", true, "[product_build.lto]\nenabled = true\n", false);
    f.use_self_recipe();
    f.install(&[]);
    assert_eq!(f.read_artifact("lto_marker"), "-DWITH_LTO=ON");
    assert!(!f.flags().contains("-flto"), "{}", f.flags());
    assert!(!f.read_artifact("lto_ar").contains("gcc-ar"));
    assert!(!f.read_artifact("lto_ranlib").contains("gcc-ranlib"));

    // 关闭 Product LTO 后 ctx["lto"] 变为 false，recipe 传 OFF；声明缓存按 lto 区分。
    f.install(&["--no-lto"]);
    assert_eq!(f.read_artifact("lto_marker"), "-DWITH_LTO=OFF");
    assert!(!f.flags().contains("-flto"), "{}", f.flags());
    assert_eq!(f.state()["lto"]["product"]["enabled"], false);
    assert_eq!(f.state()["lto"]["build_environment"]["enabled"], true);
}

#[test]
fn product_bundle_override_and_php_like_declaration() {
    let f = fixture(
        "override",
        true,
        "[product_build.lto]\nenabled = false\n",
        false,
    );
    let plan = f.plan_json(&[]);
    assert_eq!(plan["lto"]["product"]["enabled"], false, "{plan}");
    assert_eq!(plan["lto"]["product"]["source"], "product_bundle", "{plan}");
    assert_eq!(plan["lto"]["build_environment"]["enabled"], true, "{plan}");
    assert_eq!(
        plan["lto"]["build_environment"]["source"], "platform_bundle",
        "{plan}"
    );
    f.install(&[]);
    let state = f.state();
    assert_eq!(state["lto"]["product"]["enabled"], false);
    assert_eq!(state["lto"]["build_environment"]["enabled"], true);
    assert!(!f.flags().contains("-flto"), "{}", f.flags());
    let scheme = f.ok(&["scheme", "demo@1.0"]);
    assert!(scheme.contains("--no-lto"), "{scheme}");
    assert!(scheme.contains("--lto-build-environment"), "{scheme}");

    let f = fixture("php-like", true, "", true);
    let err = f.fail(&["plan", "demo@1.0", "--lto"]);
    assert!(err.contains("不支持全局 LTO"), "{err}");
    let plan = f.plan_json(&["--no-lto"]);
    assert_eq!(plan["lto"]["product"]["enabled"], false, "{plan}");
    assert_eq!(plan["lto"]["product"]["source"], "cli", "{plan}");
    assert_eq!(plan["lto"]["build_environment"]["enabled"], true, "{plan}");
    assert_eq!(
        plan["lto"]["build_environment"]["source"], "platform_bundle",
        "{plan}"
    );
}

#[test]
fn invalid_recipe_lto_value_is_rejected() {
    let f = fixture("bad-lto", true, "", false);
    let path = f.root.join("packages/product/demo-1-0/demo.star");
    let text = fs::read_to_string(&path).unwrap();
    fs::write(
        &path,
        text.replace(
            "    build = script(",
            "    lto = \"maybe\",\n    build = script(",
        ),
    )
    .unwrap();
    let err = f.fail(&["plan", "demo@1.0"]);
    assert!(err.contains("lto 只能是"), "{err}");
    // 旧的 toolchain(..., lto=False) 入口已删除。
    fs::write(
        &path,
        text.replace(
            "toolchain = toolchain(",
            "toolchain = toolchain(\n        lto = False,",
        ),
    )
    .unwrap();
    let err = f.fail(&["plan", "demo@1.0"]);
    assert!(
        err.contains("unexpected keyword") || err.contains("lto"),
        "{err}"
    );
}

#[test]
fn clang_without_llvmgold_cannot_enable_lto() {
    // 编译器族由选择决定（这里 --toolchain clang），不再从环境 CC 猜。
    // clang 默认用 lld；只有用户显式 --linker bfd 才走 LLVMgold。
    // 包装真实 clang，只让 LLVMgold.so 查不到；宿主没有 clang 时跳过。
    if Command::new("clang").arg("--version").output().is_err() {
        eprintln!("跳过：宿主没有 clang");
        return;
    }
    let f = fixture("clang-no-llvmgold", true, "", false);
    let real = String::from_utf8(
        Command::new("sh")
            .args(["-c", "command -v clang"])
            .output()
            .unwrap()
            .stdout,
    )
    .unwrap();
    let real = real.trim().to_owned();
    let bin = f.root.join("wrap-bin");
    fs::create_dir_all(&bin).unwrap();
    let wrapper = bin.join("clang");
    fs::write(
        &wrapper,
        format!(
            "#!/bin/sh\nif [ \"$1\" = \"-print-file-name=LLVMgold.so\" ]; then echo LLVMgold.so; exit 0; fi\nexec {real} \"$@\"\n"
        ),
    )
    .unwrap();
    use std::os::unix::fs::PermissionsExt;
    fs::set_permissions(&wrapper, fs::Permissions::from_mode(0o755)).unwrap();
    let path = format!(
        "{}:{}",
        bin.display(),
        std::env::var("PATH").unwrap_or_default()
    );
    let run = |args: &[&str]| f.run_env(args, &[("PATH", path.as_str())]);

    let out = run(&[
        "plan",
        "demo@1.0",
        "--toolchain",
        "clang",
        "--linker",
        "bfd",
    ]);
    assert!(!out.status.success());
    let err = String::from_utf8_lossy(&out.stderr);
    assert!(err.contains("LLVMgold.so"), "{err}");
    assert!(err.contains("--no-lto"), "{err}");
    // 只关产品作用域仍会因 Build Environment LTO 报缺插件。
    let out = run(&[
        "plan",
        "demo@1.0",
        "--toolchain",
        "clang",
        "--linker",
        "bfd",
        "--no-lto",
    ]);
    assert!(!out.status.success());
    let err = String::from_utf8_lossy(&out.stderr);
    assert!(err.contains("LLVMgold.so"), "{err}");
    assert!(err.contains("--no-lto-build-environment"), "{err}");
    let out = run(&[
        "plan",
        "demo@1.0",
        "--toolchain",
        "clang",
        "--linker",
        "bfd",
        "--no-lto",
        "--no-lto-build-environment",
    ]);
    assert!(
        out.status.success(),
        "{}",
        String::from_utf8_lossy(&out.stderr)
    );
}

#[test]
fn lto_bundle_and_capability_validation() {
    let f = fixture("bad-bundle", true, "", false);
    write(
        &f.root,
        "bundles/platform/fedora43.toml",
        "name = \"fedora43\"\ndefault = true\n\n[toolchain]\n\n[toolchain.lto]\nenabled = \"yes\"\n",
    );
    let err = f.fail(&["plan", "demo@1.0"]);
    assert!(err.contains("必须是布尔值"), "{err}");

    let f = fixture("bad-linker", true, "", false);
    let toolchain = f.root.join("packages/toolchain.toml");
    let text = fs::read_to_string(&toolchain).unwrap();
    fs::write(
        &toolchain,
        text.replace(
            "allowed_linkers = [\"system\", \"bfd\", \"mold\"]",
            "allowed_linkers = [\"lld\"]",
        ),
    )
    .unwrap();
    let err = f.fail(&["plan", "demo@1.0"]);
    assert!(err.contains("只允许 Linker"), "{err}");
    // 只关产品作用域，Build Environment LTO 仍校验 Linker。
    let err = f.fail(&["plan", "demo@1.0", "--no-lto"]);
    assert!(err.contains("只允许 Linker"), "{err}");

    let f = fixture(
        "excluded-arch",
        true,
        "[product_build.lto]\nenabled = true\n",
        false,
    );
    let toolchain = f.root.join("packages/toolchain.toml");
    let text = fs::read_to_string(&toolchain).unwrap();
    let arch = std::process::Command::new("uname")
        .arg("-m")
        .output()
        .unwrap();
    let arch = String::from_utf8_lossy(&arch.stdout).trim().to_owned();
    fs::write(
        &toolchain,
        text.replace(
            "excluded_arches = [\"riscv64\"]",
            &format!("excluded_arches = [\"{arch}\"]"),
        ),
    )
    .unwrap();
    let plan = f.plan_json(&[]);
    assert_eq!(plan["lto"]["product"]["enabled"], false, "{plan}");
    assert_eq!(plan["lto"]["build_environment"]["enabled"], false, "{plan}");
    assert!(
        plan["lto"]["product"]["note"]
            .as_str()
            .unwrap()
            .contains("没有适用的 LTO 配方"),
        "{plan}"
    );
    assert!(
        plan["lto"]["build_environment"]["note"]
            .as_str()
            .unwrap()
            .contains("没有适用的 LTO 配方"),
        "{plan}"
    );
    let err = f.fail(&["plan", "demo@1.0", "--lto"]);
    assert!(err.contains("不支持当前架构"), "{err}");
    let err = f.fail(&["plan", "demo@1.0", "--lto-build-environment"]);
    assert!(err.contains("不支持当前架构"), "{err}");
    assert!(err.contains("--no-lto-build-environment"), "{err}");
}

#[test]
fn old_state_without_lto_is_off_and_plain_flag_errors() {
    let f = fixture("old", true, "", false);
    f.install(&[]);
    let mut old = f.state();
    old.as_object_mut().unwrap().remove("lto");
    old["version"] = Value::from(14);
    f.write_state(&old);
    let scheme = f.ok(&["scheme", "demo@1.0"]);
    assert!(scheme.contains("--no-lto"), "{scheme}");
    assert!(scheme.contains("--no-lto-build-environment"), "{scheme}");

    // v15 的单一 lto.enabled 迁移为两个作用域都取旧值。
    let mut legacy = f.state();
    legacy["version"] = Value::from(15);
    legacy["lto"] = serde_json::json!({ "enabled": true });
    f.write_state(&legacy);
    let scheme = f.ok(&["scheme", "demo@1.0"]);
    assert!(scheme.contains("--lto"), "{scheme}");
    assert!(scheme.contains("--lto-build-environment"), "{scheme}");
    assert!(!scheme.contains("--no-lto"), "{scheme}");

    let err = f.fail(&["install", "demo@1.0", "--lto", "--no-lto"]);
    assert!(
        err.contains("cannot be used with") || err.contains("不能同时"),
        "{err}"
    );
    let err = f.fail(&[
        "install",
        "demo@1.0",
        "--lto-build-environment",
        "--no-lto-build-environment",
    ]);
    assert!(
        err.contains("cannot be used with") || err.contains("不能同时"),
        "{err}"
    );
    let err = f.fail(&["add", "demo@1.0", "plugin", "--lto"]);
    assert!(
        err.contains("unexpected argument") || err.contains("--lto") || err.contains("未知"),
        "{err}"
    );
}
