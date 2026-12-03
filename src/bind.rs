use std::collections::{BTreeMap, BTreeSet};

use anyhow::{Result, bail};

use crate::bundle::Bundle;
use crate::catalog::{Artifact, Catalog};
use crate::lock::EffectivePins;
use crate::recipe::{Kind, RecipeMeta};

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum Source {
    /// CLI 或 state 里显式指定，冲突时必须报错。
    Pinned,
    /// bundle 里的默认线，冲突且只有一个候选时可以自动改。
    Bundle,
    /// 组件只有一条线。
    Single,
    /// 约束求交后自动选出的唯一线。
    Auto,
}

#[derive(Debug, Clone)]
struct Choice {
    choice: SlotChoice,
    source: Source,
}

/// 抽象层的一个选择：依赖槽 -> 具体包 + 包的 catalog 线。
///
/// `package` 为空表示用默认提供者（同名包存在时就是它，否则是唯一候选），
/// 这样 `--dep zlib=1.3` 仍然表示上游 zlib。
#[derive(
    Debug, Clone, Default, PartialEq, Eq, PartialOrd, Ord, serde::Serialize, serde::Deserialize,
)]
pub struct SlotChoice {
    #[serde(default, skip_serializing_if = "String::is_empty")]
    pub package: String,
    pub line: String,
}

impl SlotChoice {
    pub fn bare(line: &str) -> Self {
        Self {
            package: String::new(),
            line: line.to_owned(),
        }
    }

    pub fn named(package: &str, line: &str) -> Self {
        Self {
            package: package.to_owned(),
            line: line.to_owned(),
        }
    }
}

/// 解析后的绑定：依赖槽、具体包、包的线，以及这次实际填的逻辑线。
#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub struct BoundLine {
    pub package: String,
    /// 包在源码段里的线，如 zlib-ng-compat 的 2.3。
    pub line: String,
    /// 依赖槽的逻辑线，如 zlib 的 1.3；非 provider 时等于 `line`。
    pub virtual_line: String,
}

/// 一次求解使用的版本线绑定。
#[derive(Debug, Clone, Default)]
pub struct Bindings {
    /// 依赖槽 -> 选中的具体包；槽（逻辑名）仍然是 `needs` / state 的 key。
    pub lines: BTreeMap<String, BoundLine>,
    pub artifacts: BTreeMap<String, Artifact>,
    pub notes: Vec<String>,
}

/// 解析后的选择：包的线合法、确实能填这个槽，列出它能填的逻辑线。
#[derive(Debug, Clone)]
pub struct ResolvedChoice {
    pub package: String,
    /// 版本来源段（`CATALOG`），构建和下载都用它。
    pub catalog: String,
    pub line: String,
    pub provides: Vec<String>,
}

/// 一个包读哪个 catalog 段；没有同名 dep recipe 时按名字找段。
pub fn section_of<'a>(metas: &'a [RecipeMeta], package: &'a str) -> &'a str {
    metas
        .iter()
        .find(|meta| meta.kind == Kind::Dep && meta.name == package)
        .map(|meta| meta.catalog.as_str())
        .unwrap_or(package)
}

/// 只有源码段、没有同名包的段名（如 `zlib-ng`）；它本身不是依赖槽。
fn only_source_section(metas: &[RecipeMeta], name: &str) -> bool {
    !metas.iter().any(|meta| meta.name == name)
        && metas
            .iter()
            .any(|meta| meta.kind == Kind::Dep && meta.catalog == name)
}

/// 拆开 `包@线`；没有 `@` 时包为空。
pub fn parse_slot_value(value: &str) -> Result<SlotChoice> {
    match value.split_once('@') {
        Some((package, line)) if !package.is_empty() && !line.is_empty() => {
            Ok(SlotChoice::named(package, line))
        }
        Some(_) => bail!("版本线 {value} 写法不合法，应为 包@线"),
        None if !value.is_empty() => Ok(SlotChoice::bare(value)),
        None => bail!("版本线不能为空"),
    }
}

/// 一个依赖槽的默认提供者：同名包存在就用它，否则要求只有一个候选。
pub fn default_package(catalog: &Catalog, metas: &[RecipeMeta], slot: &str) -> Result<String> {
    if catalog.lines(slot).is_some() {
        return Ok(slot.to_owned());
    }
    let candidates: Vec<&str> = metas
        .iter()
        .filter(|meta| {
            meta.kind == Kind::Dep && meta.provides.values().any(|slots| slots.contains_key(slot))
        })
        .map(|meta| meta.name.as_str())
        .collect();
    match candidates.as_slice() {
        [one] => Ok((*one).to_owned()),
        [] => bail!("「{slot}」没有可用的提供者（catalog 和 PROVIDES 里都没有）"),
        _ => bail!(
            "「{slot}」有多个提供者（{}），请写成 包@线",
            candidates.join(", ")
        ),
    }
}

/// 校验一个槽 + 选择，解析成具体包的身份。
pub fn resolve_choice(
    catalog: &Catalog,
    metas: &[RecipeMeta],
    slot: &str,
    choice: &SlotChoice,
) -> Result<ResolvedChoice> {
    if choice.line.is_empty() {
        bail!("{slot} 的版本线不能为空");
    }
    let package = if choice.package.is_empty() {
        default_package(catalog, metas, slot)?
    } else {
        choice.package.clone()
    };
    let dep_meta = metas
        .iter()
        .find(|meta| meta.kind == Kind::Dep && meta.name == package);
    if dep_meta.is_none() && !metas.iter().any(|meta| meta.name == package) {
        let owners: Vec<&str> = metas
            .iter()
            .filter(|meta| meta.kind == Kind::Dep && meta.catalog == package)
            .map(|meta| meta.name.as_str())
            .collect();
        if !owners.is_empty() {
            bail!(
                "「{package}」是源码段名，不是包；填 {slot} 请用 {}",
                owners.join(" / ")
            );
        }
        bail!("「{package}」不是 recipe，不能填 {slot}");
    }
    // 变体包共用别的段；组件 / 产品没有 `CATALOG`，段名就是自己的名字。
    let section = dep_meta
        .map(|meta| meta.catalog.clone())
        .unwrap_or_else(|| package.clone());
    let Some(lines) = catalog.lines(&section) else {
        bail!("「{package}」的源码段 {section} 不在 catalog 里，不能填 {slot}");
    };
    if !lines.contains_key(&choice.line) {
        bail!(
            "「{package}」没有版本线 {}（可用：{}）",
            choice.line,
            lines.keys().cloned().collect::<Vec<_>>().join(", ")
        );
    }
    let provides = dep_meta
        .and_then(|meta| meta.provides.get(&choice.line))
        .and_then(|slots| slots.get(slot))
        .cloned();
    let provides = match provides {
        Some(lines) if !lines.is_empty() => lines,
        Some(_) => bail!("{package} 的 PROVIDES.{}.{slot} 不能为空", choice.line),
        None if package == slot => vec![choice.line.clone()],
        None => {
            if dep_meta.is_none() {
                bail!("{package} 不是 dep recipe");
            }
            bail!(
                "{package} 的线 {} 没有声明能填 {slot}（PROVIDES）",
                choice.line
            );
        }
    };
    Ok(ResolvedChoice {
        package,
        catalog: section,
        line: choice.line.clone(),
        provides,
    })
}

/// 判断一个绑定值在 catalog / PROVIDES 声明下是否可用；用于过滤 stale state。
pub fn usable_choice(
    catalog: &Catalog,
    metas: &[RecipeMeta],
    slot: &str,
    choice: &SlotChoice,
) -> bool {
    resolve_choice(catalog, metas, slot, choice).is_ok()
}

/// 一个名字是不是依赖槽：同名 dep，或任意 provider 声明了这个槽。
pub fn slot_exists(metas: &[RecipeMeta], slot: &str) -> bool {
    metas.iter().any(|meta| {
        meta.kind == Kind::Dep
            && (meta.name == slot || meta.provides.values().any(|slots| slots.contains_key(slot)))
    })
}

/// 一个依赖槽可能出现的逻辑线：同名包的 catalog 线，加上所有 provider 声明。
pub(crate) fn slot_lines(catalog: &Catalog, metas: &[RecipeMeta], slot: &str) -> BTreeSet<String> {
    let mut out: BTreeSet<String> = catalog
        .lines(section_of(metas, slot))
        .map(|lines| lines.keys().cloned().collect())
        .unwrap_or_default();
    for meta in metas.iter().filter(|meta| meta.kind == Kind::Dep) {
        for slots in meta.provides.values() {
            if let Some(lines) = slots.get(slot) {
                out.extend(lines.iter().cloned());
            }
        }
    }
    out
}

pub fn resolve(
    catalog: &Catalog,
    bundle: &Bundle,
    metas: &[RecipeMeta],
    product: &str,
    series: &str,
    selected_components: &[String],
    pins: &EffectivePins,
) -> Result<Bindings> {
    // 1. 显式指定的线必须存在；provider 包不能直接当依赖槽选择。
    for (name, choice) in &pins.lines {
        reject_provider_slot(metas, name)?;
        resolve_choice(catalog, metas, name, choice)
            .map_err(|err| anyhow::anyhow!("{name} 的显式版本线不合法：{err}"))?;
    }

    for (name, line) in &bundle.component_lines {
        let Some(meta) = component_meta(metas, name) else {
            bail!("bundle 里的 {name} 不是组件");
        };
        if line.contains('@') {
            bail!("bundle 里的组件 {name} 不能用 provider 线 {line}");
        }
        if meta.lines.is_empty() {
            if metas
                .iter()
                .any(|meta| meta.kind == Kind::Dep && meta.name == *name)
            {
                bail!(
                    "bundle 里的 {name} 是内置组件，没有自己的版本线；\
                     依赖库 {name} 的默认线请写进 [deps]"
                );
            }
            bail!("bundle 里的 {name} 是内置组件，没有自己的版本线");
        }
        let Some(lines) = catalog.lines(name) else {
            bail!("bundle 里的 {name} 不在 catalog 中");
        };
        if !lines.contains_key(line) {
            bail!(
                "bundle 里的 {name} {line} 不在 catalog（可用：{}）",
                lines.keys().cloned().collect::<Vec<_>>().join(", ")
            );
        }
    }
    for (name, value) in &bundle.dep_lines {
        reject_provider_slot(metas, name)?;
        if !slot_exists(metas, name) {
            if component_meta(metas, name).is_some() {
                bail!("bundle [deps] 里的 {name} 是组件，默认线请写在顶层");
            }
            bail!("bundle [deps] 里的 {name} 不是依赖槽");
        }
        let choice = parse_slot_value(value)
            .map_err(|err| anyhow::anyhow!("bundle [deps] 里的 {name} 不合法：{err}"))?;
        resolve_choice(catalog, metas, name, &choice)
            .map_err(|err| anyhow::anyhow!("bundle [deps] 里的 {name} 不合法：{err}"))?;
    }
    for name in bundle.component_lines.keys() {
        if bundle.dep_lines.contains_key(name) {
            bail!("bundle 里的 {name} 同时写在了顶层和 [deps]");
        }
    }
    let mut defaults: BTreeMap<String, SlotChoice> = bundle
        .component_lines
        .iter()
        .map(|(name, line)| (name.clone(), SlotChoice::bare(line)))
        .collect();
    for (name, value) in &bundle.dep_lines {
        defaults.insert(name.clone(), parse_slot_value(value)?);
    }

    let product_names: BTreeSet<&str> = metas
        .iter()
        .filter(|meta| meta.kind == Kind::Product)
        .map(|meta| meta.name.as_str())
        .collect();

    // 2. 初始选择：pins > bundle > 唯一的线。
    //    槽集合 = catalog 段（排除产品段和只有源码的段）+ 所有 PROVIDES 声明的槽；
    //    provider 包只通过槽进入方案，不把包名当成槽。
    let mut slot_names: BTreeSet<String> = catalog
        .components
        .keys()
        .filter(|name| !product_names.contains(name.as_str()))
        .filter(|name| !only_source_section(metas, name))
        .cloned()
        .collect();
    for meta in metas.iter().filter(|meta| meta.kind == Kind::Dep) {
        for slots in meta.provides.values() {
            slot_names.extend(
                slots
                    .keys()
                    .filter(|slot| !product_names.contains(slot.as_str()))
                    .cloned(),
            );
        }
    }
    let mut choices: BTreeMap<String, Choice> = BTreeMap::new();
    for name in &slot_names {
        // provider 包只通过依赖槽进入方案，不自动绑定成自己的槽。
        if metas
            .iter()
            .any(|meta| meta.kind == Kind::Dep && meta.name == *name && meta.is_provider())
            && !pins.lines.contains_key(name)
            && !defaults.contains_key(name)
        {
            continue;
        }
        let choice = if let Some(choice) = pins.lines.get(name) {
            Some(Choice {
                choice: choice.clone(),
                source: Source::Pinned,
            })
        } else if let Some(choice) = defaults.get(name) {
            Some(Choice {
                choice: choice.clone(),
                source: Source::Bundle,
            })
        } else {
            let package = default_package(catalog, metas, name)?;
            let lines = catalog
                .lines(section_of(metas, &package))
                .expect("默认包一定有 catalog 线");
            if lines.len() == 1 {
                Some(Choice {
                    choice: SlotChoice::named(
                        &package,
                        lines.keys().next().expect("刚刚判断只有一条"),
                    ),
                    source: Source::Single,
                })
            } else {
                None
            }
        };
        if let Some(choice) = choice {
            resolve_choice(catalog, metas, name, &choice.choice).map_err(|err| {
                let source = if choice.source == Source::Pinned {
                    "显式指定"
                } else {
                    "bundle 默认"
                };
                anyhow::anyhow!("{name} 的{source}线不合法：{err}")
            })?;
            choices.insert(name.clone(), choice);
        }
    }

    // 3. 每一条已绑定的线都要满足它自己的产品兼容表。
    // skipped 记录「只有一条线但不支持当前系列」的组件，供第 4 步给出准确报错。
    let mut skipped: BTreeMap<String, String> = BTreeMap::new();
    let mut notes = Vec::new();
    {
        for (name, choice) in choices.clone() {
            let Some(meta) = component_meta_of(metas, product, &name) else {
                continue;
            };
            if meta.lines.is_empty() {
                continue;
            }
            let allowed = allowed_lines(catalog, meta, series);
            if allowed.contains(&choice.choice.line) {
                continue;
            }
            if choice.source == Source::Pinned {
                bail!(
                    "{name} {} 不支持产品 {series}（可用：{}）",
                    choice.choice.line,
                    list(&allowed)
                );
            }
            if choice.source == Source::Single {
                // catalog 里只有一条线的组件会被自动绑定；如果这条线不支持当前
                // 系列，就当作该系列没有这个组件，不加载它的 recipe。
                skipped.insert(name.clone(), choice.choice.line.clone());
                choices.remove(&name);
                continue;
            }
            if choice.source == Source::Bundle {
                bail!(
                    "bundle 里 {name} = {} 不支持产品 {series}（可用：{}）；\
                     改正 bundles/{product}/{series}.toml",
                    choice.choice.line,
                    list(&allowed)
                );
            }
            bail!(
                "{name} {} 不支持产品 {series}（可用：{}）",
                choice.choice.line,
                list(&allowed)
            );
        }
    }

    // 4. 收集被选组件和产品本身对依赖线的约束。未选中的内置组件不参与：
    //    它对应的扩展会被 bundled_disable 关掉，PRODUCT_LINES / PRODUCT_DEP_LINES
    //    描述的是「该扩展被编译时允许哪些线」。
    let product_meta = metas
        .iter()
        .find(|meta| {
            meta.kind == Kind::Product
                && meta.name == product
                && meta.series.as_deref() == Some(series)
        })
        .ok_or_else(|| anyhow::anyhow!("没有找到产品 {product}@{series} 的 recipe 元数据"))?;
    let bundled = product_meta.bundled.clone();
    let considered: Vec<String> = selected_components.to_vec();
    let mut constraints: BTreeMap<String, Vec<Vec<String>>> = BTreeMap::new();

    // 产品自己的版本线可以约束依赖（如 nginx 1.29 允许哪些 OpenSSL / PCRE2）。
    if let Some(line_meta) = product_meta.lines.get(series) {
        for (dep, allowed) in &line_meta.deps {
            if !slot_exists(metas, dep) {
                bail!("产品 {product}@{series} 依赖 {dep}，但没有能填这个槽的 recipe");
            }
            constraints
                .entry(dep.clone())
                .or_default()
                .push(allowed.clone());
        }
    }

    for component_name in &considered {
        let Some(meta) = component_meta_of(metas, product, component_name) else {
            bail!("未知组件 component:{component_name}");
        };
        // 内置组件（如 component:openssl）没有自己的版本线，
        // 用 PRODUCT_LINES 约束同名的依赖库。
        if !meta.product_lines.is_empty() {
            let Some(allowed) = meta.product_lines.get(series) else {
                bail!("component:{component_name} 没有声明产品 {series} 的兼容线");
            };
            if !catalog.components.contains_key(&meta.name) {
                bail!(
                    "component:{component_name} 声明了 PRODUCT_LINES，但 catalog 没有同名组件 {}",
                    meta.name
                );
            }
            constraints
                .entry(meta.name.clone())
                .or_default()
                .push(allowed.clone());
        }
        if !meta.product_dep_lines.is_empty() {
            let Some(deps) = meta.product_dep_lines.get(series) else {
                bail!("component:{component_name} 没有声明产品 {series} 的依赖兼容线");
            };
            for (dep, allowed) in deps {
                if !slot_exists(metas, dep) {
                    bail!(
                        "component:{component_name} 的 PRODUCT_DEP_LINES 引用了没有 recipe 的依赖槽 {dep}"
                    );
                }
                constraints
                    .entry(dep.clone())
                    .or_default()
                    .push(allowed.clone());
            }
        }
        if meta.lines.is_empty() {
            continue;
        }
        // 内置组件跟随产品补丁，不需要版本线；即使它的 recipe 为外部系列声明了
        // LINES，这条系列上也不参与选线和产品范围校验。
        if bundled.contains(component_name) {
            continue;
        }
        if let Some(line) = skipped.get(component_name) {
            bail!("component:{component_name} {line} 不支持产品 {series}，该系列不加载这个组件");
        }
        let Some(choice) = choices.get(component_name) else {
            bail!(
                "请为组件 {component_name} 指定版本线，例如 --component {component_name}=version:{}",
                meta.lines.keys().next().cloned().unwrap_or_default()
            );
        };
        let Some(line_meta) = meta.lines.get(&choice.choice.line) else {
            bail!(
                "component:{component_name} 的 recipe 没有声明版本线 {}",
                choice.choice.line
            );
        };
        for (dep, allowed) in &line_meta.deps {
            if !slot_exists(metas, dep) {
                bail!(
                    "component:{component_name} 的版本线 {} 依赖 {dep}，但没有能填这个槽的 recipe",
                    choice.choice.line
                );
            }
            constraints
                .entry(dep.clone())
                .or_default()
                .push(allowed.clone());
        }
    }

    // 5. 对每个被约束的依赖求交集，按硬 pin / 软默认 / 唯一候选处理。
    let mut allowed_by_slot: BTreeMap<String, BTreeSet<String>> = BTreeMap::new();
    for (dep, consumer_sets) in constraints {
        let mut allowed: BTreeSet<String> = if let Some(meta) = component_meta(metas, &dep) {
            if meta.lines.is_empty() {
                slot_lines(catalog, metas, &dep)
            } else {
                let all = slot_lines(catalog, metas, &dep);
                meta.lines
                    .iter()
                    .filter(|(line, lm)| all.contains(*line) && product_in(lm, series))
                    .map(|(line, _)| line.clone())
                    .collect()
            }
        } else {
            slot_lines(catalog, metas, &dep)
        };
        for set in consumer_sets {
            allowed.retain(|line| set.iter().any(|s| s == line));
        }
        allowed_by_slot.insert(dep.clone(), allowed.clone());

        let current = choices.get(&dep).cloned();
        let compatible = match current.as_ref() {
            Some(choice) => {
                let resolved = resolve_choice(catalog, metas, &dep, &choice.choice)?;
                resolved.provides.iter().any(|line| allowed.contains(line))
            }
            None => false,
        };
        match current {
            Some(_choice) if compatible => {}
            Some(choice) if choice.source == Source::Pinned => {
                bail!(
                    "{dep} {} 与当前产品/组件选择冲突（可用：{}）",
                    choice.choice.line,
                    list(&allowed)
                );
            }
            Some(choice) => {
                if choice.source == Source::Bundle {
                    bail!(
                        "bundle 里 {dep} = {} 与当前产品/组件选择冲突（可用：{}）；\
                         改正 bundles/{product}/{series}.toml，或用 --dep {dep}=<线> 显式指定",
                        choice.choice.line,
                        list(&allowed)
                    );
                }
                bail!(
                    "{dep} {} 与当前产品/组件选择冲突（可用：{}）",
                    choice.choice.line,
                    list(&allowed)
                );
            }
            None => {
                if allowed.len() == 1 {
                    let line = allowed.iter().next().expect("刚刚判断只有一个").clone();
                    let package = default_package(catalog, metas, &dep)?;
                    let Some(choice) = package_line_for(catalog, metas, &dep, &package, &line)?
                    else {
                        bail!(
                            "没有能填 {dep} {line} 的 {package} 版本线；\
                             检查 PROVIDES 或 --dep {dep}=<包@线>"
                        );
                    };
                    notes.push(format!("{dep} 自动使用唯一可用线 {line}"));
                    choices.insert(
                        dep.clone(),
                        Choice {
                            choice,
                            source: Source::Auto,
                        },
                    );
                } else if allowed.is_empty() {
                    bail!("没有 {dep} 版本线同时满足产品 {series} 和已选组件");
                } else {
                    bail!("请用 --dep {dep}=<线> 指定版本（可用：{}）", list(&allowed));
                }
            }
        }
    }

    // 6. 生成最终绑定。
    let mut bindings = Bindings {
        notes,
        ..Bindings::default()
    };
    for (name, choice) in choices {
        let resolved = resolve_choice(catalog, metas, &name, &choice.choice)?;
        let virtual_line = resolved
            .provides
            .iter()
            .filter(|line| {
                allowed_by_slot
                    .get(&name)
                    .is_none_or(|allowed| allowed.contains(*line))
            })
            .max()
            .cloned()
            .or_else(|| resolved.provides.iter().max().cloned())
            .unwrap_or_else(|| resolved.line.clone());
        // `--lock` 给了精确补丁就用它；找不到直接报错，不回落当前补丁。
        let artifact = match pins.versions.get(&name) {
            Some(version) => catalog
                .artifact_for(&resolved.catalog, &resolved.line, version)
                .ok_or_else(|| {
                    locked_patch_missing(
                        &name,
                        &resolved.catalog,
                        &resolved.line,
                        version,
                        catalog,
                        product,
                        series,
                    )
                })?,
            None => catalog
                .get(&resolved.catalog, &resolved.line)
                .expect("第 2 步刚刚校验过")
                .clone(),
        };
        bindings.lines.insert(
            name.clone(),
            BoundLine {
                package: resolved.package,
                line: resolved.line,
                virtual_line,
            },
        );
        bindings.artifacts.insert(name, artifact);
    }
    Ok(bindings)
}

/// 给定唯一的逻辑线，找默认包里能填它的包线。
fn package_line_for(
    catalog: &Catalog,
    metas: &[RecipeMeta],
    slot: &str,
    package: &str,
    virtual_line: &str,
) -> Result<Option<SlotChoice>> {
    let Some(lines) = catalog.lines(section_of(metas, package)) else {
        return Ok(None);
    };
    for line in lines.keys() {
        let choice = SlotChoice::named(package, line);
        if let Ok(resolved) = resolve_choice(catalog, metas, slot, &choice)
            && resolved.provides.iter().any(|item| item == virtual_line)
        {
            return Ok(Some(choice));
        }
    }
    Ok(None)
}

fn reject_provider_slot(metas: &[RecipeMeta], name: &str) -> Result<()> {
    // 同名包仍然可以当依赖槽；只有“填别的槽”的 provider 包不能直接写。
    if let Some(meta) = metas
        .iter()
        .find(|meta| meta.kind == Kind::Dep && meta.name == name && meta.is_provider())
        && meta.provider_slot() != Some(name)
    {
        let slot = meta.provider_slot().unwrap_or("依赖名");
        bail!(
            "「{name}」是 provider 包，不能直接选择；\
             请用 --dep {slot}={name}@<线> 通过依赖槽选择"
        );
    }
    Ok(())
}

fn locked_patch_missing(
    name: &str,
    section: &str,
    line: &str,
    version: &str,
    catalog: &Catalog,
    product: &str,
    series: &str,
) -> anyhow::Error {
    let available: Vec<String> = catalog
        .lines(section)
        .and_then(|lines| lines.get(line))
        .map(|artifacts| {
            artifacts
                .iter()
                .map(|artifact| artifact.version.clone())
                .collect()
        })
        .unwrap_or_default();
    anyhow::anyhow!(
        "lock 里的 {name} {version} 不在 catalog（{section} 线 {line} 可用：{}）；\
         用 phprt update {product}@{series} 升级，或在 catalog 里保留旧补丁",
        available.join(", ")
    )
}

/// 生成注入给 recipe 的公共 ctx；每个 recipe 还会再补一个 self。
pub fn context(
    product: &str,
    product_series: &str,
    product_version: &str,
    bindings: &Bindings,
) -> serde_json::Value {
    let mut deps = serde_json::Map::new();
    for (name, artifact) in &bindings.artifacts {
        let bound = bindings.lines.get(name).expect("artifact 一定带着绑定");
        deps.insert(name.clone(), artifact_json(&bound.line, artifact));
    }
    let lines: BTreeMap<&str, &str> = bindings
        .lines
        .iter()
        .map(|(name, bound)| (name.as_str(), bound.line.as_str()))
        .collect();
    serde_json::json!({
        "product": product,
        "product_series": product_series,
        "product_version": product_version,
        "bindings": lines,
        "deps": deps,
    })
}

pub fn artifact_json(line: &str, artifact: &Artifact) -> serde_json::Value {
    serde_json::json!({
        "line": line,
        "version": artifact.version,
        "url": artifact.url,
        "sha256": artifact.sha256,
    })
}

/// 某产品下的组件元数据；同名依赖库不参与匹配。
fn component_meta_of<'a>(
    metas: &'a [RecipeMeta],
    product: &str,
    name: &str,
) -> Option<&'a RecipeMeta> {
    metas.iter().find(|meta| {
        meta.kind == Kind::Component
            && meta.name == name
            && meta.product.as_deref() == Some(product)
    })
}

fn component_meta<'a>(metas: &'a [RecipeMeta], name: &str) -> Option<&'a RecipeMeta> {
    metas
        .iter()
        .find(|meta| meta.kind == Kind::Dep && meta.name == name)
        .or_else(|| {
            metas
                .iter()
                .find(|meta| meta.kind == Kind::Component && meta.name == name)
        })
}

fn product_in(line: &crate::recipe::LineMeta, series: &str) -> bool {
    line.product.iter().any(|p| p == series)
}

fn allowed_lines(catalog: &Catalog, meta: &RecipeMeta, series: &str) -> BTreeSet<String> {
    let lines = catalog.lines(&meta.name).cloned().unwrap_or_default();
    meta.lines
        .iter()
        .filter(|(line, lm)| lines.contains_key(*line) && product_in(lm, series))
        .map(|(line, _)| line.clone())
        .collect()
}

fn list(lines: &BTreeSet<String>) -> String {
    if lines.is_empty() {
        "无".to_owned()
    } else {
        lines.iter().cloned().collect::<Vec<_>>().join(", ")
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::path::PathBuf;

    fn setup() -> (Catalog, Bundle, Vec<RecipeMeta>) {
        let dir = PathBuf::from(env!("CARGO_MANIFEST_DIR")).join("recipes");
        let catalog = Catalog::load(&dir.join("catalog.toml")).unwrap();
        let metas = crate::recipe::load_meta(&dir, &catalog).unwrap();
        let bundle = Bundle::load(&dir.join("bundles/php/8.5.toml")).unwrap();
        (catalog, bundle, metas)
    }

    #[test]
    fn bundled_component_line_belongs_in_deps_table() {
        let (catalog, mut bundle, metas) = setup();
        bundle
            .component_lines
            .insert("openssl".to_owned(), "3.5".to_owned());
        let err = resolve(
            &catalog,
            &bundle,
            &metas,
            "php",
            "8.5",
            &[],
            &EffectivePins::default(),
        )
        .unwrap_err()
        .to_string();
        assert!(err.contains("[deps]"), "{err}");
    }

    #[test]
    fn bundled_component_does_not_need_a_version_line() {
        let dir = PathBuf::from(env!("CARGO_MANIFEST_DIR")).join("recipes");
        let catalog = Catalog::load(&dir.join("catalog.toml")).unwrap();
        let mut metas = crate::recipe::load_meta(&dir, &catalog).unwrap();
        let bundle = Bundle::load(&dir.join("bundles/php/7.4.toml")).unwrap();
        // ssh2 的 LINES 只覆盖 8.0+；把它当成 7.4 的内置扩展时，
        // 不应再要求版本线，也不该拿 LINES 的产品范围去校验。
        metas
            .iter_mut()
            .find(|meta| meta.kind == Kind::Product && meta.series.as_deref() == Some("7.4"))
            .unwrap()
            .bundled
            .push("ssh2".to_owned());
        let bindings = resolve(
            &catalog,
            &bundle,
            &metas,
            "php",
            "7.4",
            &["ssh2".to_owned()],
            &EffectivePins::default(),
        )
        .unwrap();
        assert!(!bindings.lines.contains_key("ssh2"));
    }

    #[test]
    fn provider_package_fills_the_slot() {
        let (catalog, bundle, metas) = setup();
        let pins = EffectivePins {
            lines: BTreeMap::from([(
                "zlib".to_owned(),
                SlotChoice::named("zlib-ng-compat", "2.3"),
            )]),
            versions: BTreeMap::new(),
        };
        let bindings = resolve(&catalog, &bundle, &metas, "php", "8.5", &[], &pins).unwrap();
        let bound = &bindings.lines["zlib"];
        assert_eq!(bound.package, "zlib-ng-compat");
        assert_eq!(bound.line, "2.3");
        assert_eq!(bound.virtual_line, "1.3");
        assert_eq!(bindings.artifacts["zlib"].version, "2.3.3");
    }

    #[test]
    fn source_section_name_is_not_a_package() {
        let (catalog, bundle, metas) = setup();
        let pins = EffectivePins {
            lines: BTreeMap::from([("zlib".to_owned(), SlotChoice::named("zlib-ng", "2.3"))]),
            versions: BTreeMap::new(),
        };
        let err = resolve(&catalog, &bundle, &metas, "php", "8.5", &[], &pins)
            .unwrap_err()
            .to_string();
        assert!(err.contains("源码段名"), "{err}");
        assert!(err.contains("zlib-ng-compat"), "{err}");
    }

    #[test]
    fn bare_line_uses_the_same_named_package() {
        let (catalog, bundle, metas) = setup();
        let pins = EffectivePins {
            lines: BTreeMap::from([("zlib".to_owned(), SlotChoice::bare("1.3"))]),
            versions: BTreeMap::new(),
        };
        let bindings = resolve(&catalog, &bundle, &metas, "php", "8.5", &[], &pins).unwrap();
        let bound = &bindings.lines["zlib"];
        assert_eq!(bound.package, "zlib");
        assert_eq!(bound.line, "1.3");
        assert_eq!(bound.virtual_line, "1.3");
    }

    fn add_provider_line(
        catalog: &mut Catalog,
        metas: &mut [RecipeMeta],
        package: &str,
        slot: &str,
        line: &str,
    ) {
        catalog.components.get_mut(package).unwrap().insert(
            line.to_owned(),
            vec![Artifact {
                version: format!("{line}.0"),
                url: format!("https://example.com/{package}-{line}.tar.gz"),
                sha256: String::new(),
            }],
        );
        metas
            .iter_mut()
            .find(|meta| meta.kind == Kind::Dep && meta.name == package)
            .unwrap()
            .provides
            .insert(
                line.to_owned(),
                BTreeMap::from([(slot.to_owned(), vec![line.to_owned()])]),
            );
    }

    #[test]
    fn provider_only_slot_uses_bundle_default() {
        let (catalog, bundle, metas) = setup();
        let bindings = resolve(
            &catalog,
            &bundle,
            &metas,
            "php",
            "8.5",
            &[],
            &EffectivePins::default(),
        )
        .unwrap();
        let bound = &bindings.lines["jpeg"];
        assert_eq!(bound.package, "libjpeg-turbo");
        assert_eq!(bound.line, "3.1");
        assert_eq!(bound.virtual_line, "3.1");
        assert!(
            !bindings.notes.iter().any(|note| note.contains("jpeg")),
            "{:?}",
            bindings.notes
        );
    }

    #[test]
    fn provider_only_slot_accepts_bare_and_named_lines() {
        for choice in [
            SlotChoice::bare("3.1"),
            SlotChoice::named("libjpeg-turbo", "3.1"),
        ] {
            let (catalog, bundle, metas) = setup();
            let pins = EffectivePins {
                lines: BTreeMap::from([("jpeg".to_owned(), choice)]),
                versions: BTreeMap::new(),
            };
            let bindings = resolve(&catalog, &bundle, &metas, "php", "8.5", &[], &pins).unwrap();
            let bound = &bindings.lines["jpeg"];
            assert_eq!(bound.package, "libjpeg-turbo");
            assert_eq!(bound.line, "3.1");
        }
    }

    #[test]
    fn provider_package_cannot_fill_a_provider_only_slot() {
        let (catalog, bundle, metas) = setup();
        let pins = EffectivePins {
            lines: BTreeMap::from([(
                "libjpeg-turbo".to_owned(),
                SlotChoice::named("libjpeg-turbo", "3.1"),
            )]),
            versions: BTreeMap::new(),
        };
        let err = resolve(&catalog, &bundle, &metas, "php", "8.5", &[], &pins)
            .unwrap_err()
            .to_string();
        assert!(err.contains("provider 包"), "{err}");
        assert!(err.contains("--dep jpeg=libjpeg-turbo@"), "{err}");
    }

    #[test]
    fn provider_only_slot_prefers_bundle_default_over_other_lines() {
        let (mut catalog, bundle, mut metas) = setup();
        add_provider_line(&mut catalog, &mut metas, "libjpeg-turbo", "jpeg", "3.2");
        let bindings = resolve(
            &catalog,
            &bundle,
            &metas,
            "php",
            "8.5",
            &["gd".to_owned()],
            &EffectivePins::default(),
        )
        .unwrap();
        assert_eq!(bindings.lines["jpeg"].line, "3.1");
    }

    #[test]
    fn provider_only_slot_without_default_asks_for_dep() {
        let (mut catalog, mut bundle, mut metas) = setup();
        add_provider_line(&mut catalog, &mut metas, "libjpeg-turbo", "jpeg", "3.2");
        bundle.dep_lines.remove("jpeg");
        metas
            .iter_mut()
            .find(|meta| meta.kind == Kind::Component && meta.name == "gd")
            .unwrap()
            .product_dep_lines
            .get_mut("8.5")
            .unwrap()
            .insert("jpeg".to_owned(), vec!["3.1".to_owned(), "3.2".to_owned()]);
        let err = resolve(
            &catalog,
            &bundle,
            &metas,
            "php",
            "8.5",
            &["gd".to_owned()],
            &EffectivePins::default(),
        )
        .unwrap_err()
        .to_string();
        assert!(err.contains("--dep jpeg"), "{err}");
    }

    #[test]
    fn provider_only_slot_is_bound_without_product_dep_lines() {
        let (catalog, mut bundle, mut metas) = setup();
        bundle.dep_lines.remove("jpeg");
        metas
            .iter_mut()
            .find(|meta| meta.kind == Kind::Component && meta.name == "gd")
            .unwrap()
            .product_dep_lines
            .get_mut("8.5")
            .unwrap()
            .remove("jpeg");
        let bindings = resolve(
            &catalog,
            &bundle,
            &metas,
            "php",
            "8.5",
            &["gd".to_owned()],
            &EffectivePins::default(),
        )
        .unwrap();
        assert_eq!(bindings.lines["jpeg"].package, "libjpeg-turbo");
        assert_eq!(bindings.lines["jpeg"].line, "3.1");
    }

    #[test]
    fn provider_package_is_not_a_dependency_slot() {
        let (catalog, bundle, metas) = setup();
        let pins = EffectivePins {
            lines: BTreeMap::from([(
                "zlib-ng-compat".to_owned(),
                SlotChoice::named("zlib-ng-compat", "2.3"),
            )]),
            versions: BTreeMap::new(),
        };
        let err = resolve(&catalog, &bundle, &metas, "php", "8.5", &[], &pins)
            .unwrap_err()
            .to_string();
        assert!(err.contains("provider 包"), "{err}");
        assert!(err.contains("--dep zlib=zlib-ng-compat@"), "{err}");
    }

    #[test]
    fn package_that_does_not_provide_the_slot_is_rejected() {
        let (catalog, bundle, metas) = setup();
        let pins = EffectivePins {
            lines: BTreeMap::from([("zlib".to_owned(), SlotChoice::named("openssl", "3.5"))]),
            versions: BTreeMap::new(),
        };
        let err = resolve(&catalog, &bundle, &metas, "php", "8.5", &[], &pins)
            .unwrap_err()
            .to_string();
        assert!(err.contains("没有声明能填 zlib"), "{err}");
    }

    #[test]
    fn dependency_line_must_not_name_a_component() {
        let (catalog, mut bundle, metas) = setup();
        bundle
            .dep_lines
            .insert("swoole".to_owned(), "6.2".to_owned());
        let err = resolve(
            &catalog,
            &bundle,
            &metas,
            "php",
            "8.5",
            &[],
            &EffectivePins::default(),
        )
        .unwrap_err()
        .to_string();
        assert!(err.contains("是组件"), "{err}");
    }

    #[test]
    fn bundle_line_for_the_wrong_series_is_an_error() {
        let dir = PathBuf::from(env!("CARGO_MANIFEST_DIR")).join("recipes");
        let catalog = Catalog::load(&dir.join("catalog.toml")).unwrap();
        let metas = crate::recipe::load_meta(&dir, &catalog).unwrap();
        let mut bundle = Bundle::load(&dir.join("bundles/php/7.4.toml")).unwrap();
        bundle
            .component_lines
            .insert("xdebug".to_owned(), "3.5".to_owned());
        let err = resolve(
            &catalog,
            &bundle,
            &metas,
            "php",
            "7.4",
            &[],
            &EffectivePins::default(),
        )
        .unwrap_err()
        .to_string();
        assert!(
            err.contains("bundle 里 xdebug = 3.5 不支持产品 7.4"),
            "{err}"
        );
        assert!(err.contains("3.1"), "{err}");
    }

    #[test]
    fn single_line_component_not_for_this_series_is_skipped() {
        let dir = PathBuf::from(env!("CARGO_MANIFEST_DIR")).join("recipes");
        let catalog = Catalog::load(&dir.join("catalog.toml")).unwrap();
        let metas = crate::recipe::load_meta(&dir, &catalog).unwrap();
        let bundle = Bundle::load(&dir.join("bundles/php/7.4.toml")).unwrap();
        let bindings = resolve(
            &catalog,
            &bundle,
            &metas,
            "php",
            "7.4",
            &[],
            &EffectivePins::default(),
        )
        .expect("7.4 加载成功，只是不绑定 protobuf");
        assert!(!bindings.lines.contains_key("protobuf"));

        let err = resolve(
            &catalog,
            &bundle,
            &metas,
            "php",
            "7.4",
            &["protobuf".to_owned()],
            &EffectivePins::default(),
        )
        .unwrap_err()
        .to_string();
        assert!(
            err.contains("component:protobuf 5.36 不支持产品 7.4"),
            "{err}"
        );
    }
}
