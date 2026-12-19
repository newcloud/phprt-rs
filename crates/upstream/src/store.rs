//! 写回后端：旧版 `recipes/catalog.toml` 与 Package 布局的 `source.toml`。
//!
//! 两种后端共用上游查询、版本比较、下载和后端校验回调；区别只在文档形状：
//! - catalog：`[component][line] = [ {version, url, sha256}, ... ]`
//! - source.toml：`[versions."line"].artifacts = [...]`，上游规则在 `[upstream]`

use std::collections::{BTreeMap, BTreeSet};
use std::fs;
use std::path::{Path, PathBuf};

use anyhow::{Context, Result, anyhow, bail};
use toml_edit::{Array, DocumentMut, Item, Table};

use crate::catalog::{self, Patch};
use crate::script::Script;

/// `catalog update` 的写入目标。
#[derive(Debug, Clone)]
pub enum Origin {
    /// 旧 `recipes/` 布局：写 `catalog.toml`，规则来自 `upstream/*.star`。
    Catalog { recipes: PathBuf },
    /// Package 布局：写 `source.toml`，规则来自 `[upstream]`。
    Packages { files: Vec<SourceTarget> },
}

impl Origin {
    pub fn is_packages(&self) -> bool {
        matches!(self, Self::Packages { .. })
    }
}

#[derive(Debug, Clone)]
pub struct SourceTarget {
    pub component: String,
    pub path: PathBuf,
}

pub(crate) enum Backend {
    Catalog {
        recipes: PathBuf,
        path: PathBuf,
        doc: DocumentMut,
    },
    Packages {
        docs: BTreeMap<PathBuf, DocumentMut>,
        components: BTreeMap<String, Vec<PathBuf>>,
        file_components: BTreeMap<PathBuf, String>,
        dirty: BTreeSet<PathBuf>,
    },
}

impl Backend {
    pub fn load(origin: &Origin) -> Result<Self> {
        match origin {
            Origin::Catalog { recipes } => {
                let path = recipes.join("catalog.toml");
                let doc = catalog::read(&path)?;
                Ok(Self::Catalog {
                    recipes: recipes.clone(),
                    path,
                    doc,
                })
            }
            Origin::Packages { files } => {
                let mut docs = BTreeMap::new();
                let mut components: BTreeMap<String, Vec<PathBuf>> = BTreeMap::new();
                let mut file_components = BTreeMap::new();
                for target in files {
                    let doc = read_source(&target.path)?;
                    docs.insert(target.path.clone(), doc);
                    file_components.insert(target.path.clone(), target.component.clone());
                    components
                        .entry(target.component.clone())
                        .or_default()
                        .push(target.path.clone());
                }
                for paths in components.values_mut() {
                    paths.sort();
                    paths.dedup();
                }
                Ok(Self::Packages {
                    docs,
                    components,
                    file_components,
                    dirty: BTreeSet::new(),
                })
            }
        }
    }

    pub fn is_package_source(&self) -> bool {
        matches!(self, Self::Packages { .. })
    }

    pub fn write_label(&self) -> &'static str {
        match self {
            Self::Catalog { .. } => "catalog",
            Self::Packages { .. } => "source.toml",
        }
    }

    pub fn missing_component_note(&self) -> &'static str {
        match self {
            Self::Catalog { .. } => "catalog 里没有这个组件",
            Self::Packages { .. } => "source 索引里没有这个组件",
        }
    }

    pub fn components(&self) -> Vec<String> {
        match self {
            Self::Catalog { doc, .. } => catalog::components(doc),
            Self::Packages { components, .. } => components.keys().cloned().collect(),
        }
    }

    pub fn lines(&self, component: &str) -> Option<Vec<String>> {
        match self {
            Self::Catalog { doc, .. } => catalog::lines(doc, component),
            Self::Packages {
                docs, components, ..
            } => {
                let paths = components.get(component)?;
                let mut out = Vec::new();
                for path in paths {
                    if let Some(doc) = docs.get(path)
                        && let Some(table) = versions_table(doc)
                    {
                        for (line, _) in table.iter() {
                            if !out.iter().any(|item| item == line) {
                                out.push(line.to_owned());
                            }
                        }
                    }
                }
                Some(out)
            }
        }
    }

    pub fn script(&self, component: &str) -> Result<Script> {
        match self {
            Self::Catalog { recipes, .. } => Script::load(recipes, component),
            Self::Packages {
                docs, components, ..
            } => {
                let paths = components
                    .get(component)
                    .with_context(|| format!("source 索引里没有组件 {component}"))?;
                for path in paths {
                    let Some(doc) = docs.get(path) else {
                        continue;
                    };
                    let Some(table) = upstream_table(doc) else {
                        continue;
                    };
                    return script_from_table(component, table, path);
                }
                bail!("source.toml 没有 [upstream] 配置")
            }
        }
    }

    pub fn max_version(&self, component: &str, line: &str) -> Option<String> {
        match self {
            Self::Catalog { doc, .. } => catalog::max_version(doc, component, line),
            Self::Packages {
                docs, components, ..
            } => {
                let paths = components.get(component)?;
                for path in paths {
                    let doc = docs.get(path)?;
                    if let Some(array) = line_array(doc, line) {
                        return catalog::array_max_version(array);
                    }
                }
                None
            }
        }
    }

    pub fn missing_sha256(&self) -> Vec<(String, String, String, String)> {
        match self {
            Self::Catalog { doc, .. } => catalog::missing_sha256(doc),
            Self::Packages {
                docs,
                file_components,
                ..
            } => {
                let mut out = Vec::new();
                for (path, doc) in docs {
                    let Some(component) = file_components.get(path) else {
                        continue;
                    };
                    let Some(table) = versions_table(doc) else {
                        continue;
                    };
                    for (line, item) in table.iter() {
                        let Some(array) = item
                            .as_table()
                            .and_then(|table| table.get("artifacts"))
                            .and_then(|item| item.as_array())
                        else {
                            continue;
                        };
                        for (version, url) in catalog::array_missing_sha256(array) {
                            out.push((component.clone(), line.to_owned(), version, url));
                        }
                    }
                }
                out
            }
        }
    }

    pub fn append_patch(&mut self, component: &str, line: &str, patch: &Patch) -> Result<bool> {
        match self {
            Self::Catalog { doc, .. } => catalog::append_patch(doc, component, line, patch),
            Self::Packages {
                docs,
                components,
                dirty,
                ..
            } => {
                let path = owning_line_path(docs, components, component, line)?;
                let doc = docs.get_mut(&path).expect("刚查到的 source.toml");
                let array = line_array_mut(doc, line)?;
                let changed = catalog::append_patch_to_array(array, patch);
                if changed {
                    dirty.insert(path);
                }
                Ok(changed)
            }
        }
    }

    pub fn fill_sha256(
        &mut self,
        component: &str,
        line: &str,
        version: &str,
        sha256: &str,
    ) -> Result<bool> {
        match self {
            Self::Catalog { doc, .. } => {
                catalog::fill_sha256(doc, component, line, version, sha256)
            }
            Self::Packages {
                docs,
                components,
                dirty,
                ..
            } => {
                let path = owning_line_path(docs, components, component, line)?;
                let doc = docs.get_mut(&path).expect("刚查到的 source.toml");
                let array = line_array_mut(doc, line)?;
                let changed =
                    catalog::fill_sha256_in_array(array, version, sha256).map_err(|_| {
                        anyhow!("source.toml 里没有 {component}.{line} 的补丁 {version}")
                    })?;
                if changed {
                    dirty.insert(path);
                }
                Ok(changed)
            }
        }
    }

    /// 备份 → 写临时文件 → 用 main 注入的校验复检 → 原子替换。
    /// Package 布局一次可能改多个 `source.toml`（如 php 的每条系列一个文件）。
    pub fn write_back(&self, backup_dir: &Path, validate: &crate::Validate) -> Result<()> {
        match self {
            Self::Catalog { path, doc, .. } => {
                let saved = catalog::backup(path, backup_dir)?;
                let tmp = path.with_extension("toml.tmp");
                catalog::write(&tmp, doc)
                    .with_context(|| format!("写临时文件失败: {}", tmp.display()))?;
                if let Err(err) = validate(&tmp) {
                    let _ = fs::remove_file(&tmp);
                    return Err(err.context(format!(
                        "复检 {} 失败，保留原文件；备份在 {}",
                        path.display(),
                        saved.display()
                    )));
                }
                fs::rename(&tmp, path).with_context(|| format!("替换不了 {}", path.display()))?;
                println!("已备份: {}", saved.display());
                println!("已写入: {}", path.display());
                Ok(())
            }
            Self::Packages { docs, dirty, .. } => {
                if dirty.is_empty() {
                    return Ok(());
                }
                let mut prepared: Vec<(PathBuf, PathBuf, PathBuf)> = Vec::new();
                let result = (|| -> Result<()> {
                    for path in dirty {
                        let doc = docs.get(path).expect("dirty source.toml 在文档表里");
                        let stem = path
                            .parent()
                            .and_then(|parent| parent.file_name())
                            .and_then(|name| name.to_str())
                            .unwrap_or("package");
                        let suffix = format!("{stem}_source.toml");
                        let saved = catalog::backup_named(path, backup_dir, &suffix)?;
                        let tmp = path.with_extension("toml.tmp");
                        if let Err(err) = catalog::write(&tmp, doc) {
                            let _ = fs::remove_file(&tmp);
                            return Err(err);
                        }
                        prepared.push((path.clone(), saved, tmp));
                    }
                    for (path, saved, tmp) in &prepared {
                        if let Err(err) = validate(tmp) {
                            for (_, _, tmp) in &prepared {
                                let _ = fs::remove_file(tmp);
                            }
                            return Err(err.context(format!(
                                "复检 {} 失败，保留原文件；备份在 {}",
                                path.display(),
                                saved.display()
                            )));
                        }
                    }
                    for (path, _, tmp) in &prepared {
                        fs::rename(tmp, path)
                            .with_context(|| format!("替换不了 {}", path.display()))?;
                    }
                    Ok(())
                })();
                if let Err(err) = result {
                    for (_, _, tmp) in &prepared {
                        let _ = fs::remove_file(tmp);
                    }
                    return Err(err);
                }
                for (path, saved, _) in &prepared {
                    println!("已备份: {}", saved.display());
                    println!("已写入: {}", path.display());
                }
                Ok(())
            }
        }
    }
}

fn read_source(path: &Path) -> Result<DocumentMut> {
    let text = fs::read_to_string(path).with_context(|| format!("读不到 {}", path.display()))?;
    text.parse::<DocumentMut>()
        .with_context(|| format!("{} 不是合法的 source.toml", path.display()))
}

fn versions_table(doc: &DocumentMut) -> Option<&Table> {
    doc.get("versions").and_then(Item::as_table)
}

fn upstream_table(doc: &DocumentMut) -> Option<&Table> {
    doc.get("upstream").and_then(Item::as_table)
}

fn line_array<'a>(doc: &'a DocumentMut, line: &str) -> Option<&'a Array> {
    versions_table(doc)?
        .get(line)?
        .as_table()?
        .get("artifacts")?
        .as_array()
}

fn line_array_mut<'a>(doc: &'a mut DocumentMut, line: &str) -> Result<&'a mut Array> {
    doc.get_mut("versions")
        .and_then(Item::as_table_mut)
        .and_then(|table| table.get_mut(line))
        .and_then(Item::as_table_mut)
        .and_then(|table| table.get_mut("artifacts"))
        .and_then(Item::as_array_mut)
        .with_context(|| format!("source.toml 里没有 {line} 线或 artifacts 数组"))
}

fn owning_line_path(
    docs: &BTreeMap<PathBuf, DocumentMut>,
    components: &BTreeMap<String, Vec<PathBuf>>,
    component: &str,
    line: &str,
) -> Result<PathBuf> {
    let paths = components
        .get(component)
        .ok_or_else(|| anyhow!("source 索引里没有组件 {component}"))?;
    let mut found = None;
    for path in paths {
        let Some(doc) = docs.get(path) else {
            continue;
        };
        if line_array(doc, line).is_some() {
            if found.is_some() {
                bail!("多个 source.toml 声明了 {component} 的 {line} 线");
            }
            found = Some(path.clone());
        }
    }
    found.ok_or_else(|| anyhow!("source.toml 里没有 {component} 的 {line} 线"))
}

fn script_from_table(component: &str, table: &Table, path: &Path) -> Result<Script> {
    let required = |key: &str| -> Result<String> {
        table
            .get(key)
            .and_then(Item::as_str)
            .map(str::to_owned)
            .with_context(|| {
                format!(
                    "{}: source.toml 的 [upstream] 缺少字符串字段 {key}",
                    path.display()
                )
            })
    };
    let optional = |key: &str| -> Result<Option<String>> {
        match table.get(key) {
            None => Ok(None),
            Some(item) => item
                .as_str()
                .map(|text| Some(text.to_owned()))
                .with_context(|| {
                    format!(
                        "{}: source.toml 的 [upstream].{key} 必须是字符串",
                        path.display()
                    )
                }),
        }
    };
    let url = required("url")?;
    let link = required("link")?;
    let version = optional("version")?;
    let join = optional("join")?;
    Script::from_upstream(component, &url, &link, version.as_deref(), join)
        .with_context(|| format!("解析 {} 的 [upstream] 失败", path.display()))
}

#[cfg(test)]
mod tests {
    use super::*;

    fn temp_dir(name: &str) -> PathBuf {
        let dir = std::env::temp_dir().join(format!(
            "phprt-upstream-store-{name}-{}-{}",
            std::process::id(),
            std::time::SystemTime::now()
                .duration_since(std::time::UNIX_EPOCH)
                .unwrap()
                .as_nanos()
        ));
        let _ = fs::remove_dir_all(&dir);
        fs::create_dir_all(&dir).unwrap();
        dir
    }

    fn write_source(dir: &Path, name: &str, text: &str) -> PathBuf {
        let path = dir.join(name).join("source.toml");
        fs::create_dir_all(path.parent().unwrap()).unwrap();
        fs::write(&path, text).unwrap();
        path
    }

    #[test]
    fn source_backend_updates_one_of_multiple_files_and_keeps_upstream() {
        let dir = temp_dir("edit");
        let p85 = write_source(
            &dir,
            "php-8.5",
            r#"# php 8.5
[versions."8.5"]
artifacts = [
  { version = "8.5.13", url = "https://x/php-8.5.13.tar.gz", sha256 = "old" },
]

[upstream]
url = "https://x/releases?version={line}"
link = "\"filename\":\"(?P<link>php-[0-9.]+\\.tar\\.gz)\""
version = "php-(?P<version>[0-9]+(?:\\.[0-9]+)*)\\.tar\\.gz"
join = "https://x/{link}"
"#,
        );
        let p86 = write_source(
            &dir,
            "php-8.6",
            r#"[versions."8.6"]
artifacts = [
  { version = "8.6.0", url = "https://x/php-8.6.0.tar.gz", sha256 = "old86" },
]
"#,
        );
        let files = vec![
            SourceTarget {
                component: "php".to_owned(),
                path: p86.clone(),
            },
            SourceTarget {
                component: "php".to_owned(),
                path: p85.clone(),
            },
        ];
        let mut backend = Backend::load(&Origin::Packages { files }).unwrap();
        assert_eq!(backend.components(), ["php"]);
        assert_eq!(backend.lines("php").unwrap(), ["8.5", "8.6"]);
        assert_eq!(backend.max_version("php", "8.5").as_deref(), Some("8.5.13"));
        assert_eq!(backend.max_version("php", "8.6").as_deref(), Some("8.6.0"));
        assert!(backend.script("php").unwrap().url.contains("{line}"));

        let inserted = backend
            .append_patch(
                "php",
                "8.5",
                &Patch {
                    version: "8.5.14".into(),
                    url: "https://x/php-8.5.14.tar.gz".into(),
                    sha256: "new".into(),
                },
            )
            .unwrap();
        assert!(inserted);
        assert_eq!(backend.max_version("php", "8.5").as_deref(), Some("8.5.14"));
        assert_eq!(backend.max_version("php", "8.6").as_deref(), Some("8.6.0"));
        // 同一版本再来一次不重复写。
        let again = backend
            .append_patch(
                "php",
                "8.5",
                &Patch {
                    version: "8.5.14".into(),
                    url: "https://x/php-8.5.14.tar.gz".into(),
                    sha256: "new".into(),
                },
            )
            .unwrap();
        assert!(!again);

        let backups = dir.join("backups");
        let validate: Box<crate::Validate> = Box::new(|path| {
            let text = fs::read_to_string(path)?;
            let doc = text.parse::<DocumentMut>()?;
            assert!(doc.get("versions").is_some());
            Ok(())
        });
        backend.write_back(&backups, &*validate).unwrap();

        let text = fs::read_to_string(&p85).unwrap();
        assert!(text.starts_with("# php 8.5"));
        assert!(
            text.contains(
                "{ version = \"8.5.14\", url = \"https://x/php-8.5.14.tar.gz\", sha256 = \"new\" }"
            ),
            "{text}"
        );
        assert!(text.contains("[upstream]"), "{text}");
        let p86_text = fs::read_to_string(&p86).unwrap();
        assert!(!p86_text.contains("8.5.14"), "{p86_text}");
        assert!(p86_text.contains("8.6.0"), "{p86_text}");
        let entries: Vec<_> = fs::read_dir(&backups).unwrap().collect();
        assert_eq!(entries.len(), 1);
        assert!(
            entries[0]
                .as_ref()
                .unwrap()
                .file_name()
                .to_string_lossy()
                .ends_with("_php-8.5_source.toml")
        );
        let _ = fs::remove_dir_all(&dir);
    }

    #[test]
    fn source_backend_skips_missing_upstream_and_reports_missing_lines() {
        let dir = temp_dir("missing");
        let path = write_source(
            &dir,
            "go",
            r#"[versions."1.27"]
artifacts = [
  { version = "1.27.4", url = "https://x/go1.27.4.tar.gz", sha256 = "old" },
]
"#,
        );
        let mut backend = Backend::load(&Origin::Packages {
            files: vec![SourceTarget {
                component: "go".to_owned(),
                path,
            }],
        })
        .unwrap();
        let err = backend.script("go").unwrap_err().to_string();
        assert!(err.contains("没有 [upstream]"), "{err}");
        let err = backend
            .append_patch(
                "go",
                "1.28",
                &Patch {
                    version: "1.28.0".into(),
                    url: "u".into(),
                    sha256: "s".into(),
                },
            )
            .unwrap_err()
            .to_string();
        assert!(err.contains("没有 go 的 1.28 线"), "{err}");
        let _ = fs::remove_dir_all(&dir);
    }

    #[test]
    fn source_backend_fill_sha256_and_missing_list() {
        let dir = temp_dir("fill");
        let path = write_source(
            &dir,
            "demo",
            r#"[versions."1.0"]
artifacts = [
  { version = "1.0.1", url = "https://x/d-1.0.1.tar.gz" },
]
"#,
        );
        let mut backend = Backend::load(&Origin::Packages {
            files: vec![SourceTarget {
                component: "demo".to_owned(),
                path: path.clone(),
            }],
        })
        .unwrap();
        assert_eq!(
            backend.missing_sha256(),
            [(
                "demo".to_owned(),
                "1.0".to_owned(),
                "1.0.1".to_owned(),
                "https://x/d-1.0.1.tar.gz".to_owned()
            )]
        );
        assert!(backend.fill_sha256("demo", "1.0", "1.0.1", "abc").unwrap());
        assert!(backend.missing_sha256().is_empty());
        let validate: Box<crate::Validate> = Box::new(|path| {
            let text = fs::read_to_string(path)?;
            text.parse::<DocumentMut>()?;
            Ok(())
        });
        backend
            .write_back(&dir.join("backups"), &*validate)
            .unwrap();
        assert!(
            fs::read_to_string(&path)
                .unwrap()
                .contains("sha256 = \"abc\"")
        );
        let _ = fs::remove_dir_all(&dir);
    }
}
