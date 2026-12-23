//! Bundle Options 的作用域、合并与解析辅助。
//!
//! 这里只处理 Options 本身，不读取 TOML、不决定 Selection：
//! - `[component_options.<组件>.<作用域>]` 按组件线 / 产品系列匹配；
//! - `[dep_options.<槽>.<包@线>]` 按最终 `(slot, package, package_line)` 匹配；
//! - 跨层合并保持 `features` 的集合表达式语义和 `deps` 的按槽覆盖语义。

use std::collections::BTreeMap;
use std::path::PathBuf;

use crate::bind::BundleLayer;
use crate::spec::FeatureExpr;

/// 一块配置的来源：哪一层、哪个文件、哪张表。
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct OptionOrigin {
    pub layer: BundleLayer,
    pub source_file: PathBuf,
    pub table: String,
}

impl OptionOrigin {
    pub fn label(&self) -> String {
        format!("{} 的 [{}]", self.source_file.display(), self.table)
    }
}

/// `[component_options.<组件>."<作用域>"]` 的原始内容。
#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub struct ComponentOptions {
    pub mode: Option<String>,
    pub features: Option<FeatureExpr>,
    /// Some(map)：本层明确写了 `deps`；空 vec 表示清除该槽的转发。
    pub deps: Option<BTreeMap<String, Vec<String>>>,
    /// Some(map)：本层明确写了 `component_deps`；空 vec 仍表示选中该组件集成。
    pub component_deps: Option<BTreeMap<String, Vec<String>>>,
}

/// `[dep_options.<槽>."<包@线>"]` 的原始内容。
#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub struct DepOptions {
    pub variant: Option<String>,
    pub features: Option<FeatureExpr>,
}

/// 规范化后的组件 Options 作用域键。
#[derive(Debug, Clone, PartialEq, Eq, PartialOrd, Ord)]
pub struct ComponentOptionKey {
    pub component: String,
    /// 外部组件是组件版本线；bundled 组件是产品系列。
    pub scope: String,
}

/// 规范化后的依赖 Options 作用域键。
///
/// 同名包简写 `"2.15"` 在这里规范化为 `(slot, slot, "2.15")`；
/// 匹配时只比较最终 `(slot, package, line)`。
#[derive(Debug, Clone, PartialEq, Eq, PartialOrd, Ord)]
pub struct DepOptionKey {
    pub slot: String,
    pub package: String,
    pub line: String,
}

/// 合并后的一组组件 Options。
#[derive(Debug, Clone, Default)]
pub struct ResolvedComponentOptions {
    pub mode: Option<(String, OptionOrigin)>,
    /// 合并后真正生效的 feature 及其来源。
    pub features: BTreeMap<String, OptionOrigin>,
    /// 所有层里声明过的 feature 名（含被后续层关闭的 `-name`），用于离选校验与报错。
    pub declared_features: BTreeMap<String, OptionOrigin>,
    pub deps: BTreeMap<String, (Vec<String>, OptionOrigin)>,
    pub component_deps: BTreeMap<String, (Vec<String>, OptionOrigin)>,
}

/// 合并后的一组依赖 Options。
#[derive(Debug, Clone, Default)]
pub struct ResolvedDepOptions {
    pub variant: Option<(String, OptionOrigin)>,
    /// 合并后真正生效的默认 feature 及其来源。
    pub features: BTreeMap<String, OptionOrigin>,
    /// 所有层里声明过的 feature 名（含 `-name`），用于离选校验与报错。
    pub declared_features: BTreeMap<String, OptionOrigin>,
}

/// 校验依赖作用域写法，返回规范化的 `(package, line)`。
pub fn parse_dep_scope(slot: &str, raw: &str) -> Result<(String, String), String> {
    let raw = raw.trim();
    if raw.is_empty() {
        return Err("作用域不能为空".to_owned());
    }
    match raw.split_once('@') {
        Some((package, line)) => {
            if package.trim().is_empty() || line.trim().is_empty() {
                return Err(format!(
                    "dep_options.{slot} 的作用域 {raw:?} 不合法，应为 包@线 或 线"
                ));
            }
            if line.contains('@') || package.contains('@') {
                return Err(format!(
                    "dep_options.{slot} 的作用域 {raw:?} 不合法，应为 包@线 或 线"
                ));
            }
            Ok((package.to_owned(), line.to_owned()))
        }
        None => Ok((slot.to_owned(), raw.to_owned())),
    }
}

/// 把一层配置合并到已有的组件 Options 上。
pub fn apply_component_options(
    target: &mut ResolvedComponentOptions,
    raw: &ComponentOptions,
    origin: &OptionOrigin,
) {
    if let Some(mode) = &raw.mode {
        target.mode = Some((mode.clone(), origin.clone()));
    }
    if let Some(expr) = &raw.features {
        record_declared_features(&mut target.declared_features, expr, origin);
        apply_features(&mut target.features, expr, origin);
    }
    if let Some(deps) = &raw.deps {
        for (slot, list) in deps {
            if list.is_empty() {
                target.deps.remove(slot);
            } else {
                target
                    .deps
                    .insert(slot.clone(), (list.clone(), origin.clone()));
            }
        }
    }
    if let Some(component_deps) = &raw.component_deps {
        for (target_name, list) in component_deps {
            target.component_deps.insert(
                target_name.clone(),
                (list.clone(), origin.clone()),
            );
        }
    }
}

/// 把一层配置合并到已有的依赖 Options 上。
pub fn apply_dep_options(target: &mut ResolvedDepOptions, raw: &DepOptions, origin: &OptionOrigin) {
    if let Some(variant) = &raw.variant {
        target.variant = Some((variant.clone(), origin.clone()));
    }
    if let Some(expr) = &raw.features {
        record_declared_features(&mut target.declared_features, expr, origin);
        apply_features(&mut target.features, expr, origin);
    }
}

fn record_declared_features(
    declared: &mut BTreeMap<String, OptionOrigin>,
    expr: &FeatureExpr,
    origin: &OptionOrigin,
) {
    for name in expr.on.iter().chain(expr.off.iter()) {
        declared.insert(name.clone(), origin.clone());
    }
}

/// 后层 `features` 以前层结果为 base 求值，并保留每个生效 feature 的来源。
pub fn apply_features(
    current: &mut BTreeMap<String, OptionOrigin>,
    expr: &FeatureExpr,
    origin: &OptionOrigin,
) {
    let base: Vec<String> = current.keys().cloned().collect();
    let evaluated = expr.eval(&base);
    let evaluated: std::collections::BTreeSet<String> = evaluated.into_iter().collect();
    current.retain(|name, _| evaluated.contains(name));
    for name in evaluated {
        if expr.on.contains(&name) || !expr.extend || expr.empty {
            current.insert(name, origin.clone());
        } else {
            // extend 只保留 base 或在 base 上新增；新增项来自本层。
            current.entry(name).or_insert_with(|| origin.clone());
        }
    }
}
