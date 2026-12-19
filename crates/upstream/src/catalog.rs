//! source.toml 的数组操作：插入新补丁、回填 sha256、备份与原子写入。
//!
//! 用 toml_edit 在内存文档上操作，保留注释、分组和数组里其它元素的格式；
//! 不能整体反序列化再序列化（docs/design/CATALOG-UPDATE.md 9）。

use std::fs;
use std::path::{Path, PathBuf};

use anyhow::{Context, Result, bail};
use toml_edit::{DocumentMut, Value};

/// 要写进 source.toml 的一条补丁。
#[derive(Debug, Clone)]
pub struct Patch {
    pub version: String,
    pub url: String,
    pub sha256: String,
}

/// 补丁数组里的最大版本。
pub(crate) fn array_max_version(array: &toml_edit::Array) -> Option<String> {
    array
        .iter()
        .filter_map(|value| {
            value
                .as_inline_table()
                .and_then(|table| table.get("version"))
                .and_then(|v| v.as_str())
                .map(str::to_owned)
        })
        .max_by(|left, right| crate::version::compare(left, right))
}

/// 补丁数组里缺 sha256 的条目：(版本, url)。
pub(crate) fn array_missing_sha256(array: &toml_edit::Array) -> Vec<(String, String)> {
    let mut out = Vec::new();
    for value in array.iter() {
        let Some(entry) = value.as_inline_table() else {
            continue;
        };
        let missing = entry
            .get("sha256")
            .and_then(|v| v.as_str())
            .is_none_or(|sha| sha.is_empty());
        if !missing {
            continue;
        }
        let version = entry
            .get("version")
            .and_then(|v| v.as_str())
            .unwrap_or_default()
            .to_owned();
        let url = entry
            .get("url")
            .and_then(|v| v.as_str())
            .unwrap_or_default()
            .to_owned();
        out.push((version, url));
    }
    out
}

/// 往一个补丁数组追加条目；版本已存在时不写。
pub(crate) fn append_patch_to_array(array: &mut toml_edit::Array, patch: &Patch) -> bool {
    for value in array.iter() {
        if value
            .as_inline_table()
            .and_then(|table| table.get("version"))
            .and_then(|v| v.as_str())
            == Some(patch.version.as_str())
        {
            return false;
        }
    }
    let mut table = toml_edit::InlineTable::new();
    table.insert("version", Value::from(patch.version.as_str()));
    table.insert("url", Value::from(patch.url.as_str()));
    table.insert("sha256", Value::from(patch.sha256.as_str()));
    let multiline = array.to_string().contains('\n');
    // 多行数组沿用已有元素的换行和缩进（source.toml 是 2 格）。
    let element_prefix = array
        .iter()
        .last()
        .and_then(|value| value.decor().prefix())
        .and_then(|prefix| prefix.as_str())
        .filter(|prefix| prefix.contains('\n'))
        .map(str::to_owned)
        .unwrap_or_else(|| "\n  ".to_owned());
    array.push(Value::InlineTable(table));
    let last = array.len() - 1;
    if multiline {
        if let Some(value) = array.get_mut(last) {
            value.decor_mut().set_prefix(element_prefix);
        }
    } else if last > 0 {
        if let Some(prev) = array.get_mut(last - 1) {
            prev.decor_mut().set_suffix("");
        }
        if let Some(value) = array.get_mut(last) {
            value.decor_mut().set_prefix(" ");
            value.decor_mut().set_suffix(" ");
        }
    }
    true
}

/// 给补丁数组里已有条目补 sha256；已有非空值时不覆盖。
pub(crate) fn fill_sha256_in_array(
    array: &mut toml_edit::Array,
    version: &str,
    sha256: &str,
) -> Result<bool> {
    for value in array.iter_mut() {
        let Some(table) = value.as_inline_table_mut() else {
            continue;
        };
        if table.get("version").and_then(|v| v.as_str()) != Some(version) {
            continue;
        }
        match table.get("sha256").and_then(|v| v.as_str()) {
            Some(existing) if !existing.is_empty() => return Ok(false),
            _ => {}
        }
        // 直接 insert 会把原表尾的空格留在逗号前面；按原顺序抄一遍再追加哈希。
        let entries: Vec<(String, String)> = table
            .iter()
            .filter(|(key, _)| *key != "sha256")
            .filter_map(|(key, value)| value.as_str().map(|v| (key.to_owned(), v.to_owned())))
            .collect();
        let (prefix, suffix) = (
            table.decor().prefix().cloned(),
            table.decor().suffix().cloned(),
        );
        let mut fresh = toml_edit::InlineTable::new();
        for (key, value) in entries {
            fresh.insert(&key, Value::from(value));
        }
        fresh.insert("sha256", Value::from(sha256));
        *table = fresh;
        if let Some(prefix) = prefix {
            table.decor_mut().set_prefix(prefix);
        }
        if let Some(suffix) = suffix {
            table.decor_mut().set_suffix(suffix);
        }
        return Ok(true);
    }
    bail!("没有 {version} 的条目")
}

/// 按自定义后缀备份；source.toml 用 `<包目录名>_source.toml`。
pub fn backup_named(path: &Path, dir: &Path, suffix: &str) -> Result<PathBuf> {
    let bytes = fs::read(path).with_context(|| format!("读不了 {}", path.display()))?;
    fs::create_dir_all(dir).with_context(|| format!("建不了 {}", dir.display()))?;
    let name = format!("{}_{}", utc_stamp(), suffix);
    let saved = unique_path(dir, &name);
    fs::write(&saved, &bytes).with_context(|| format!("写不了 {}", saved.display()))?;
    Ok(saved)
}

/// 把内存文档写进临时文件；调用方负责先备份、复检临时文件。
pub fn write(path: &Path, doc: &DocumentMut) -> Result<()> {
    let text = doc.to_string();
    fs::write(path, &text).with_context(|| format!("写不了 {}", path.display()))?;
    Ok(())
}

/// 同名文件依次加 `-2`、`-3`；序号放在扩展名前面（和 ini 备份一致）。
fn unique_path(dir: &Path, name: &str) -> PathBuf {
    let mut path = dir.join(name);
    let (stem, ext) = match name.rsplit_once('.') {
        Some((stem, ext)) => (stem.to_owned(), format!(".{ext}")),
        None => (name.to_owned(), String::new()),
    };
    let mut index = 1;
    while path.exists() {
        index += 1;
        path = dir.join(format!("{stem}-{index}{ext}"));
    }
    path
}

/// UTC 时间戳，格式 YYYYMMDD-HHMMSS。
fn utc_stamp() -> String {
    let secs = std::time::SystemTime::now()
        .duration_since(std::time::UNIX_EPOCH)
        .expect("系统时间早于 1970 年")
        .as_secs();
    let days = (secs / 86400) as i64;
    let secs_of_day = secs % 86400;
    let (year, month, day) = civil_from_days(days);
    format!(
        "{year:04}{month:02}{day:02}-{:02}{:02}{:02}",
        secs_of_day / 3600,
        secs_of_day % 3600 / 60,
        secs_of_day % 60
    )
}

/// 1970-01-01 起的儒略日转公历（Howard Hinnant 算法）。
fn civil_from_days(z: i64) -> (i64, u32, u32) {
    let z = z + 719468;
    let era = if z >= 0 { z } else { z - 146096 } / 146097;
    let doe = z - era * 146097;
    let yoe = (doe - doe / 1460 + doe / 36524 - doe / 146096) / 365;
    let y = yoe + era * 400;
    let doy = doe - (365 * yoe + yoe / 4 - yoe / 100);
    let mp = (5 * doy + 2) / 153;
    let d = (doy - (153 * mp + 2) / 5 + 1) as u32;
    let m = if mp < 10 { mp + 3 } else { mp - 9 } as u32;
    let y = if m <= 2 { y + 1 } else { y };
    (y, m, d)
}

#[cfg(test)]
mod tests {
    use super::*;

    const SOURCE: &str = r#"# 头部注释要保留

[versions."3.5"]
artifacts = [
  { version = "3.5.8", url = "https://x/openssl-3.5.8.tar.gz" },
  { version = "3.5.9", url = "https://x/openssl-3.5.9.tar.gz", sha256 = "old" },
]

[versions."1.1.1"]
artifacts = [ { version = "1.1.1w", url = "https://x/openssl-1.1.1w.tar.gz" } ]

[upstream]
url = "https://x/"
link = "(?P<link>x)"
version = "(?P<version>[0-9.]+)"
"#;

    fn doc() -> DocumentMut {
        SOURCE.parse::<DocumentMut>().unwrap()
    }

    fn array_mut<'a>(doc: &'a mut DocumentMut, line: &str) -> &'a mut toml_edit::Array {
        doc.get_mut("versions")
            .unwrap()
            .as_table_mut()
            .unwrap()
            .get_mut(line)
            .unwrap()
            .as_table_mut()
            .unwrap()
            .get_mut("artifacts")
            .unwrap()
            .as_array_mut()
            .unwrap()
    }

    fn array<'a>(doc: &'a DocumentMut, line: &str) -> &'a toml_edit::Array {
        doc.get("versions")
            .unwrap()
            .as_table()
            .unwrap()
            .get(line)
            .unwrap()
            .as_table()
            .unwrap()
            .get("artifacts")
            .unwrap()
            .as_array()
            .unwrap()
    }

    #[test]
    fn append_keeps_comments_and_style() {
        let mut document = doc();
        let inserted = append_patch_to_array(
            array_mut(&mut document, "3.5"),
            &Patch {
                version: "3.5.10".into(),
                url: "https://x/openssl-3.5.10.tar.gz".into(),
                sha256: "abc".into(),
            },
        );
        assert!(inserted);
        let text = document.to_string();
        assert!(text.starts_with("# 头部注释要保留"));
        assert!(text.contains("\n  { version = \"3.5.10\", url = \"https://x/openssl-3.5.10.tar.gz\", sha256 = \"abc\" },\n]"), "actual:\n{text}");
        let mut document = doc();
        append_patch_to_array(
            array_mut(&mut document, "1.1.1"),
            &Patch {
                version: "1.1.1x".into(),
                url: "https://x/openssl-1.1.1x.tar.gz".into(),
                sha256: "def".into(),
            },
        );
        let text = document.to_string();
        assert!(text.contains(r#"artifacts = [ { version = "1.1.1w", url = "https://x/openssl-1.1.1w.tar.gz" }, { version = "1.1.1x", url = "https://x/openssl-1.1.1x.tar.gz", sha256 = "def" } ]"#), "actual:\n{text}");
    }

    #[test]
    fn append_skips_an_existing_version() {
        let mut document = doc();
        let again = append_patch_to_array(
            array_mut(&mut document, "3.5"),
            &Patch {
                version: "3.5.9".into(),
                url: "https://x/openssl-3.5.9.tar.gz".into(),
                sha256: "new".into(),
            },
        );
        assert!(!again);
        assert_eq!(document.to_string(), SOURCE);
    }

    #[test]
    fn fill_only_touches_empty_hashes() {
        let mut document = doc();
        let written: bool =
            fill_sha256_in_array(array_mut(&mut document, "3.5"), "3.5.8", "new").unwrap();
        assert!(written);
        let untouched =
            fill_sha256_in_array(array_mut(&mut document, "3.5"), "3.5.9", "newer").unwrap();
        assert!(!untouched);
        let text = document.to_string();
        assert!(
            text.contains(
                r#"version = "3.5.8", url = "https://x/openssl-3.5.8.tar.gz", sha256 = "new""#
            ),
            "actual:\n{text}"
        );
        assert!(text.contains(r#"sha256 = "old""#));
    }

    #[test]
    fn max_version_and_missing_sha256() {
        let document = doc();
        assert_eq!(
            array_max_version(array(&document, "3.5")),
            Some("3.5.9".into())
        );
        assert_eq!(
            array_max_version(array(&document, "1.1.1")),
            Some("1.1.1w".into())
        );
        let missing = array_missing_sha256(array(&document, "3.5"));
        assert_eq!(missing.len(), 1);
        assert_eq!(missing[0].0, "3.5.8");
    }

    #[test]
    fn backup_name_is_unique_and_stamped() {
        let dir = std::env::temp_dir().join(format!("phprt-upstream-test-{}", std::process::id()));
        let _ = fs::remove_dir_all(&dir);
        fs::create_dir_all(&dir).unwrap();
        let first = backup_named(Path::new("Cargo.toml"), &dir, "demo_source.toml").unwrap();
        let second = backup_named(Path::new("Cargo.toml"), &dir, "demo_source.toml").unwrap();
        assert!(first.is_file() && second.is_file());
        assert_ne!(first, second);
        assert!(
            first
                .file_name()
                .unwrap()
                .to_string_lossy()
                .ends_with("_demo_source.toml")
        );
        let _ = fs::remove_dir_all(&dir);
    }

    #[test]
    fn utc_stamp_format() {
        let stamp = utc_stamp();
        assert_eq!(stamp.len(), 15);
        assert_eq!(&stamp[8..9], "-");
    }
}
