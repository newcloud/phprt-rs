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

/// 解析 `<包>[@线]`（`--type=runtime-lib` 的目标）。根库的 feature、形态用 `--feature` /
/// `--lib-variant` 写，不写在值里。
pub fn parse(text: &str) -> Result<LibSpec> {
    if text.contains('=') || text.contains(',') {
        bail!(
            "{text} 写法不合法：值只写 <包>[@线]；根库 feature 用 --feature，形态用 --lib-variant"
        );
    }
    parse_target(text)
}

fn parse_target(text: &str) -> Result<LibSpec> {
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

/// 产品命令里一条 `--runtime-lib`：`<包>[@线][=feature:[...],deps-variant:shared|static]`。
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct RuntimeLibValue {
    pub spec: LibSpec,
    /// 根库 feature 表达式；空表示没写。
    pub features: Vec<String>,
    /// 根库闭包里 runtime-lib 独有依赖的形态；None 表示没写（默认 shared）。
    pub deps_variant: Option<crate::variant::Variant>,
}

/// 解析产品命令的 `--runtime-lib` 值。值上只能写 `feature:` 和 `deps-variant:`，其他属性
/// 按原因报错。
pub fn parse_runtime_lib(text: &str) -> Result<RuntimeLibValue> {
    let (head, attrs) = match text.split_once('=') {
        Some((head, attrs)) => (head, Some(attrs)),
        None => (text, None),
    };
    if head.contains(',') {
        bail!("{text} 写法不合法：属性写在 = 后面，如 '<包>@<线>=feature:[...]'");
    }
    let spec = parse_target(head)?;
    let mut out = RuntimeLibValue {
        spec,
        features: Vec::new(),
        deps_variant: None,
    };
    let Some(attrs) = attrs else {
        return Ok(out);
    };
    if attrs.trim().is_empty() {
        bail!("{text} 的 = 后面没有属性");
    }
    let mut seen = BTreeSet::new();
    for item in crate::recipe::split_top(attrs, ',')? {
        let item = item.trim();
        let (key, value) = item
            .split_once(':')
            .ok_or_else(|| anyhow!("{text} 的属性 {item} 写法不合法，写成 键:值"))?;
        if !seen.insert(key.to_owned()) {
            bail!("{text} 里重复写了 {key}:");
        }
        match key {
            "feature" => {
                let inner = value
                    .strip_prefix('[')
                    .and_then(|rest| rest.strip_suffix(']'))
                    .ok_or_else(|| anyhow!("{text} 的 feature: 写成 feature:[名字,-名字]"))?;
                let items: Vec<String> = inner
                    .split(',')
                    .map(|item| item.trim().to_owned())
                    .filter(|item| !item.is_empty())
                    .collect();
                let expr = crate::spec::FeatureExpr::from_list(&items)
                    .map_err(|err| anyhow!("{text} 的 feature: 不合法：{err}"))?;
                out.features = expr.to_tokens();
            }
            "deps-variant" => {
                out.deps_variant =
                    Some(crate::variant::Variant::parse(value).ok_or_else(|| {
                        anyhow!("{text} 的 deps-variant:{value} 不合法，只能是 shared 或 static")
                    })?);
            }
            "version" => bail!(
                "{text}: version: 和 @线 重复，版本写在 {}@<线>",
                out.spec.package
            ),
            "lib-variant" | "variant" => bail!(
                "{text}: {key}: 不能写；和产品一起装的运行时库固定 shared（dlopen 只能加载 .so）"
            ),
            "source" => bail!("{text}: source: 不能写；运行时库必须由 phprt 构建"),
            "provider" => bail!("{text}: provider: 不能写；值本身就是包名"),
            "dep" => {
                bail!("{text}: dep: 不能写；闭包和产品一起求解，一个依赖只有一个结果，约束写 --dep")
            }
            other => bail!(
                "{text}: 不认识的属性 {other}:；--runtime-lib 的值上只能写 feature: 和 deps-variant:"
            ),
        }
    }
    Ok(out)
}

/// 把 [`RuntimeLibValue`] 写回 `--runtime-lib` 的值（scheme 导出用）。
pub fn render_runtime_lib(
    package: &str,
    line: &str,
    features: &[String],
    deps_variant: Option<crate::variant::Variant>,
) -> String {
    let mut out = package.to_owned();
    if !line.is_empty() {
        out.push('@');
        out.push_str(line);
    }
    let mut attrs = Vec::new();
    if !features.is_empty() {
        attrs.push(format!("feature:[{}]", features.join(",")));
    }
    if let Some(variant) = deps_variant {
        attrs.push(format!("deps-variant:{variant}"));
    }
    if !attrs.is_empty() {
        out.push('=');
        out.push_str(&attrs.join(","));
    }
    out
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

/// `--dep` 只写根库的依赖；写根库自己时报错并给出根库配置的写法。
pub fn reject_root_dep(
    spec: &LibSpec,
    slot: &str,
    dep_specs: &[crate::lock::DepSpec],
) -> Result<()> {
    if let Some(dep) = dep_specs.iter().find(|dep| dep.name == slot) {
        let package = &spec.package;
        bail!(
            "--dep {} 写的是本次安装的库本身；根库的配置不写在 --dep 里：\n  \
             版本:     phprt install --type=runtime-lib {package}@<线>\n  \
             feature:  --feature <名字>[,-名字]\n  \
             形态:     --lib-variant shared|static\n\
             --dep 只写 {package} 的依赖",
            dep.name
        );
    }
    Ok(())
}

/// `--feature` 的值：逗号分隔或重复写，空项忽略。
pub fn parse_features(values: &[String]) -> Vec<String> {
    values
        .iter()
        .flat_map(|value| value.split(','))
        .map(str::trim)
        .filter(|item| !item.is_empty())
        .map(str::to_owned)
        .collect()
}

/// 校验 `--dep` 指向的槽都在闭包里。
pub fn check_dep_specs(
    spec: &LibSpec,
    slot: &str,
    dep_specs: &[crate::lock::DepSpec],
    closure: &BTreeSet<String>,
) -> Result<()> {
    for dep in dep_specs {
        if dep.name == slot {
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

/// 动态 ELF 的检查：对前缀下 `dirs`（shared 变体是 lib / lib64 / bin，static 变体只有 bin）
/// 的每个动态 ELF：
///
/// 1. `DT_RPATH` 含自己的 `lib`（有 `lib64` 时也含）；
/// 2. 没有 `DT_RUNPATH`；
/// 3. `DT_NEEDED` 里由闭包 dep 提供的 SONAME，那个 dep 的 `lib` 在 `DT_RPATH` 里；
/// 4. 清空 `LD_LIBRARY_PATH` 跑 ldd，闭包 dep 提供的 SONAME 解析到该 dep 前缀，
///    `not found` 报错；
/// 5. 解析到系统的库只记录，不报错。
pub fn check_dynamic(
    own: &ClosurePrefix,
    dirs: &[&str],
    closure: &[ClosurePrefix],
    providers: &BTreeMap<String, String>,
) -> Result<CheckReport> {
    let mut report = CheckReport::default();
    let own_dirs: Vec<String> = lib_dirs(&own.prefix)
        .iter()
        .map(|dir| dir.display().to_string())
        .collect();
    let mut files = Vec::new();
    for dir in dirs {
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

/// static 变体的检查：`lib` / `lib64` 里有 `.a`，没有 `.so`（`bin` 由 [`check_dynamic`] 查）。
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

/// 报错里给出的写法：单独装（`phprt <命令> --type=runtime-lib`）还是和产品一起装（`--runtime-lib`）。
pub enum LibUsage<'a> {
    Standalone { command: &'a str },
    WithProduct,
}

impl LibUsage<'_> {
    fn flag(&self) -> &'static str {
        match self {
            LibUsage::Standalone { .. } => "--type=runtime-lib",
            LibUsage::WithProduct => "--runtime-lib",
        }
    }

    fn write(&self, package: &str) -> String {
        match self {
            LibUsage::Standalone { command } => {
                format!("phprt {command} --type=runtime-lib {package}@<线>")
            }
            LibUsage::WithProduct => format!("--runtime-lib {package}@<线>"),
        }
    }
}

/// `--type=runtime-lib` / `--runtime-lib` 的目标必须是 dep 包；不是时按 packages 里实际有的
/// 东西给出可执行的写法。
pub fn ensure_dep(
    metas: &[RecipeMeta],
    products: &BTreeSet<String>,
    spec: &LibSpec,
    usage: &LibUsage,
) -> Result<()> {
    let name = spec.package.as_str();
    if metas
        .iter()
        .any(|meta| meta.kind == Kind::Dep && meta.name == name)
    {
        return Ok(());
    }
    let prefix = match usage {
        LibUsage::Standalone { .. } => String::new(),
        LibUsage::WithProduct => format!("--runtime-lib {name}: "),
    };
    let shown = match &spec.line {
        Some(line) => format!("{name}@{line}"),
        None => name.to_owned(),
    };
    if products.contains(name) {
        match usage {
            LibUsage::Standalone { command } => bail!(
                "{name} 是产品，不是依赖库；去掉 --type=runtime-lib：phprt {command} {name}@<系列>"
            ),
            LibUsage::WithProduct => bail!("{prefix}{name} 是产品，产品不能作为运行时库"),
        }
    }
    let providers: Vec<&str> = metas
        .iter()
        .filter(|meta| meta.kind == Kind::Dep && meta.provider_slot() == Some(name))
        .map(|meta| meta.name.as_str())
        .collect();
    if !providers.is_empty() {
        let lines: Vec<String> = providers
            .iter()
            .map(|package| format!("  {}", usage.write(package)))
            .collect();
        bail!(
            "{prefix}{name} 是依赖槽，不是包；{} 只写包名。提供 {name} 的包：\n{}",
            usage.flag(),
            lines.join("\n")
        );
    }
    if metas
        .iter()
        .any(|meta| meta.kind == Kind::Component && meta.name == name)
    {
        bail!("{prefix}{name} 是组件，不是依赖库；组件用 phprt add <产品>@<系列> {name}");
    }
    bail!("{prefix}没有依赖库 {shown}（packages/dep 里没有这个包）")
}

/// 闭包里 static 依赖的归档名对应的 SONAME 前缀：`libz.a` -> `libz.so`。
pub fn static_sonames(closure: &[ClosurePrefix]) -> BTreeMap<String, String> {
    let mut out = BTreeMap::new();
    for item in closure {
        for dir in lib_dirs(&item.prefix) {
            let Ok(entries) = std::fs::read_dir(&dir) else {
                continue;
            };
            for entry in entries.flatten() {
                let name = entry.file_name().to_string_lossy().into_owned();
                if let Some(stem) = name.strip_suffix(".a") {
                    out.insert(format!("{stem}.so"), item.name.clone());
                }
            }
        }
    }
    out
}

/// 闭包里 static 依赖应已链进产物：它的 SONAME 出现在 `DT_NEEDED` 里说明上游绕过 opt 的
/// `.a` 去链了别处（通常是系统）的共享库。
pub fn check_static_needed(
    own: &ClosurePrefix,
    statics: &BTreeMap<String, String>,
) -> Result<Vec<Violation>> {
    let mut files = Vec::new();
    for dir in ["lib", "lib64", "bin"] {
        crate::build::collect_elf_files(&own.prefix.join(dir), &mut files)?;
    }
    let mut out = Vec::new();
    for path in files {
        let Some(info) = crate::elf::read(&path) else {
            continue;
        };
        for needed in &info.needed {
            let matched = statics
                .iter()
                .find(|(stem, _)| needed == *stem || needed.starts_with(&format!("{stem}.")));
            if let Some((_, dep)) = matched {
                out.push(Violation {
                    file: path.clone(),
                    message: format!(
                        "DT_NEEDED {needed}：dep {dep} 是 static，应已链进产物，实际链了共享库"
                    ),
                });
            }
        }
    }
    Ok(out)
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
    fn parses_runtime_lib_attributes() {
        let value =
            parse_runtime_lib("libvips@8.19=feature:[jpeg,-webp],deps-variant:static").unwrap();
        assert_eq!(value.spec.package, "libvips");
        assert_eq!(value.spec.line.as_deref(), Some("8.19"));
        assert_eq!(value.features, vec!["jpeg", "-webp"]);
        assert_eq!(value.deps_variant, Some(crate::variant::Variant::Static));
        assert_eq!(
            render_runtime_lib("libvips", "8.19", &value.features, value.deps_variant),
            "libvips@8.19=feature:[jpeg,-webp],deps-variant:static"
        );
        assert_eq!(render_runtime_lib("lmdb", "", &[], None), "lmdb");
        for (text, want) in [
            ("libvips@8.19=version:8.19", "和 @线 重复"),
            ("libvips@8.19=lib-variant:static", "固定 shared"),
            ("libvips@8.19=variant:static", "固定 shared"),
            ("libvips@8.19=source:system", "必须由 phprt 构建"),
            ("libvips@8.19=provider:x", "值本身就是包名"),
            ("libvips@8.19=dep:glib[x]", "约束写 --dep"),
            ("libvips@8.19=deps-variant:fat", "只能是 shared 或 static"),
            ("libvips@8.19=x:y", "不认识的属性"),
            ("libvips@8.19=", "没有属性"),
        ] {
            let err = parse_runtime_lib(text).unwrap_err().to_string();
            assert!(err.contains(want), "{text}: {err}");
        }
    }

    #[test]
    fn rejects_bad_specs() {
        assert!(parse("").is_err());
        assert!(parse("lmdb@").is_err());
        assert!(parse("lmdb@0.9=variant:static").is_err());
        assert!(parse("tirpc@libtirpc@1.3").is_err());
    }

    #[test]
    fn dep_specs_cannot_name_root_or_target_outside_closure() {
        let spec = parse("libvips@8.19").unwrap();
        let closure: BTreeSet<String> = ["libvips", "glib"].iter().map(|s| s.to_string()).collect();
        let dep = |name: &str| crate::lock::DepSpec {
            name: name.to_owned(),
            version: Some("1".into()),
            ..Default::default()
        };
        let variant = crate::lock::DepSpec {
            name: "libvips".into(),
            variant: Some("static".into()),
            ..Default::default()
        };
        for root in [dep("libvips"), variant] {
            let err = reject_root_dep(&spec, "libvips", &[root])
                .unwrap_err()
                .to_string();
            assert!(err.contains("写的是本次安装的库本身"), "{err}");
            assert!(err.contains("--lib-variant"), "{err}");
        }
        let err = check_dep_specs(&spec, "libvips", &[dep("openssl")], &closure)
            .unwrap_err()
            .to_string();
        assert!(err.contains("不在 libvips 的依赖闭包里"), "{err}");
        assert!(check_dep_specs(&spec, "libvips", &[dep("glib")], &closure).is_ok());
    }
}
