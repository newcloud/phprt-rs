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
    line: String,
    source: Source,
}

/// 一次求解使用的版本线绑定。
#[derive(Debug, Clone, Default)]
pub struct Bindings {
    /// 逻辑名 -> 选中的线；provider 编码成 `provider@line`。
    pub lines: BTreeMap<String, String>,
    pub artifacts: BTreeMap<String, Artifact>,
    /// 逻辑名 -> 源码来自哪里；普通依赖的 provider 为空、catalog 等于逻辑名。
    pub sources: BTreeMap<String, BindingSource>,
    pub notes: Vec<String>,
}

impl Bindings {
    pub fn source_line(&self, name: &str) -> &str {
        self.sources
            .get(name)
            .map_or("", |source| source.line.as_str())
    }
}

/// 一个逻辑依赖的源码身份：provider / catalog source / 源码线。
#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub struct BindingSource {
    /// provider recipe 名；空表示逻辑名自己的 recipe。
    pub provider: String,
    /// catalog 段名；空表示逻辑名自己。
    pub catalog: String,
    /// 源码线（不带 provider 前缀）。
    pub line: String,
}

impl BindingSource {
    pub fn catalog_name<'a>(&'a self, logical: &'a str) -> &'a str {
        if self.catalog.is_empty() {
            logical
        } else {
            &self.catalog
        }
    }
}

/// 拆开 `provider@line`；普通线返回空 provider。
pub fn split_line(value: &str) -> Result<(&str, &str)> {
    match value.split_once('@') {
        Some((provider, line)) if !provider.is_empty() && !line.is_empty() => Ok((provider, line)),
        Some(_) => bail!("版本线 {value} 写法不合法，应为 provider@line"),
        None => Ok(("", value)),
    }
}

/// 把逻辑名 + 选择值校验并解析成源码身份。
///
/// 普通线要求 catalog 里有；provider 要求它是带 `COMPAT` 的 dep recipe，
/// 且这条 provider 线声明能替代这个逻辑依赖。
pub fn binding_source(
    catalog: &Catalog,
    metas: &[RecipeMeta],
    logical: &str,
    value: &str,
) -> Result<BindingSource> {
    let (provider, line) = split_line(value)?;
    if line.is_empty() {
        bail!("{logical} 的版本线不能为空");
    }
    if provider.is_empty() {
        let lines = catalog.lines(logical).ok_or_else(|| {
            anyhow::anyhow!("「{logical}」没有可选版本（catalog 里没有这个组件）")
        })?;
        if !lines.contains_key(line) {
            bail!(
                "「{logical}」没有版本线 {line}（可用：{}）",
                lines.keys().cloned().collect::<Vec<_>>().join(", ")
            );
        }
        return Ok(BindingSource {
            provider: String::new(),
            catalog: String::new(),
            line: line.to_owned(),
        });
    }

    let Some(meta) = metas
        .iter()
        .find(|meta| meta.kind == Kind::Dep && meta.name == provider)
    else {
        bail!("{logical}={value} 里的 provider {provider} 不是 dep recipe");
    };
    if !meta.is_provider() {
        bail!("provider {provider} 没有声明 CATALOG / COMPAT，不能替代 {logical}");
    }
    let Some(compat) = meta.compat_lines(line) else {
        bail!(
            "provider {provider} 没有线 {line}（可用：{}）",
            meta.compat.keys().cloned().collect::<Vec<_>>().join(", ")
        );
    };
    let Some(allowed) = compat.get(logical) else {
        bail!(
            "provider {provider}@{line} 不提供 {logical}（只提供：{}）",
            compat.keys().cloned().collect::<Vec<_>>().join(", ")
        );
    };
    let Some(source_lines) = catalog.lines(&meta.catalog) else {
        bail!(
            "provider {provider} 的 CATALOG={} 不在 catalog 里",
            meta.catalog
        );
    };
    if !source_lines.contains_key(line) {
        bail!(
            "provider {provider} 的线 {line} 不在 catalog 的 {} 里（可用：{}）",
            meta.catalog,
            source_lines.keys().cloned().collect::<Vec<_>>().join(", ")
        );
    }
    let Some(logical_lines) = catalog.lines(logical) else {
        bail!("{logical} 不在 catalog 里");
    };
    let usable: Vec<&str> = allowed
        .iter()
        .filter(|line| logical_lines.contains_key(*line))
        .map(String::as_str)
        .collect();
    if usable.is_empty() {
        bail!(
            "provider {provider}@{line} 的 COMPAT.{logical} 没有 catalog 里存在的逻辑线（{:?}）",
            allowed
        );
    }
    Ok(BindingSource {
        provider: provider.to_owned(),
        catalog: meta.catalog.clone(),
        line: line.to_owned(),
    })
}

/// 判断一个绑定值在 catalog / provider 声明下是否可用；用于过滤 stale state。
pub fn usable_line(catalog: &Catalog, metas: &[RecipeMeta], logical: &str, value: &str) -> bool {
    binding_source(catalog, metas, logical, value).is_ok()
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
    // 1. 显式指定的线必须存在；provider 通过逻辑名选择，不能直接写 recipe 名。
    for (name, line) in &pins.lines {
        if let Some(meta) = metas
            .iter()
            .find(|meta| meta.kind == Kind::Dep && meta.name == *name)
            && meta.is_provider()
        {
            bail!(
                "「{name}」是 provider recipe，不是 catalog 条目；\
                 请用 --dep {}={name}@<线> 通过逻辑依赖选择",
                meta.provider_logical().unwrap_or("依赖名")
            );
        }
        binding_source(catalog, metas, name, line)
            .map_err(|err| anyhow::anyhow!("{name} 的显式版本线不合法：{err}"))?;
    }

    for (name, line) in &bundle.component_lines {
        let Some(meta) = component_meta(metas, name) else {
            bail!("bundle 里的 {name} 不是组件");
        };
        if meta.kind == Kind::Dep && meta.is_provider() {
            bail!(
                "bundle 里的 {name} 是 provider recipe，不能直接写；\
                 请把它作为逻辑依赖的线写在 [deps]，例如 {} = \"{name}@<线>\"",
                meta.provider_logical().unwrap_or("依赖名")
            );
        }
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
    for (name, line) in &bundle.dep_lines {
        let is_dep = metas
            .iter()
            .any(|meta| meta.kind == Kind::Dep && meta.name == *name);
        if !is_dep {
            if component_meta(metas, name).is_some() {
                bail!("bundle [deps] 里的 {name} 是组件，默认线请写在顶层");
            }
            bail!("bundle [deps] 里的 {name} 不是依赖库");
        }
        if let Some(meta) = metas
            .iter()
            .find(|meta| meta.kind == Kind::Dep && meta.name == *name)
            && meta.is_provider()
        {
            bail!(
                "bundle [deps] 里的 {name} 是 provider recipe，不能直接写；\
                 请写在逻辑依赖下，例如 {} = \"{name}@{line}\"",
                meta.provider_logical().unwrap_or("依赖名")
            );
        }
        binding_source(catalog, metas, name, line)
            .map_err(|err| anyhow::anyhow!("bundle [deps] 里的 {name} 不合法：{err}"))?;
    }
    for name in bundle.component_lines.keys() {
        if bundle.dep_lines.contains_key(name) {
            bail!("bundle 里的 {name} 同时写在了顶层和 [deps]");
        }
    }
    let mut defaults = bundle.component_lines.clone();
    defaults.extend(bundle.dep_lines.clone());

    let product_names: BTreeSet<&str> = metas
        .iter()
        .filter(|meta| meta.kind == Kind::Product)
        .map(|meta| meta.name.as_str())
        .collect();

    // 2. 初始选择：pins > bundle > 唯一的线。
    let mut choices: BTreeMap<String, Choice> = BTreeMap::new();
    for name in catalog
        .components
        .keys()
        .filter(|name| !product_names.contains(name.as_str()))
    {
        let lines = catalog.lines(name).expect("catalog 刚刚校验过");
        let choice = if let Some(line) = pins.lines.get(name) {
            Some(Choice {
                line: line.clone(),
                source: Source::Pinned,
            })
        } else if let Some(line) = defaults.get(name) {
            Some(Choice {
                line: line.clone(),
                source: Source::Bundle,
            })
        } else if lines.len() == 1 {
            Some(Choice {
                line: lines.keys().next().expect("刚刚判断只有一条").clone(),
                source: Source::Single,
            })
        } else {
            None
        };
        if let Some(choice) = choice {
            binding_source(catalog, metas, name, &choice.line).map_err(|err| {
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
            if allowed.contains(&choice.line) {
                continue;
            }
            if choice.source == Source::Pinned {
                bail!(
                    "{name} {} 不支持产品 {series}（可用：{}）",
                    choice.line,
                    list(&allowed)
                );
            }
            if choice.source == Source::Single {
                // catalog 里只有一条线的组件会被自动绑定；如果这条线不支持当前
                // 系列，就当作该系列没有这个组件，不加载它的 recipe。
                skipped.insert(name.clone(), choice.line.clone());
                choices.remove(&name);
                continue;
            }
            if choice.source == Source::Bundle {
                bail!(
                    "bundle 里 {name} = {} 不支持产品 {series}（可用：{}）；\
                     改正 bundles/{product}/{series}.toml",
                    choice.line,
                    list(&allowed)
                );
            }
            bail!(
                "{name} {} 不支持产品 {series}（可用：{}）",
                choice.line,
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
            if !catalog.components.contains_key(dep) {
                bail!("产品 {product}@{series} 依赖 {dep}，但 catalog 没有这个组件");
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
                if !catalog.components.contains_key(dep) {
                    bail!(
                        "component:{component_name} 的 PRODUCT_DEP_LINES 引用了 catalog 没有的 {dep}"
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
        let Some(line_meta) = meta.lines.get(&choice.line) else {
            bail!(
                "component:{component_name} 的 recipe 没有声明版本线 {}",
                choice.line
            );
        };
        for (dep, allowed) in &line_meta.deps {
            if !catalog.components.contains_key(dep) {
                bail!(
                    "component:{component_name} 的版本线 {} 依赖 {dep}，但 catalog 没有这个组件",
                    choice.line
                );
            }
            constraints
                .entry(dep.clone())
                .or_default()
                .push(allowed.clone());
        }
    }

    // 5. 对每个被约束的依赖求交集，按硬 pin / 软默认 / 唯一候选处理。
    for (dep, consumer_sets) in constraints {
        let dep_lines = catalog.lines(&dep).expect("第 4 步刚刚检查过");
        let mut allowed: BTreeSet<String> = if let Some(meta) = component_meta(metas, &dep) {
            if meta.lines.is_empty() {
                dep_lines.keys().cloned().collect()
            } else {
                meta.lines
                    .iter()
                    .filter(|(line, lm)| dep_lines.contains_key(*line) && product_in(lm, series))
                    .map(|(line, _)| line.clone())
                    .collect()
            }
        } else {
            dep_lines.keys().cloned().collect()
        };
        for set in consumer_sets {
            allowed.retain(|line| set.iter().any(|s| s == line));
        }

        let current = choices.get(&dep).cloned();
        let current_source = current
            .as_ref()
            .map(|choice| binding_source(catalog, metas, &dep, &choice.line))
            .transpose()?;
        let compatible = match current_source.as_ref() {
            Some(source) if !source.provider.is_empty() => {
                let meta = metas
                    .iter()
                    .find(|meta| meta.kind == Kind::Dep && meta.name == source.provider)
                    .expect("provider 刚刚校验过");
                meta.compat
                    .get(&source.line)
                    .and_then(|compat| compat.get(&dep))
                    .is_some_and(|lines| lines.iter().any(|line| allowed.contains(line)))
            }
            Some(source) => allowed.contains(&source.line),
            None => false,
        };
        match current {
            Some(_choice) if compatible => {}
            Some(choice) if choice.source == Source::Pinned => {
                bail!(
                    "{dep} {} 与当前产品/组件选择冲突（可用：{}）",
                    choice.line,
                    list(&allowed)
                );
            }
            Some(choice) => {
                if choice.source == Source::Bundle {
                    bail!(
                        "bundle 里 {dep} = {} 与当前产品/组件选择冲突（可用：{}）；\
                         改正 bundles/{product}/{series}.toml，或用 --dep {dep}=<线> 显式指定",
                        choice.line,
                        list(&allowed)
                    );
                }
                bail!(
                    "{dep} {} 与当前产品/组件选择冲突（可用：{}）",
                    choice.line,
                    list(&allowed)
                );
            }
            None => {
                if allowed.len() == 1 {
                    let line = allowed.iter().next().expect("刚刚判断只有一个").clone();
                    notes.push(format!("{dep} 自动使用唯一可用线 {line}"));
                    choices.insert(
                        dep.clone(),
                        Choice {
                            line,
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
        let source = binding_source(catalog, metas, &name, &choice.line)?;
        let catalog_name = source.catalog_name(&name).to_owned();
        // `--lock` 给了精确补丁就用它；找不到直接报错，不回落当前补丁。
        let artifact = match pins.versions.get(&name) {
            Some(version) => catalog
                .artifact_for(&catalog_name, &source.line, version)
                .ok_or_else(|| {
                    locked_patch_missing(
                        &name,
                        &catalog_name,
                        &source.line,
                        version,
                        catalog,
                        product,
                        series,
                    )
                })?,
            None => catalog
                .get(&catalog_name, &source.line)
                .expect("第 2 步刚刚校验过")
                .clone(),
        };
        bindings.lines.insert(name.clone(), choice.line);
        bindings.artifacts.insert(name.clone(), artifact);
        bindings.sources.insert(name, source);
    }
    Ok(bindings)
}

fn locked_patch_missing(
    name: &str,
    catalog_name: &str,
    line: &str,
    version: &str,
    catalog: &Catalog,
    product: &str,
    series: &str,
) -> anyhow::Error {
    let available: Vec<String> = catalog
        .lines(catalog_name)
        .and_then(|lines| lines.get(line))
        .map(|artifacts| {
            artifacts
                .iter()
                .map(|artifact| artifact.version.clone())
                .collect()
        })
        .unwrap_or_default();
    anyhow::anyhow!(
        "lock 里的 {name} {version} 不在 catalog（{catalog_name} 线 {line} 可用：{}）；\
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
        deps.insert(
            name.clone(),
            artifact_json(bindings.source_line(name), artifact),
        );
    }
    serde_json::json!({
        "product": product,
        "product_series": product_series,
        "product_version": product_version,
        "bindings": bindings.lines,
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
    fn provider_line_replaces_the_logical_dependency() {
        let (catalog, bundle, metas) = setup();
        let pins = EffectivePins {
            lines: BTreeMap::from([("zlib".to_owned(), "zlib-ng-compat@2.3".to_owned())]),
            versions: BTreeMap::new(),
        };
        let bindings = resolve(&catalog, &bundle, &metas, "php", "8.5", &[], &pins).unwrap();
        assert_eq!(bindings.lines["zlib"], "zlib-ng-compat@2.3");
        assert_eq!(bindings.sources["zlib"].provider, "zlib-ng-compat");
        assert_eq!(bindings.sources["zlib"].catalog, "zlib-ng");
        assert_eq!(bindings.source_line("zlib"), "2.3");
        assert_eq!(bindings.artifacts["zlib"].version, "2.3.3");
    }

    #[test]
    fn provider_recipe_name_is_not_a_catalog_line() {
        let (catalog, bundle, metas) = setup();
        let pins = EffectivePins {
            lines: BTreeMap::from([("zlib-ng-compat".to_owned(), "2.3".to_owned())]),
            versions: BTreeMap::new(),
        };
        let err = resolve(&catalog, &bundle, &metas, "php", "8.5", &[], &pins)
            .unwrap_err()
            .to_string();
        assert!(err.contains("provider recipe"), "{err}");
        assert!(err.contains("--dep zlib="), "{err}");
    }

    #[test]
    fn native_zlib_ng_cannot_replace_zlib_without_compat() {
        let (catalog, bundle, metas) = setup();
        let pins = EffectivePins {
            lines: BTreeMap::from([("zlib".to_owned(), "zlib-ng@2.3".to_owned())]),
            versions: BTreeMap::new(),
        };
        let err = resolve(&catalog, &bundle, &metas, "php", "8.5", &[], &pins)
            .unwrap_err()
            .to_string();
        assert!(err.contains("没有声明 CATALOG / COMPAT"), "{err}");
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
