//! `install --type=runtime-lib <包>[@线]`：不带产品，把一个依赖库及其闭包装进 opt。
//!
//! 只写 opt 条目（含 `build.json`），不建安装树、不写 state / marker、不生成入口。
//! 版本：`@线` > Platform Bundle `[deps]`；都没有时报错，不默认取最新线。
//! feature 默认值只取 Platform Bundle `[dep_options]`，和产品构建里的同一个依赖一致。

use std::collections::{BTreeMap, BTreeSet};
use std::path::{Path, PathBuf};

use anyhow::{Result, anyhow, bail};

use crate::bind::{self, BoundLine, SlotChoice};
use crate::catalog::Catalog;
use crate::recipe::{DepSource, Kind, RecipeMeta, Target};

/// 一条 runtime-lib 目标：`<包>[@线]`。
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct LibSpec {
    /// 用户点名的包（recipe 名），不是依赖槽。
    pub package: String,
    /// `@线`；None 表示用 Platform Bundle 的主线。
    pub line: Option<String>,
}

/// 解析 `<包>[@线]`。形态、feature 用 `--dep <包>=...` 写，不写在值里。
pub fn parse(text: &str) -> Result<LibSpec> {
    if text.contains('=') || text.contains(',') {
        let name = text.split(['@', '=', ',']).next().unwrap_or(text);
        bail!(
            "{text} 写法不合法：值只写 <包>[@线]；形态和 feature 用 --dep '{name}=variant:...,feature:[...]'"
        );
    }
    let (package, line) = match text.split_once('@') {
        Some((package, line)) => {
            if line.is_empty() {
                bail!("{text} 的版本线不能为空，写成 {package}@<线>");
            }
            if line.contains('@') {
                bail!("{text} 写法不合法：值只写 <包>[@线]，不写依赖槽");
            }
            (package, Some(line.to_owned()))
        }
        None => (text, None),
    };
    if package.is_empty() {
        bail!("{text} 缺少包名，写成 <包>[@线]");
    }
    Ok(LibSpec {
        package: package.to_owned(),
        line,
    })
}

/// 包对应的依赖槽：provider 包填它声明的槽，其余就是同名槽。
pub fn root_slot(metas: &[RecipeMeta], package: &str) -> String {
    metas
        .iter()
        .find(|meta| meta.kind == Kind::Dep && meta.name == package)
        .and_then(|meta| meta.provider_slot())
        .unwrap_or(package)
        .to_owned()
}

/// 包自己的版本线（catalog 段里的线）。
fn package_lines(catalog: &Catalog, metas: &[RecipeMeta], package: &str) -> Vec<String> {
    catalog
        .lines(bind::section_of(metas, package))
        .map(|lines| lines.keys().cloned().collect())
        .unwrap_or_default()
}

fn choice_for(package: &str, slot: &str, line: &str) -> SlotChoice {
    if package == slot {
        SlotChoice::bare(line)
    } else {
        SlotChoice::named(package, line)
    }
}

/// 根包的版本线：`@线` 优先，其次 Platform Bundle `[deps]` 里这个槽的线（必须指向同一个
/// 包）；都没有时报错并列出可执行的写法，不默认取最新线。
pub fn root_choice(
    spec: &LibSpec,
    usage: &str,
    slot: &str,
    platform_lines: &BTreeMap<String, String>,
    platform_file: &Path,
    catalog: &Catalog,
    metas: &[RecipeMeta],
) -> Result<SlotChoice> {
    let package = spec.package.as_str();
    let lines = package_lines(catalog, metas, package);
    let available = if lines.is_empty() {
        "无".to_owned()
    } else {
        lines.join(", ")
    };
    if let Some(line) = &spec.line {
        if !lines.contains(line) {
            bail!("{package} 没有版本线 {line}（可用：{available}）");
        }
        return Ok(choice_for(package, slot, line));
    }
    if let Some(value) = platform_lines.get(slot) {
        let choice = bind::parse_slot_value(value)?;
        let platform_package = if choice.package.is_empty() {
            bind::default_package(catalog, metas, slot)?
        } else {
            choice.package.clone()
        };
        if platform_package == package {
            return Ok(choice_for(package, slot, &choice.line));
        }
        bail!(
            "{} 的 [deps] 里 {slot} 由 {platform_package}@{} 提供，没有 {package} 包的主线\n  \
             装 {package} 包:            {usage} {package}@<线>（可用：{available}）\n  \
             装 Platform 默认实现:  {usage} {platform_package}@{}",
            platform_file.display(),
            choice.line,
            choice.line
        );
    }
    bail!(
        "{} 的 [deps] 没有配置 {package} 的主线；请写 {usage} {package}@<线>（可用：{available}）",
        platform_file.display()
    )
}

/// 校验 `--dep`：根包只能写形态和 feature（版本只从 `@线` 给）；指向闭包里没有的槽报错。
pub fn check_dep_specs(
    spec: &LibSpec,
    slot: &str,
    dep_specs: &[crate::lock::DepSpec],
    closure: &BTreeSet<String>,
) -> Result<()> {
    for dep in dep_specs {
        if dep.name == slot {
            if dep.version.is_some() || dep.provider.is_some() {
                bail!(
                    "--dep {} 给根包写了版本；版本只从 {}@<线> 给",
                    dep.name,
                    spec.package
                );
            }
            if dep.source.is_some() {
                bail!(
                    "--dep {} 不能给根包写 source:；根包固定由 phprt 构建",
                    dep.name
                );
            }
            continue;
        }
        if !closure.contains(&dep.name) {
            bail!(
                "--dep {} 不在 {} 的依赖闭包里（闭包：{}）；--dep 只约束闭包里的依赖",
                dep.name,
                spec.package,
                closure.iter().cloned().collect::<Vec<_>>().join(", ")
            );
        }
    }
    Ok(())
}

/// 闭包里一个依赖槽的线：`--dep` > Platform Bundle `[deps]` > 唯一可用线。
pub fn closure_choice(
    slot: &str,
    pins: &BTreeMap<String, SlotChoice>,
    platform_lines: &BTreeMap<String, String>,
    catalog: &Catalog,
    metas: &[RecipeMeta],
    notes: &mut Vec<String>,
) -> Result<SlotChoice> {
    if let Some(choice) = pins.get(slot) {
        return Ok(choice.clone());
    }
    if let Some(value) = platform_lines.get(slot) {
        return bind::parse_slot_value(value);
    }
    let package = bind::default_package(catalog, metas, slot)?;
    let lines = catalog
        .lines(bind::section_of(metas, &package))
        .ok_or_else(|| anyhow!("「{slot}」没有可用的版本线"))?;
    if lines.len() == 1 {
        let line = lines.keys().next().expect("刚刚判断只有一条").clone();
        notes.push(format!("{slot} 自动使用唯一可用线 {line}"));
        return Ok(SlotChoice::named(&package, &line));
    }
    bail!(
        "请用 --dep {slot}=<线> 指定版本（可用：{}）",
        lines.keys().cloned().collect::<Vec<_>>().join(", ")
    )
}

/// 把选择解析成绑定 + 补丁；Bundle pin 只取 Platform Bundle 的。
pub fn bind_choice(
    slot: &str,
    choice: &SlotChoice,
    catalog: &Catalog,
    metas: &[RecipeMeta],
    pinned: Option<&str>,
) -> Result<(BoundLine, crate::catalog::Artifact)> {
    let resolved = bind::resolve_choice(catalog, metas, slot, choice)
        .map_err(|err| anyhow!("{slot} 的版本线不合法：{err}"))?;
    let artifact = match pinned {
        Some(version) => catalog
            .artifact_for(&resolved.catalog, &resolved.line, version)
            .ok_or_else(|| {
                anyhow!(
                    "{slot} 的 pin {version} 不在 catalog（{} 线 {}）",
                    resolved.catalog,
                    resolved.line
                )
            })?,
        None => catalog
            .get(&resolved.catalog, &resolved.line)
            .ok_or_else(|| anyhow!("{slot} {} 在 catalog 里没有补丁", resolved.line))?
            .clone(),
    };
    let virtual_line = resolved
        .provides
        .iter()
        .max()
        .cloned()
        .unwrap_or_else(|| resolved.line.clone());
    Ok((
        BoundLine {
            package: resolved.package,
            line: resolved.line,
            virtual_line,
        },
        artifact,
    ))
}

/// 一个 dep 目标当前激活的 needs 槽（base + 启用 feature 的 needs），只留 managed。
pub fn active_slots(
    target: &Target,
    enabled: &[String],
    sources: &BTreeMap<String, DepSource>,
) -> Vec<String> {
    crate::behavior::effective_needs(target, None, Some(enabled))
        .into_iter()
        .map(|need| need.slot().to_owned())
        .filter(|slot| {
            sources.get(slot).copied().unwrap_or(DepSource::Managed) == DepSource::Managed
        })
        .collect()
}

/// 安装后检查的一条违规。
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Violation {
    pub file: PathBuf,
    pub message: String,
}

/// 一个前缀的检查结果。
#[derive(Debug, Default)]
pub struct CheckReport {
    pub violations: Vec<Violation>,
    /// 解析到系统目录的库：文件 -> SONAME -> 路径。
    pub system: BTreeMap<PathBuf, Vec<(String, String)>>,
    pub files: usize,
}

/// 本次闭包里的一个 dep 前缀。
pub struct ClosurePrefix {
    pub name: String,
    pub prefix: PathBuf,
}

/// 前缀下提供的 SONAME -> 依赖名（扫 lib / lib64 里的 `.so*`）。
pub fn providers(closure: &[ClosurePrefix]) -> BTreeMap<String, String> {
    let mut out = BTreeMap::new();
    for item in closure {
        for dir in lib_dirs(&item.prefix) {
            let Ok(entries) = std::fs::read_dir(&dir) else {
                continue;
            };
            for entry in entries.flatten() {
                let path = entry.path();
                if !path.to_string_lossy().contains(".so") || !crate::elf::is_elf(&path) {
                    continue;
                }
                let soname = crate::elf::read(&path)
                    .and_then(|info| info.soname)
                    .unwrap_or_else(|| {
                        path.file_name()
                            .map(|name| name.to_string_lossy().into_owned())
                            .unwrap_or_default()
                    });
                out.entry(soname).or_insert_with(|| item.name.clone());
            }
        }
    }
    out
}

fn lib_dirs(prefix: &Path) -> Vec<PathBuf> {
    ["lib", "lib64"]
        .iter()
        .map(|dir| prefix.join(dir))
        .filter(|dir| dir.is_dir())
        .collect()
}

fn prefix_of<'a>(closure: &'a [ClosurePrefix], name: &str) -> Option<&'a Path> {
    closure
        .iter()
        .find(|item| item.name == name)
        .map(|item| item.prefix.as_path())
}

/// shared 变体的检查：对前缀下 lib / lib64 / bin 的每个动态 ELF：
///
/// 1. `DT_RPATH` 含自己的 `lib`（有 `lib64` 时也含）；
/// 2. 没有 `DT_RUNPATH`；
/// 3. `DT_NEEDED` 里由闭包 dep 提供的 SONAME，那个 dep 的 `lib` 在 `DT_RPATH` 里；
/// 4. 清空 `LD_LIBRARY_PATH` 跑 ldd，闭包 dep 提供的 SONAME 解析到该 dep 前缀，
///    `not found` 报错；
/// 5. 解析到系统的库只记录，不报错。
pub fn check_shared(
    own: &ClosurePrefix,
    closure: &[ClosurePrefix],
    providers: &BTreeMap<String, String>,
) -> Result<CheckReport> {
    let mut report = CheckReport::default();
    let own_dirs: Vec<String> = lib_dirs(&own.prefix)
        .iter()
        .map(|dir| dir.display().to_string())
        .collect();
    let mut files = Vec::new();
    for dir in ["lib", "lib64", "bin"] {
        crate::build::collect_elf_files(&own.prefix.join(dir), &mut files)?;
    }
    for path in files {
        let Some(info) = crate::elf::read(&path) else {
            continue;
        };
        // 静态库、目标文件、没有动态段的可执行文件都不查。
        if info.needed.is_empty() && info.soname.is_none() && info.interp.is_none() {
            continue;
        }
        report.files += 1;
        let mut push = |message: String| {
            report.violations.push(Violation {
                file: path.clone(),
                message,
            });
        };
        if !info.runpath.is_empty() {
            push(format!(
                "有 DT_RUNPATH {}（应为 DT_RPATH，构建绕过了 --disable-new-dtags）",
                info.runpath.join(":")
            ));
        }
        for dir in &own_dirs {
            if !info.rpath.iter().any(|item| item == dir) {
                push(format!(
                    "DT_RPATH 缺自己的目录 {dir}（实际：{}）",
                    if info.rpath.is_empty() {
                        "无".to_owned()
                    } else {
                        info.rpath.join(":")
                    }
                ));
            }
        }
        for needed in &info.needed {
            let Some(provider) = providers.get(needed) else {
                continue;
            };
            let Some(prefix) = prefix_of(closure, provider) else {
                continue;
            };
            let want = prefix.join("lib").display().to_string();
            let want64 = prefix.join("lib64").display().to_string();
            if !info
                .rpath
                .iter()
                .any(|item| *item == want || *item == want64)
            {
                push(format!(
                    "DT_NEEDED {needed} 由 dep {provider} 提供，但 DT_RPATH 缺 {want}"
                ));
            }
        }
        let Some(resolved) = crate::build::ldd_resolution(&path)? else {
            continue;
        };
        let mut system = Vec::new();
        for (soname, target) in &resolved {
            if target == "not found" {
                push(format!("ldd: {soname} => not found"));
                continue;
            }
            match providers.get(soname) {
                Some(provider) => {
                    let Some(prefix) = prefix_of(closure, provider) else {
                        continue;
                    };
                    if !Path::new(target).starts_with(prefix) {
                        push(format!(
                            "ldd: {soname} 解析到 {target}，应在 dep {provider} 的 {}",
                            prefix.display()
                        ));
                    }
                }
                None => {
                    if !closure
                        .iter()
                        .any(|item| Path::new(target).starts_with(&item.prefix))
                    {
                        system.push((soname.clone(), target.clone()));
                    }
                }
            }
        }
        if !system.is_empty() {
            report.system.insert(path.clone(), system);
        }
    }
    Ok(report)
}

/// static 变体的检查：前缀里有 `.a`，没有 `.so`。
pub fn check_static(own: &ClosurePrefix) -> Vec<Violation> {
    let mut has_archive = false;
    let mut out = Vec::new();
    for dir in lib_dirs(&own.prefix) {
        let Ok(entries) = std::fs::read_dir(&dir) else {
            continue;
        };
        for entry in entries.flatten() {
            let path = entry.path();
            let name = path
                .file_name()
                .map(|name| name.to_string_lossy().into_owned())
                .unwrap_or_default();
            if name.ends_with(".a") {
                has_archive = true;
            }
            if name.contains(".so") {
                out.push(Violation {
                    file: path.clone(),
                    message: "static 变体里不应有共享库".to_owned(),
                });
            }
        }
    }
    if !has_archive {
        out.push(Violation {
            file: own.prefix.clone(),
            message: "static 变体里没有 .a".to_owned(),
        });
    }
    out
}

/// `--type=runtime-lib` 的目标必须是 dep 包；不是时按 packages 里实际有的东西给出可执行的写法。
pub fn ensure_dep(
    metas: &[RecipeMeta],
    products: &BTreeSet<String>,
    spec: &LibSpec,
    command: &str,
) -> Result<()> {
    let name = spec.package.as_str();
    if metas
        .iter()
        .any(|meta| meta.kind == Kind::Dep && meta.name == name)
    {
        return Ok(());
    }
    let shown = match &spec.line {
        Some(line) => format!("{name}@{line}"),
        None => name.to_owned(),
    };
    if products.contains(name) {
        bail!("{name} 是产品，不是依赖库；去掉 --type=runtime-lib：phprt {command} {name}@<系列>");
    }
    let providers: Vec<&str> = metas
        .iter()
        .filter(|meta| meta.kind == Kind::Dep && meta.provider_slot() == Some(name))
        .map(|meta| meta.name.as_str())
        .collect();
    if !providers.is_empty() {
        let lines: Vec<String> = providers
            .iter()
            .map(|package| format!("  phprt {command} --type=runtime-lib {package}@<线>"))
            .collect();
        bail!(
            "{name} 是依赖槽，不是包；--type=runtime-lib 只写包名。提供 {name} 的包：\n{}",
            lines.join("\n")
        );
    }
    if metas
        .iter()
        .any(|meta| meta.kind == Kind::Component && meta.name == name)
    {
        bail!("{name} 是组件，不是依赖库；组件用 phprt add <产品>@<系列> {name}");
    }
    bail!("没有依赖库 {shown}（packages/dep 里没有这个包）")
}

/// `--runtime-lib` 的包必须是 dep 包；报错写法同 `--type=runtime-lib`，提示里给 `--runtime-lib`。
pub fn ensure_runtime_lib(
    metas: &[RecipeMeta],
    products: &BTreeSet<String>,
    spec: &LibSpec,
    command: &str,
) -> Result<()> {
    ensure_dep(metas, products, spec, command).map_err(|err| {
        anyhow!(
            "--runtime-lib {}: {}",
            spec.package,
            err.to_string()
                .replace("--type=runtime-lib 只写包名", "--runtime-lib 只写包名")
                .replace(
                    &format!("phprt {command} --type=runtime-lib "),
                    "--runtime-lib "
                )
                .replace("去掉 --type=runtime-lib：", "产品不能作为运行时库：")
        )
    })
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn parses_package_and_line() {
        assert_eq!(
            parse("lmdb").unwrap(),
            LibSpec {
                package: "lmdb".into(),
                line: None
            }
        );
        assert_eq!(parse("lmdb@0.9").unwrap().line.as_deref(), Some("0.9"));
    }

    #[test]
    fn rejects_bad_specs() {
        assert!(parse("").is_err());
        assert!(parse("lmdb@").is_err());
        assert!(parse("lmdb@0.9=variant:static").is_err());
        assert!(parse("tirpc@libtirpc@1.3").is_err());
    }

    #[test]
    fn dep_specs_cannot_version_root_or_target_outside_closure() {
        let spec = parse("libvips@8.19").unwrap();
        let closure: BTreeSet<String> = ["libvips", "glib"].iter().map(|s| s.to_string()).collect();
        let dep = |name: &str| crate::lock::DepSpec {
            name: name.to_owned(),
            version: Some("1".into()),
            ..Default::default()
        };
        let err = check_dep_specs(&spec, "libvips", &[dep("libvips")], &closure)
            .unwrap_err()
            .to_string();
        assert!(err.contains("版本只从 libvips@<线> 给"), "{err}");
        let variant = crate::lock::DepSpec {
            name: "libvips".into(),
            variant: Some("static".into()),
            ..Default::default()
        };
        assert!(check_dep_specs(&spec, "libvips", &[variant], &closure).is_ok());
        let err = check_dep_specs(&spec, "libvips", &[dep("openssl")], &closure)
            .unwrap_err()
            .to_string();
        assert!(err.contains("不在 libvips 的依赖闭包里"), "{err}");
        assert!(check_dep_specs(&spec, "libvips", &[dep("glib")], &closure).is_ok());
    }
}
