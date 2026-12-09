//! ELF 动态段读取：只保留运行时布局需要的 `DT_NEEDED` / `DT_SONAME` /
//! `DT_RPATH` / `DT_RUNPATH`，底层解析交给 goblin，不自己处理 32/64 位、字节序和
//! 程序头映射。
//!
//! 读不懂的文件（脚本、静态库、损坏的 ELF）返回 None，由调用方跳过。

use std::fs;
use std::path::Path;

use goblin::elf::Elf;

/// 一个 ELF 文件里与运行时依赖相关的字段。
#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub struct ElfInfo {
    pub needed: Vec<String>,
    pub soname: Option<String>,
    /// `DT_RPATH`，按 `:` 拆开；没有时为空。
    pub rpath: Vec<String>,
    /// `DT_RUNPATH`，按 `:` 拆开；没有时为空。
    pub runpath: Vec<String>,
}

/// 文件是不是 ELF。
pub fn is_elf(path: &Path) -> bool {
    let Ok(mut file) = fs::File::open(path) else {
        return false;
    };
    let mut magic = [0u8; 4];
    use std::io::Read;
    match file.read_exact(&mut magic) {
        Ok(()) => magic == *b"\x7fELF",
        Err(_) => false,
    }
}

/// 读 ELF 的动态段；不是 ELF 或没有动态段时返回 None。
pub fn read(path: &Path) -> Option<ElfInfo> {
    let bytes = fs::read(path).ok()?;
    parse(&bytes)
}

fn parse(bytes: &[u8]) -> Option<ElfInfo> {
    if !bytes.starts_with(b"\x7fELF") {
        return None;
    }
    let elf = Elf::parse(bytes).ok()?;
    Some(ElfInfo {
        needed: elf
            .libraries
            .iter()
            .map(|name| (*name).to_owned())
            .collect(),
        soname: elf.soname.map(str::to_owned),
        rpath: split_paths(&elf.rpaths),
        runpath: split_paths(&elf.runpaths),
    })
}

fn split_paths(values: &[&str]) -> Vec<String> {
    values
        .iter()
        .flat_map(|value| value.split(':'))
        .filter(|item| !item.is_empty())
        .map(str::to_owned)
        .collect()
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn reads_needed_soname_and_rpath() {
        // 用宿主 cc 产一个真实的共享库，避免手写 ELF 头和 goblin 的期望对不上。
        let dir = std::env::temp_dir().join(format!("phprt-elf-test-{}", std::process::id()));
        let _ = fs::remove_dir_all(&dir);
        fs::create_dir_all(&dir).unwrap();
        let source = dir.join("demo.c");
        fs::write(&source, "int demo(void){return 0;}\n").unwrap();
        let lib = dir.join("libdemo.so.1.0");
        let status = std::process::Command::new("cc")
            .args([
                "-shared",
                "-fPIC",
                "-Wl,-soname,libdemo.so.1",
                "-Wl,--disable-new-dtags",
                "-Wl,-rpath,$ORIGIN/../lib:/opt/x/lib",
                "-o",
            ])
            .arg(&lib)
            .arg(&source)
            .status()
            .unwrap();
        assert!(status.success());

        let info = read(&lib).unwrap();
        assert_eq!(info.soname.as_deref(), Some("libdemo.so.1"));
        assert_eq!(info.rpath, ["$ORIGIN/../lib", "/opt/x/lib"]);
        assert!(info.runpath.is_empty());
        assert!(info.needed.iter().any(|name| name.starts_with("libc.so")));
        let _ = fs::remove_dir_all(&dir);
    }

    #[test]
    fn non_elf_is_none() {
        assert!(parse(b"#!/bin/sh\n").is_none());
    }
}
