//! ELF 动态段读取：只保留运行时布局需要的 `DT_NEEDED` / `DT_SONAME` /
//! `DT_RPATH` / `DT_RUNPATH`，底层解析交给 goblin，不自己处理 32/64 位、字节序和
//! 程序头映射。
//!
//! 读不懂的文件（脚本、静态库、损坏的 ELF）返回 None，由调用方跳过。

use std::fs;
use std::path::Path;

use anyhow::{Context, Result};
use goblin::elf::Elf;

/// 一个 ELF 文件里与运行时依赖相关的字段。
#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub struct ElfInfo {
    pub needed: Vec<String>,
    pub soname: Option<String>,
    /// `PT_INTERP` 的程序解释器路径。
    pub interp: Option<String>,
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
    let interp = elf
        .program_headers
        .iter()
        .find(|header| header.p_type == goblin::elf::program_header::PT_INTERP)
        .and_then(|header| {
            let start = usize::try_from(header.p_offset).ok()?;
            let end = start.checked_add(usize::try_from(header.p_filesz).ok()?)?;
            let bytes = bytes.get(start..end)?;
            let text = String::from_utf8_lossy(bytes);
            let path = text.trim_end_matches('\0');
            (!path.is_empty()).then(|| path.to_owned())
        });
    Some(ElfInfo {
        needed: elf
            .libraries
            .iter()
            .map(|name| (*name).to_owned())
            .collect(),
        soname: elf.soname.map(str::to_owned),
        interp,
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

/// 删除 ELF 的 `DT_RPATH` / `DT_RUNPATH` 里指向不存在目录的绝对路径项，原地改写字符串表
/// （新字符串更短，写回后补 NUL；固定字符串表长度不变）。`$ORIGIN` 等相对项和存在的绝对
/// 路径保留。返回是否有修改；非 ELF / 无动态段返回 false。
pub fn clean_missing_rpath(path: &Path) -> Result<bool> {
    use goblin::elf::dynamic::{DT_RPATH, DT_RUNPATH, DT_STRTAB};
    use goblin::elf::program_header::PT_LOAD;

    let mut bytes = fs::read(path).with_context(|| format!("读不了 {}", path.display()))?;
    if !bytes.starts_with(b"\x7fELF") {
        return Ok(false);
    }
    let Ok(elf) = Elf::parse(&bytes) else {
        return Ok(false);
    };
    let Some(dynamic) = elf.dynamic.as_ref() else {
        return Ok(false);
    };
    let Some(strtab) = dynamic.dyns.iter().find(|entry| entry.d_tag == DT_STRTAB) else {
        return Ok(false);
    };
    let vaddr = strtab.d_val;
    let Some(segment) = elf.program_headers.iter().find(|header| {
        header.p_type == PT_LOAD
            && vaddr >= header.p_vaddr
            && vaddr < header.p_vaddr.saturating_add(header.p_memsz)
    }) else {
        return Ok(false);
    };
    let Some(base) = usize::try_from(segment.p_offset + (vaddr - segment.p_vaddr)).ok() else {
        return Ok(false);
    };
    let mut changed = false;
    for entry in dynamic
        .dyns
        .iter()
        .filter(|entry| entry.d_tag == DT_RPATH || entry.d_tag == DT_RUNPATH)
    {
        let Some(offset) = usize::try_from(entry.d_val)
            .ok()
            .and_then(|o| base.checked_add(o))
        else {
            continue;
        };
        if offset >= bytes.len() {
            continue;
        }
        let Some(end) = bytes[offset..].iter().position(|b| *b == 0) else {
            continue;
        };
        let Ok(old) = std::str::from_utf8(&bytes[offset..offset + end]) else {
            continue;
        };
        let kept: Vec<&str> = old
            .split(':')
            .filter(|item| !item.is_empty() && (!item.starts_with('/') || Path::new(item).exists()))
            .collect();
        let new = kept.join(":");
        if new.len() < old.len() {
            bytes[offset..offset + new.len()].copy_from_slice(new.as_bytes());
            bytes[offset + new.len()] = 0;
            changed = true;
        }
    }
    if changed {
        fs::write(path, &bytes).with_context(|| format!("写不了 {}", path.display()))?;
    }
    Ok(changed)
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
    fn reads_transitive_dependency_soname() {
        // 复现 libwebp → libsharpyuv 的形态：消费库自己不带 rpath，NEEDED 里写的是
        // 叶子库的 SONAME。审计靠这里读出的名字判断它有没有被复制。
        let dir = std::env::temp_dir().join(format!("phprt-elf-chain-{}", std::process::id()));
        let _ = fs::remove_dir_all(&dir);
        fs::create_dir_all(&dir).unwrap();

        let leaf_src = dir.join("sharpyuv.c");
        fs::write(&leaf_src, "int sharpyuv(void){return 42;}\n").unwrap();
        let leaf = dir.join("libsharpyuv.so.0.1.2");
        let status = std::process::Command::new("cc")
            .args(["-shared", "-fPIC", "-Wl,-soname,libsharpyuv.so.0", "-o"])
            .arg(&leaf)
            .arg(&leaf_src)
            .status()
            .unwrap();
        assert!(status.success());

        let consumer_src = dir.join("webp.c");
        fs::write(
            &consumer_src,
            "extern int sharpyuv(void); int webp(void){return sharpyuv();}\n",
        )
        .unwrap();
        let consumer = dir.join("libwebp.so.7.2.0");
        let status = std::process::Command::new("cc")
            .args(["-shared", "-fPIC", "-Wl,-soname,libwebp.so.7", "-o"])
            .arg(&consumer)
            .arg(&consumer_src)
            .arg(&leaf)
            .status()
            .unwrap();
        assert!(status.success());

        let info = read(&consumer).unwrap();
        assert_eq!(info.soname.as_deref(), Some("libwebp.so.7"));
        assert!(
            info.needed.iter().any(|name| name == "libsharpyuv.so.0"),
            "{:?}",
            info.needed
        );
        let _ = fs::remove_dir_all(&dir);
    }

    #[test]
    fn non_elf_is_none() {
        assert!(parse(b"#!/bin/sh\n").is_none());
    }

    #[test]
    fn cleans_missing_absolute_rpath_entries() {
        let dir = std::env::temp_dir().join(format!("phprt-elf-rpath-{}", std::process::id()));
        let _ = fs::remove_dir_all(&dir);
        fs::create_dir_all(&dir).unwrap();
        let source = dir.join("demo.c");
        fs::write(&source, "int demo(void){return 0;}\n").unwrap();
        let lib = dir.join("libdemo.so.1.0");
        let status = std::process::Command::new("cc")
            .args([
                "-shared",
                "-fPIC",
                "-Wl,--disable-new-dtags",
                "-Wl,-rpath,$ORIGIN/../lib:/nonexistent/phprt/x:/usr/lib:/tmp/phprt-missing/lib",
                "-o",
            ])
            .arg(&lib)
            .arg(&source)
            .status()
            .unwrap();
        assert!(status.success());
        assert_eq!(
            read(&lib).unwrap().rpath,
            [
                "$ORIGIN/../lib",
                "/nonexistent/phprt/x",
                "/usr/lib",
                "/tmp/phprt-missing/lib"
            ]
        );
        assert!(clean_missing_rpath(&lib).unwrap());
        assert_eq!(read(&lib).unwrap().rpath, ["$ORIGIN/../lib", "/usr/lib"]);
        assert!(!clean_missing_rpath(&lib).unwrap(), "第二次没有可删的项");
        let _ = fs::remove_dir_all(&dir);
    }
}
