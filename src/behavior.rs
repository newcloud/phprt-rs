//! 基于 ResolvedTarget 的行为求值。
//!
//! Recipe 只声明不可变的 `BuildDefinition`；依赖解析、Feature 选择、mode、
//! domain 段、Need 来源分支和变体由 ResolvedTarget / Registry 持有。这里按
//! 最终解析结果对声明行为做选择、展开，供 plan / render / build / 安装阶段
//! 消费，不回写 `BuildDefinition` 或 Target 的声明字段。

use std::collections::{BTreeMap, BTreeSet};

use anyhow::Result;

use crate::recipe::{
    FeatureAvailability, Kind, Need, NeedContribution, Registry, Selection, Target,
    feature_available,
};
use crate::render::{Ctx, expand};

/// 目标本次实际激活的 Feature 名。
///
/// - Product：由 Bundle / state / CLI 求解后写入 `selected_features`；
/// - Component：来自本次 `Selection`；
/// - Dep：来自 `dep_enabled`（调用方已经过默认值求值或 `with_dep_defaults`）。
///
/// 只保留目标声明里存在的 Feature，保持调用方给定的顺序。
pub fn active_features(
    target: &Target,
    sel: Option<&Selection>,
    dep_enabled: Option<&[String]>,
) -> Vec<String> {
    let mut out = Vec::new();
    match target.kind {
        Kind::Product => {
            for name in &target.selected_features {
                if target.features.contains_key(name) {
                    out.push(name.clone());
                }
            }
        }
        Kind::Component => {
            if let Some(selected) = sel.and_then(|sel| sel.features_of(target)) {
                for name in selected {
                    if target.features.contains_key(name) {
                        out.push(name.clone());
                    }
                }
            }
        }
        Kind::Dep => {
            if let Some(enabled) = dep_enabled {
                for name in enabled {
                    if name.starts_with('-') || name == "..." {
                        continue;
                    }
                    if target.features.contains_key(name) {
                        out.push(name.clone());
                    }
                }
            }
        }
        Kind::Tool => {}
    }
    out
}

/// 最终激活的依赖需求及归属（`needs` / `feature <名>`）。
///
/// 按逻辑槽去重并保留首次出现顺序。旧 `recipes/` 路径的 Product 已在加载期
/// 把 Feature needs 并入扁平 `target.needs`，这里保持原样；Component / Dep 的
/// Feature needs 对两条路径都按最终 Feature 集合求值。
pub fn needs_with_owner(
    target: &Target,
    sel: Option<&Selection>,
    dep_enabled: Option<&[String]>,
) -> Vec<(String, Need)> {
    let mut out: Vec<(String, Need)> = match target.kind {
        Kind::Tool => return Vec::new(),
        _ => target
            .needs
            .iter()
            .map(|need| ("needs".to_owned(), need.clone()))
            .collect(),
    };
    if target.definition.is_none() && target.kind == Kind::Product {
        return out;
    }
    let mut seen: BTreeSet<String> = out.iter().map(|(_, need)| need.slot().to_owned()).collect();
    for name in active_features(target, sel, dep_enabled) {
        if let Some(feature) = target.features.get(&name) {
            for need in &feature.needs {
                if seen.insert(need.slot().to_owned()) {
                    out.push((format!("feature {name}"), need.clone()));
                }
            }
        }
    }
    out
}

/// 最终激活的依赖需求：基础 `needs` + 激活 Feature 的 `needs`。
pub fn effective_needs(
    target: &Target,
    sel: Option<&Selection>,
    dep_enabled: Option<&[String]>,
) -> Vec<Need> {
    needs_with_owner(target, sel, dep_enabled)
        .into_iter()
        .map(|(_, need)| need)
        .collect()
}

/// 最终激活的 PHP 组件依赖及归属（`component_needs` / `feature <名>`）。
///
/// 与 [`needs_with_owner`] 平行：组件目标不进入 dep 槽，按名字去重并保留首次
/// 出现顺序。只有选中 Feature 时它的组件依赖才出现。
pub fn component_needs_with_owner(
    target: &Target,
    sel: Option<&Selection>,
    dep_enabled: Option<&[String]>,
) -> Vec<(String, String)> {
    if target.kind == Kind::Tool {
        return Vec::new();
    }
    let mut out: Vec<(String, String)> = target
        .component_needs
        .iter()
        .map(|name| ("component_needs".to_owned(), name.clone()))
        .collect();
    if target.definition.is_none() && target.kind == Kind::Product {
        return out;
    }
    let mut seen: BTreeSet<String> = out.iter().map(|(_, name)| name.clone()).collect();
    for name in active_features(target, sel, dep_enabled) {
        if let Some(feature) = target.features.get(&name) {
            for need in &feature.component_needs {
                if seen.insert(need.clone()) {
                    out.push((format!("feature {name}"), need.clone()));
                }
            }
        }
    }
    out
}

/// 最终激活的 PHP 组件依赖名。
pub fn effective_component_needs(
    target: &Target,
    sel: Option<&Selection>,
    dep_enabled: Option<&[String]>,
) -> Vec<String> {
    component_needs_with_owner(target, sel, dep_enabled)
        .into_iter()
        .map(|(_, name)| name)
        .collect()
}

/// 迁移包 Product 的 Feature configure / disable 参数。
///
/// 顺序沿用现有稳定装配顺序：启用 Feature 按启用顺序贡献 `configure`，随后
/// 未启用且可用的 Feature 按声明顺序贡献 `disable`。旧路径这些参数已经并入
/// `target.build`，返回空。
pub fn product_feature_configure_args(
    reg: &Registry,
    product: &Target,
    ctx: &Ctx<'_>,
) -> Result<Vec<String>> {
    if product.definition.is_none() {
        return Ok(Vec::new());
    }
    let selected: BTreeSet<&str> = product
        .selected_features
        .iter()
        .map(String::as_str)
        .collect();
    let mut raw: Vec<String> = Vec::new();
    for name in &product.selected_features {
        if let Some(def) = product.features.get(name) {
            for arg in &def.configure {
                if !raw.contains(arg) {
                    raw.push(arg.clone());
                }
            }
        }
    }
    for (name, def) in &product.features {
        if selected.contains(name.as_str()) {
            continue;
        }
        // 声明坏了但未被选中的 Feature 不阻断构建；与加载期默认值策略一致，
        // 只对可用 Feature 应用关闭参数。
        if !matches!(
            feature_available(reg, product, name),
            Ok(FeatureAvailability::Available)
        ) {
            continue;
        }
        for arg in &def.disable {
            if !raw.contains(arg) {
                raw.push(arg.clone());
            }
        }
    }
    let mut out = Vec::with_capacity(raw.len());
    for arg in raw {
        out.push(expand(&arg, ctx, reg)?);
    }
    Ok(out)
}

/// 目标在最终来源下的 Need 参数贡献；只对迁移包启用行为求值。
///
/// 保持 `NeedContribution` 的 owner / source 归属；参数模板在调用方用当前
/// `Ctx` 展开。
pub fn need_contributions<'a>(reg: &'a Registry, target: &Target) -> &'a [NeedContribution] {
    if target.definition.is_none() {
        return &[];
    }
    reg.need_contributions
        .get(&target.id())
        .map(Vec::as_slice)
        .unwrap_or(&[])
}

/// 迁移包 Product 的 `configure_options` 合并结果：基础值在前，启用的 Feature
/// 按启用顺序追加同一个选项的值。旧路径加载期已经合并到 `target.configure_options`。
pub fn product_configure_options(product: &Target) -> BTreeMap<String, Vec<String>> {
    let mut out = product.configure_options.clone();
    if product.definition.is_some() {
        for name in &product.selected_features {
            if let Some(def) = product.features.get(name) {
                for (key, values) in &def.configure_options {
                    out.entry(key.clone())
                        .or_default()
                        .extend(values.iter().cloned());
                }
            }
        }
    }
    out
}

/// 迁移包 Product 的有效产物：基础产物 + 选中 Feature 贡献的产物。
pub fn product_artifacts(product: &Target) -> Vec<String> {
    let mut out = product.artifacts.clone();
    if product.definition.is_some() {
        for name in &product.selected_features {
            if let Some(def) = product.features.get(name) {
                for artifact in &def.artifacts {
                    if !out.contains(artifact) {
                        out.push(artifact.clone());
                    }
                }
            }
        }
    }
    out
}

/// Product 安装后验证命令：基础 profile 之外的 Feature `verify` 声明。
pub fn product_feature_verify(product: &Target) -> Vec<String> {
    if product.definition.is_none() {
        return product.feature_verify.clone();
    }
    let mut out = Vec::new();
    for name in &product.selected_features {
        if let Some(def) = product.features.get(name) {
            out.extend(def.verify.iter().cloned());
        }
    }
    out
}
