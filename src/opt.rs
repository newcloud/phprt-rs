//! 依赖共享存储（opt）的维护命令。
//!
//! opt 条目按内容寻址、不可变，产品删除时不会跟着删；孤儿条目只占磁盘，
//! 不影响正确性，所以清理是显式动作，靠产品关系文件 `.phprt-deps.json` 判断引用。

use std::collections::BTreeSet;
use std::fs;
use std::path::{Path, PathBuf};

use anyhow::{Context, Result};

use crate::layout;

#[derive(Debug, Default)]
pub struct Report {
    pub removed: Vec<PathBuf>,
    pub kept: usize,
}

/// 删除没有被任何已安装产品引用的条目；版本组空了也一起删。
pub fn gc(root: &Path) -> Result<Report> {
    gc_in(&layout::opt_dir(root), &relation_files(root)?)
}

/// GC 的主体：`opt` 是共享存储根，`relations` 是产品关系文件。
fn gc_in(opt: &Path, relations: &[PathBuf]) -> Result<Report> {
    if !opt.is_dir() {
        return Ok(Report::default());
    }
    // 与构建串行：构建写前缀时不能把条目删掉。锁顺序是构建目录锁 → opt 锁。
    let _lock = crate::build::lock_opt_store(opt)?;
    let mut referenced: BTreeSet<String> = BTreeSet::new();
    for path in relations {
        referenced.extend(read_relations(path)?);
    }

    let mut report = Report::default();
    for group in fs::read_dir(opt).with_context(|| format!("读不到 {}", opt.display()))? {
        let group = group?;
        if !group.file_type()?.is_dir() {
            continue;
        }
        for entry in fs::read_dir(group.path())? {
            let entry = entry?;
            if !entry.file_type()?.is_dir() {
                continue;
            }
            let name = entry.file_name().to_string_lossy().into_owned();
            // 静态链接视图 `<build_id>-static` 跟着它引用的条目走。
            let build_id = name.strip_suffix("-static").unwrap_or(&name);
            if referenced.contains(build_id) {
                report.kept += 1;
                continue;
            }
            fs::remove_dir_all(entry.path())
                .with_context(|| format!("删不掉 {}", entry.path().display()))?;
            report.removed.push(entry.path());
        }
        if fs::read_dir(group.path())?.next().is_none() {
            fs::remove_dir(group.path())
                .with_context(|| format!("删不掉 {}", group.path().display()))?;
        }
    }
    Ok(report)
}

/// 产品关系文件的位置：本地是每棵安装树，全局是 `--prefix` 本身。
fn relation_files(root: &Path) -> Result<Vec<PathBuf>> {
    let mut out = Vec::new();
    if let Some(prefix) = layout::global_prefix() {
        let path = prefix.join(".phprt-deps.json");
        if path.is_file() {
            out.push(path);
        }
        return Ok(out);
    }
    let internal = layout::internal_dir(root);
    if internal.is_dir() {
        for entry in
            fs::read_dir(&internal).with_context(|| format!("读不到 {}", internal.display()))?
        {
            let path = entry?.path().join(".phprt-deps.json");
            if path.is_file() {
                out.push(path);
            }
        }
    }
    Ok(out)
}

/// 关系文件里的 build_id 集合。
fn read_relations(path: &Path) -> Result<Vec<String>> {
    let text = fs::read_to_string(path).with_context(|| format!("读不到 {}", path.display()))?;
    let value: serde_json::Value = serde_json::from_str(&text)
        .with_context(|| format!("{} 不是合法的 JSON", path.display()))?;
    let Some(map) = value.as_object() else {
        return Ok(Vec::new());
    };
    Ok(map
        .values()
        .filter_map(|entry| entry.get("build_id")?.as_str().map(str::to_owned))
        .collect())
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn gc_keeps_referenced_entries_and_their_views() {
        let root = std::env::temp_dir().join(format!("phprt-opt-gc-{}", std::process::id()));
        let _ = fs::remove_dir_all(&root);
        let opt = root.join("opt");
        for entry in [
            "zlib-1.3/keep",
            "zlib-1.3/keep-static",
            "zlib-1.3/orphan",
            "zlib-1.3/orphan-static",
            "openssl-3.5/orphan",
        ] {
            fs::create_dir_all(opt.join(entry)).unwrap();
        }
        // 空版本组：所有条目删掉后整组一起删。
        fs::create_dir_all(opt.join("libzip-1.12/only")).unwrap();
        // 锁文件在存储根，不是条目，GC 不碰。
        fs::write(opt.join(".lock"), b"").unwrap();

        let relations = root.join("relations.json");
        fs::write(
            &relations,
            r#"{"zlib": {"package": "zlib", "version": "1.3", "build_id": "keep"}}"#,
        )
        .unwrap();

        let report = gc_in(&opt, std::slice::from_ref(&relations)).unwrap();
        let mut removed: Vec<String> = report
            .removed
            .iter()
            .map(|path| path.strip_prefix(&opt).unwrap().display().to_string())
            .collect();
        removed.sort();
        assert_eq!(
            removed,
            [
                "libzip-1.12/only",
                "openssl-3.5/orphan",
                "zlib-1.3/orphan",
                "zlib-1.3/orphan-static",
            ]
        );
        assert!(opt.join("zlib-1.3/keep").is_dir());
        assert!(opt.join("zlib-1.3/keep-static").is_dir());
        assert!(!opt.join("libzip-1.12").exists());
        assert!(opt.join(".lock").is_file());
        assert_eq!(report.kept, 2);

        fs::remove_dir_all(&root).unwrap();
    }

    #[test]
    fn broken_relation_file_is_reported() {
        let root = std::env::temp_dir().join(format!("phprt-opt-bad-{}", std::process::id()));
        let _ = fs::remove_dir_all(&root);
        fs::create_dir_all(&root).unwrap();
        let path = root.join(".phprt-deps.json");
        fs::write(&path, "not json").unwrap();
        let err = read_relations(&path).unwrap_err().to_string();
        assert!(err.contains("不是合法的 JSON"), "{err}");
        fs::remove_dir_all(&root).unwrap();
    }
}
