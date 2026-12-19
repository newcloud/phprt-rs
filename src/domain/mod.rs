//! 领域层：产品专属行为的家。
//!
//! 通用层按产品 `name` 路由到这里；`domain` 段里写什么、怎么解释，只有对应
//! 模块知道。通用层只负责「有哪些段」（段名）和接线。

pub mod frankenphp;
pub mod nginx;
pub mod php;

use std::collections::BTreeMap;
use std::path::{Path, PathBuf};

use anyhow::{Context, Result, bail};

use crate::bundle::Bundle;
use crate::recipe::{BuildTarget, CheckFail, Registry, Target, TargetSelection};

/// 当前产品的领域层。
pub enum Domain<'a> {
    Php(php::Php<'a>),
    Nginx(nginx::Nginx<'a>),
    Frankenphp(frankenphp::Frankenphp),
    Generic,
}

impl<'a> Domain<'a> {
    /// 产品在这个段里声明的条目；没有这个段返回 `None`。
    pub fn entries(&self, section: &str) -> Option<&BTreeMap<String, BuildTarget>> {
        match self {
            Domain::Php(php) => php.entries(section),
            Domain::Nginx(nginx) => nginx.entries(section),
            Domain::Frankenphp(_) | Domain::Generic => None,
        }
    }

    /// 各段自己校验条目字段；加载期调用一次。
    pub fn validate(&self) -> Result<()> {
        match self {
            Domain::Php(php) => php.validate(),
            Domain::Nginx(nginx) => nginx.validate(),
            Domain::Frankenphp(_) | Domain::Generic => Ok(()),
        }
    }

    /// 产品声明的段名。
    pub fn sections(&self) -> Vec<&'static str> {
        match self {
            Domain::Php(php) => php.sections(),
            Domain::Nginx(nginx) => nginx.sections(),
            Domain::Frankenphp(_) | Domain::Generic => Vec::new(),
        }
    }

    /// 产品声明的输入：输入名 -> 声明；没有输入的返回 None。
    pub fn input_specs(&self) -> Option<&BTreeMap<String, frankenphp::InputSpec>> {
        match self {
            Domain::Frankenphp(frankenphp) => Some(&frankenphp.inputs),
            _ => None,
        }
    }

    /// 构建时要前置到 PATH 的输入目录：声明了 `bin = True` 的输入 -> `<值>/bin`。
    pub fn input_bins(&self, product: &Target) -> Vec<String> {
        match self {
            Domain::Frankenphp(frankenphp) => frankenphp
                .inputs
                .iter()
                .filter(|(_, spec)| spec.bin)
                .filter_map(|(name, _)| product.inputs.get(name))
                .map(|value| format!("{value}/bin"))
                .collect(),
            _ => Vec::new(),
        }
    }

    /// 产品自己的输入检查；通用层只负责解析和必填。
    pub fn validate_input(&self, name: &str, value: &str) -> Result<()> {
        match self {
            Domain::Frankenphp(frankenphp) => frankenphp.validate_input(name, value),
            _ => Ok(()),
        }
    }

    /// bundle 里 `[段名] default` 的条目名列表；没写返回空。
    pub fn section_default(&self, bundle: &Bundle, section: &str) -> Result<Vec<String>> {
        let Some(value) = bundle.domain.get(section) else {
            return Ok(Vec::new());
        };
        let table = value
            .as_table()
            .ok_or_else(|| anyhow::anyhow!("bundle 的 [{section}] 必须是表"))?;
        let allow_entry = section == "sapi" && matches!(self, Domain::Php(_));
        for key in table.keys() {
            if key == "default" || (allow_entry && key == "entry") {
                continue;
            }
            bail!("bundle 的 [{section}] 只支持 default；未知键 {key}");
        }
        let Some(value) = table.get("default") else {
            return Ok(Vec::new());
        };
        let list = value
            .as_array()
            .ok_or_else(|| anyhow::anyhow!("bundle 的 [{section}] default 必须是数组"))?;
        let mut out = Vec::new();
        for item in list {
            let name = item
                .as_str()
                .ok_or_else(|| anyhow::anyhow!("bundle 的 [{section}] default 里必须是字符串"))?;
            if name.is_empty() {
                bail!("bundle 的 [{section}] default 里有空名字");
            }
            if out.iter().any(|item: &String| item == name) {
                bail!("bundle 的 [{section}] default 重复: {name}");
            }
            out.push(name.to_owned());
        }
        Ok(out)
    }

    /// bundle 的 `[段名] entry` 覆盖入口名模板；目前只允许 PHP 的 `sapi`。
    pub fn section_entry(&self, bundle: &Bundle, section: &str) -> Result<Option<String>> {
        let Some(value) = bundle.domain.get(section) else {
            return Ok(None);
        };
        let table = value
            .as_table()
            .ok_or_else(|| anyhow::anyhow!("bundle 的 [{section}] 必须是表"))?;
        let Some(entry) = table.get("entry") else {
            return Ok(None);
        };
        if !(section == "sapi" && matches!(self, Domain::Php(_))) {
            bail!("bundle 的 [{section}] 不支持 entry");
        }
        let text = entry
            .as_str()
            .ok_or_else(|| anyhow::anyhow!("bundle 的 [{section}] entry 必须是字符串"))?;
        if text.trim().is_empty() {
            bail!("bundle 的 [{section}] entry 不能为空");
        }
        Ok(Some(text.to_owned()))
    }

    /// 产品声明的 thread_safety 段。
    pub fn thread_safety(&self) -> Option<&php::ThreadSafety> {
        match self {
            Domain::Php(php) => php.domain.thread_safety.as_ref(),
            Domain::Nginx(_) | Domain::Frankenphp(_) | Domain::Generic => None,
        }
    }

    /// bundle 的 `[thread_safety] default`；没写返回空串。
    pub fn thread_safety_default(&self, bundle: &Bundle) -> Result<String> {
        match self {
            Domain::Php(php) => php.thread_safety_default(bundle),
            Domain::Nginx(_) | Domain::Frankenphp(_) | Domain::Generic => Ok(String::new()),
        }
    }

    /// 选中值对应的 configure 参数。
    pub fn thread_safety_flags(&self, value: &str) -> Result<Vec<String>> {
        match self {
            Domain::Php(php) => php.thread_safety_flags(value),
            Domain::Nginx(_) | Domain::Frankenphp(_) | Domain::Generic => Ok(Vec::new()),
        }
    }
}

/// 本次线程模型：CLI > state > bundle 默认值。
pub fn effective_thread_safety(
    reg: &Registry,
    bundle: &Bundle,
    state: &str,
    cli: Option<&str>,
) -> Result<String> {
    let product = reg.product_any()?;
    let domain = for_product(product)?;
    let Some(ts) = domain.thread_safety() else {
        if cli.is_some_and(|value| !value.is_empty()) || !state.is_empty() {
            bail!(
                "{} 没有声明 thread_safety 段，不能使用 --thread-safety",
                product.id()
            );
        }
        return Ok(String::new());
    };

    let value = if let Some(cli) = cli {
        if cli.is_empty() {
            bail!("--thread-safety 不能是空值");
        }
        cli.to_owned()
    } else if !state.is_empty() {
        state.to_owned()
    } else {
        let default = domain.thread_safety_default(bundle)?;
        if default.is_empty() {
            bail!(
                "{} 声明了 thread_safety，但 bundle 没有 [thread_safety] default；\
                 用 --thread-safety 显式选择，或在 bundles/<产品>/<系列>.toml 里补默认值",
                product.id()
            );
        }
        default
    };

    if !ts.support.iter().any(|item| item == &value) {
        bail!(
            "{} 的 --thread-safety={value} 不受支持（支持：{}）",
            product.id(),
            ts.support.join(", ")
        );
    }
    Ok(value)
}

/// 允许出现在 Bundle `[target...]` 覆盖里的 domain 段字段（`<段>.default`）。
///
/// 白名单由各 domain 模块声明；`bundle.rs` 解析 target 表时按产品查这张表，
/// 没有 domain 段的产品返回空（target 里不允许任何段字段）。
pub fn target_section_fields(product: &str) -> &'static [&'static str] {
    match product {
        "php" => php::TARGET_SECTION_FIELDS,
        "nginx" => nginx::TARGET_SECTION_FIELDS,
        _ => &[],
    }
}

/// 按产品名选择领域层实现。
pub fn for_product(product: &Target) -> Result<Domain<'_>> {
    match product.name.as_str() {
        "php" => Ok(Domain::Php(php::Php::new(product)?)),
        "nginx" => Ok(Domain::Nginx(nginx::Nginx::new(product)?)),
        "frankenphp" => Ok(Domain::Frankenphp(frankenphp::Frankenphp::new(product)?)),
        // 有 domain 声明却没有解读者 → 报错，不能静默当通用产品
        _ if product.domain.is_some() => {
            bail!("{} 声明了 domain，但没有对应的领域层解读者", product.id())
        }
        _ => Ok(Domain::Generic),
    }
}

/// 把线程模型注入当前产品，供 plan / build / state 使用。
pub fn apply_thread_safety(reg: &mut Registry, value: &str) -> Result<()> {
    let product_id = reg.product_any()?.id();
    let product = reg
        .targets
        .get_mut(&product_id)
        .expect("product 目标刚刚检查过");
    product.selected_thread_safety = value.to_owned();
    Ok(())
}

/// 把 bundle 的 `[sapi] entry` 覆盖注入当前产品，供写入口时使用。
pub fn apply_entry_override(reg: &mut Registry, bundle: &Bundle) -> Result<()> {
    let product_id = reg.product_any()?.id();
    let mut override_entry: Option<String> = None;
    {
        let product = reg.product_any()?;
        let domain = for_product(product)?;
        for section in domain.sections() {
            if let Some(entry) = domain.section_entry(bundle, section)?
                && override_entry.replace(entry).is_some()
            {
                bail!("bundle 同时为多个段声明了 entry，入口只能有一个");
            }
        }
    }
    let product = reg
        .targets
        .get_mut(&product_id)
        .expect("product 目标刚刚检查过");
    product.entry_override = override_entry.unwrap_or_default();
    Ok(())
}

/// 本次追加给产品 configure 的参数：CLI > state > 空。
///
/// 只有 PHP 接受这个入口；其他产品给了值就报错。空值会被丢掉，所以只传
/// `--configure=` 等于清空之前记录的值。
pub fn effective_configure(
    reg: &Registry,
    state: &[String],
    cli: Option<&[String]>,
) -> Result<Vec<String>> {
    let product = reg.product_any()?;
    let domain = for_product(product)?;
    let supported = matches!(domain, Domain::Php(_));
    if !supported {
        if cli.is_some_and(|args| !args.is_empty()) || !state.is_empty() {
            bail!(
                "{} 没有声明 configure 段，不能使用 --configure",
                product.id()
            );
        }
        return Ok(Vec::new());
    }

    let source: Vec<String> = match cli {
        Some(args) => args.to_vec(),
        None => state.to_vec(),
    };
    let mut out = Vec::new();
    for arg in source {
        if arg.trim().is_empty() || out.contains(&arg) {
            continue;
        }
        out.push(arg);
    }
    Ok(out)
}

/// 把附加 configure 参数注入当前产品，供 plan / build / state 使用。
pub fn apply_configure(reg: &mut Registry, args: &[String]) -> Result<()> {
    let product_id = reg.product_any()?.id();
    let product = reg
        .targets
        .get_mut(&product_id)
        .expect("product 目标刚刚检查过");
    product.extra_configure = args.to_vec();
    Ok(())
}

/// 本次解析出的产品输入：声明 + CLI + state。
///
/// CLI 只接受产品声明过的输入；必填缺失、路径含空格、`~`、类型不对都直接报错。
/// `validate = false` 时只做解析，用于 `scheme` 这类不一定要构建的命令。
pub fn resolve_inputs(
    product: &Target,
    domain: &Domain<'_>,
    state: &BTreeMap<String, String>,
    root: &Path,
    cli: &BTreeMap<String, PathBuf>,
    validate: bool,
) -> Result<BTreeMap<String, String>> {
    let empty = BTreeMap::new();
    let declared = domain.input_specs().unwrap_or(&empty);
    for name in cli.keys() {
        if !declared.contains_key(name) {
            let flag = name.replace('_', "-");
            bail!("{} 没有声明 {name} 输入，不能使用 --{flag}", product.id());
        }
    }
    for name in state.keys() {
        if !declared.contains_key(name) {
            bail!(
                "state.json 里的输入 {name} 在 {} 的 domain 里没有声明",
                product.id()
            );
        }
    }

    let mut out = BTreeMap::new();
    for (name, input) in declared {
        let raw = match cli.get(name) {
            Some(path) => path.to_string_lossy().into_owned(),
            None => state.get(name).cloned().unwrap_or_default(),
        };
        if raw.trim().is_empty() {
            if input.required {
                let mut message = format!("{} 需要 --{}", product.id(), input.flag);
                if !input.desc.is_empty() {
                    message.push_str(&format!("\n        {}", input.desc));
                }
                for hint in &input.hint {
                    message.push_str(&format!("\n        {hint}"));
                }
                bail!("{message}");
            }
            continue;
        }
        let value = input_path(input, &raw, root, validate)?;
        if validate {
            domain.validate_input(name, &value)?;
        }
        out.insert(name.clone(), value);
    }
    Ok(out)
}

fn input_path(
    input: &frankenphp::InputSpec,
    raw: &str,
    root: &Path,
    validate: bool,
) -> Result<String> {
    let flag = &input.flag;
    if raw.contains(char::is_whitespace) {
        bail!("--{flag} 路径不能含空格：{raw}");
    }
    if raw.starts_with('~') {
        bail!("--{flag} 不展开 ~：{raw}（写绝对路径或相对 --root 的路径）");
    }
    let path = Path::new(raw);
    let path = if path.is_absolute() {
        path.to_path_buf()
    } else {
        root.join(path)
    };
    if validate {
        match input.kind.as_str() {
            "dir" if !path.is_dir() => {
                bail!("--{flag} 不是目录：{}", path.display());
            }
            "file" if !path.is_file() => {
                bail!("--{flag} 不是文件：{}", path.display());
            }
            _ => {}
        }
    }
    let value = if path.exists() {
        std::fs::canonicalize(&path)
            .with_context(|| format!("解析不了 --{flag} 路径 {}", path.display()))?
    } else {
        std::path::absolute(&path)
            .with_context(|| format!("解析不了 --{flag} 路径 {}", path.display()))?
    };
    Ok(value.display().to_string())
}

/// 把解析出的输入注入当前产品，供 plan / build / state 使用。
pub fn apply_inputs(reg: &mut Registry, values: &BTreeMap<String, String>) -> Result<()> {
    let product_id = reg.product_any()?.id();
    let product = reg
        .targets
        .get_mut(&product_id)
        .expect("product 目标刚刚检查过");
    product.inputs = values.clone();
    Ok(())
}

/// 选中的条目必须覆盖每个条目的 `requires`。
///
/// `section` 是段名（`sapi`），只用于错误信息里的命令行示例。
pub fn check_requires(
    product: &Target,
    section: &str,
    entries: &BTreeMap<String, BuildTarget>,
    selected: &TargetSelection,
) -> Result<()> {
    for name in selected.keys() {
        let Some(entry) = entries.get(name) else {
            continue;
        };
        for required in &entry.requires {
            if selected.contains_key(required) {
                continue;
            }
            let current = crate::sections::canonical(selected);
            let mut message = format!(
                "{}@{} --{section}={current} 不满足依赖：{name} 需要 {required}",
                product.name, product.series
            );
            if let Some(CheckFail::ErrorMsg { text }) = &entry.on_fail {
                message.push_str(&format!("\n        {text}"));
            }
            bail!(message);
        }
    }
    Ok(())
}

/// 选中的条目不能同时包含彼此的 `conflicts`。
///
/// `section` 是段名（`sapi`），只用于错误信息里的命令行示例。
pub fn check_conflicts(
    product: &Target,
    section: &str,
    entries: &BTreeMap<String, BuildTarget>,
    selected: &TargetSelection,
) -> Result<()> {
    for (name, entry) in entries {
        if !selected.contains_key(name) {
            continue;
        }
        for conflict in &entry.conflicts {
            if !selected.contains_key(conflict) {
                continue;
            }
            let current = crate::sections::canonical(selected);
            bail!(
                "{}@{} --{section}={current} 选择冲突：{name} 不能和 {conflict} 同时选中",
                product.name,
                product.series
            );
        }
    }
    Ok(())
}

/// 选中条目的 `conflicts` 必须引用同一段里存在的条目。
pub fn validate_conflict_refs(
    entries: &BTreeMap<String, BuildTarget>,
    at: &str,
    section: &str,
) -> Result<()> {
    for (name, entry) in entries {
        for conflict in &entry.conflicts {
            if !entries.contains_key(conflict) {
                bail!("{at}: {section} {name} 的 conflicts 引用了未声明的条目 {conflict}");
            }
        }
    }
    Ok(())
}

/// bundle 的段默认值必须对应产品声明过的段名。
pub fn check_bundle(reg: &Registry, bundle: &Bundle) -> Result<()> {
    let product = reg.product_any()?;
    let domain = for_product(product)?;
    let sections = domain.sections();
    for key in bundle.domain.keys() {
        if !sections.contains(&key.as_str()) {
            let available = if sections.is_empty() {
                "无".to_owned()
            } else {
                sections.join(", ")
            };
            bail!(
                "bundle 的 [{key}] 在 {} 的 domain 里没有对应段（可用：{available}）",
                product.id()
            );
        }
    }
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::recipe::{Kind, Registry};

    fn frankenphp() -> Target {
        Target {
            kind: Kind::Product,
            name: "frankenphp".into(),
            series: "1.14".into(),
            version: "1.14.0".into(),
            domain: Some(serde_json::json!({
                "php_path": {
                    "flag": "php-path",
                    "required": true,
                    "kind": "dir",
                    "bin": true,
                }
            })),
            ..Target::default()
        }
    }

    #[test]
    fn missing_required_input_names_the_flag() {
        let product = frankenphp();
        let layer = for_product(&product).unwrap();
        let err = resolve_inputs(
            &product,
            &layer,
            &BTreeMap::new(),
            Path::new("/root"),
            &BTreeMap::new(),
            false,
        )
        .unwrap_err()
        .to_string();
        assert!(err.contains("需要 --php-path"), "{err}");
    }

    #[test]
    fn unknown_input_is_rejected() {
        let product = frankenphp();
        let layer = for_product(&product).unwrap();
        let cli = BTreeMap::from([("other".to_owned(), PathBuf::from("/x"))]);
        let err = resolve_inputs(
            &product,
            &layer,
            &BTreeMap::new(),
            Path::new("/root"),
            &cli,
            false,
        )
        .unwrap_err()
        .to_string();
        assert!(err.contains("没有声明 other 输入"), "{err}");
    }

    #[test]
    fn relative_input_resolves_against_root() {
        let product = frankenphp();
        let layer = for_product(&product).unwrap();
        let root = std::env::temp_dir().join(format!("phprt-input-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&root);
        std::fs::create_dir_all(root.join("php")).unwrap();
        let cli = BTreeMap::from([("php_path".to_owned(), PathBuf::from("php"))]);
        let values =
            resolve_inputs(&product, &layer, &BTreeMap::new(), &root, &cli, false).unwrap();
        assert_eq!(
            values["php_path"],
            std::fs::canonicalize(root.join("php"))
                .unwrap()
                .display()
                .to_string()
        );
        let _ = std::fs::remove_dir_all(&root);
    }

    #[test]
    fn spaces_and_tilde_are_rejected() {
        let product = frankenphp();
        let layer = for_product(&product).unwrap();
        for value in ["/a b", "~/php"] {
            let cli = BTreeMap::from([("php_path".to_owned(), PathBuf::from(value))]);
            let err = resolve_inputs(
                &product,
                &layer,
                &BTreeMap::new(),
                Path::new("/root"),
                &cli,
                false,
            )
            .unwrap_err()
            .to_string();
            assert!(err.contains("--php-path"), "{value}: {err}");
        }
    }

    #[test]
    fn inputs_are_written_to_the_product() {
        let mut reg = Registry::from_targets(vec![frankenphp()]).unwrap();
        let values = BTreeMap::from([("php_path".to_owned(), "/php".to_owned())]);
        apply_inputs(&mut reg, &values).unwrap();
        assert_eq!(reg.product_any().unwrap().inputs["php_path"], "/php");
    }

    fn target_with_conflicts(conflicts: &[&str]) -> BuildTarget {
        BuildTarget {
            conflicts: conflicts.iter().map(|item| (*item).to_owned()).collect(),
            ..BuildTarget::default()
        }
    }

    #[test]
    fn selected_conflicts_are_rejected() {
        let product = Target {
            name: "php".into(),
            series: "8.6".into(),
            ..Target::default()
        };
        let entries = BTreeMap::from([
            ("embed".to_owned(), target_with_conflicts(&["embed-static"])),
            ("embed-static".to_owned(), BuildTarget::default()),
        ]);
        let selected: TargetSelection = ["embed", "embed-static"]
            .into_iter()
            .map(|name| (name.to_owned(), BTreeMap::new()))
            .collect();
        let err = check_conflicts(&product, "sapi", &entries, &selected)
            .unwrap_err()
            .to_string();
        assert!(err.contains("选择冲突"), "{err}");
        assert!(err.contains("embed-static"), "{err}");
    }

    #[test]
    fn conflict_names_must_exist_in_the_same_section() {
        let entries = BTreeMap::from([("embed".to_owned(), target_with_conflicts(&["missing"]))]);
        let err = validate_conflict_refs(&entries, "product:php", "sapi")
            .unwrap_err()
            .to_string();
        assert!(
            err.contains("conflicts 引用了未声明的条目 missing"),
            "{err}"
        );
    }
}
