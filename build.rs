//! 从 Cargo 提供的目标信息生成 phprt 运行时要用的平台常量。
//!
//! 只导出白名单内的 cfg 键（见 `src/platform.rs` 的 Scope）；不导出
//! `target_env` / `target_vendor` 之类的 ABI 键，也不导出 `test` /
//! `debug_assertions` 这类 phprt 自身的开发状态。本脚本不读取运行时的
//! 发行版文件，发行版事实由 `src/platform.rs` 在运行时读取。

use std::env;
use std::fs;
use std::path::PathBuf;

fn main() {
    for key in [
        "TARGET",
        "CARGO_CFG_TARGET_ARCH",
        "CARGO_CFG_TARGET_OS",
        "CARGO_CFG_TARGET_FAMILY",
        "CARGO_CFG_TARGET_POINTER_WIDTH",
        "CARGO_CFG_TARGET_ENDIAN",
        "CARGO_CFG_UNIX",
        "CARGO_CFG_WINDOWS",
    ] {
        println!("cargo:rerun-if-env-changed={key}");
    }
    println!("cargo:rerun-if-changed=build.rs");

    let triple = env::var("TARGET").unwrap_or_default();
    let mut cfgs: Vec<(&str, Option<String>)> = Vec::new();
    push_key_pair(&mut cfgs, "target_arch", "CARGO_CFG_TARGET_ARCH");
    push_key_pair(&mut cfgs, "target_os", "CARGO_CFG_TARGET_OS");
    // Cargo 用逗号分隔多个 family token；每个 token 各生成一条 KeyPair。
    if let Ok(value) = env::var("CARGO_CFG_TARGET_FAMILY") {
        for token in value.split(',').map(str::trim).filter(|t| !t.is_empty()) {
            cfgs.push(("target_family", Some(token.to_owned())));
        }
    }
    push_key_pair(
        &mut cfgs,
        "target_pointer_width",
        "CARGO_CFG_TARGET_POINTER_WIDTH",
    );
    push_key_pair(&mut cfgs, "target_endian", "CARGO_CFG_TARGET_ENDIAN");
    // unix / windows 是没有值的 name cfg，Cargo 用存在与否表示。
    if env::var_os("CARGO_CFG_UNIX").is_some() {
        cfgs.push(("unix", None));
    }
    if env::var_os("CARGO_CFG_WINDOWS").is_some() {
        cfgs.push(("windows", None));
    }

    let mut text = String::new();
    text.push_str(&format!("pub const TARGET_TRIPLE: &str = {triple:?};\n"));
    text.push_str("pub const TARGET_CFGS: &[(&str, Option<&str>)] = &[\n");
    for (key, value) in &cfgs {
        match value {
            Some(value) => text.push_str(&format!("    ({key:?}, Some({value:?})),\n")),
            None => text.push_str(&format!("    ({key:?}, None),\n")),
        }
    }
    text.push_str("];\n");

    let out = PathBuf::from(env::var("OUT_DIR").expect("OUT_DIR")).join("phprt_target.rs");
    fs::write(out, text).expect("写 OUT_DIR/phprt_target.rs 失败");
}

fn push_key_pair(cfgs: &mut Vec<(&'static str, Option<String>)>, key: &'static str, var: &str) {
    if let Ok(value) = env::var(var)
        && !value.is_empty()
    {
        cfgs.push((key, Some(value)));
    }
}
