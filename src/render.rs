use std::collections::{BTreeMap, BTreeSet};

use anyhow::{Result, anyhow, bail};
use phprt_build::Cmd;
use serde::Serialize;

use crate::flow;
use crate::layout;
use crate::linker;
use crate::recipe::{Kind, Registry, Selection, Strategy, Target, TargetSelection, TargetValue};
use crate::state::ProjectState;

#[derive(Debug, Serialize)]
pub struct Sim {
    pub root: String,
    pub tree: String,
    /// 运行时共享库布局。
    pub dependency_layout: String,
    /// 本次选用的 Platform Bundle 名字；旧调用可能为空。
    #[serde(default, skip_serializing_if = "String::is_empty")]
    pub platform_bundle: String,
    /// 本次各段选择：段名 -> 条目名 -> 配置。
    #[serde(flatten)]
    pub sections: BTreeMap<String, TargetSelection>,
    /// 本次启用的产品 feature；没有时省略。
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub features: Vec<String>,
    /// 实际使用的编译器档位；产品没有声明时为 null。
    pub toolchain: Option<ToolchainReport>,
    /// 本次 Linker 的偏好链、解析结果和注入状态；始终存在。
    pub linker: LinkerReport,
    /// 本次 LTO 是否启用、来源和实际配方。
    pub lto: LtoReport,
    /// 本次用到的构建工具（host + built）。
    pub tools: Vec<ToolReport>,
    /// 宿主缺少的构建命令和安装命令；没有缺失项时为 null。
    pub host_commands: Option<crate::host_commands::Report>,
    pub order: Vec<Node>,
    /// 组件对父产品依赖变体的否定约束；没有时省略。
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub constraints: Vec<Constraint>,
    /// 本次运行时布局的落地预览：入口节点 -> rpath / 复制。
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub runtime: Vec<RuntimeReport>,
}

/// 一个入口节点的运行时布局预览。
#[derive(Debug, Serialize)]
pub struct RuntimeReport {
    /// 节点 id，如 `product:nginx@1.31.10`。
    pub node: String,
    /// `link-time` / `install-time` / `prebuilt-fallback`。
    pub mode: String,
    #[serde(default, skip_serializing_if = "String::is_empty")]
    pub rpath: String,
    /// product-local 的复制目标；shared-opt 为空。
    #[serde(default, skip_serializing_if = "String::is_empty")]
    pub copy: String,
}

/// 一条组件约束：父产品主 unit 对某个依赖的链接方式或线程模型被限制。
#[derive(Debug, Serialize)]
pub struct Constraint {
    /// 规则标识。
    pub id: String,
    /// 被约束的依赖槽；线程模型约束时省略。
    #[serde(default, skip_serializing_if = "String::is_empty")]
    pub dep: String,
    /// 方向：目前只有 `parent`。
    pub unit: String,
    /// 不允许的链接方式；线程模型约束时省略。
    #[serde(default, skip_serializing_if = "String::is_empty")]
    pub variant: String,
    /// 不允许的线程模型；链接约束时省略。
    #[serde(default, skip_serializing_if = "String::is_empty")]
    pub thread_safety: String,
    /// 允许的取值（链接约束是剩余变体，线程模型约束是剩余取值）。
    pub only: Vec<String>,
    /// 声明方组件。
    pub by: String,
    /// 声明生效的挂载方式。
    pub mode: String,
    /// 可选原因；为空时不输出。
    #[serde(default, skip_serializing_if = "String::is_empty")]
    pub reason: String,
}

#[derive(Debug, Serialize)]
pub struct LinkerReport {
    /// `preference` / `requirement`。
    pub strength: String,
    /// `bundle` / `cli` / `implicit`。
    pub source: String,
    /// 候选链，如 `["mold", "bfd"]`。
    pub chain: Vec<String>,
    /// 解析后的值；全部不可用时为 null。
    pub value: Option<String>,
    pub used_fallback: bool,
    /// 是否向 Build Flow 注入参数。
    pub injected: bool,
    #[serde(default, skip_serializing_if = "String::is_empty")]
    pub executable: String,
    #[serde(default, skip_serializing_if = "String::is_empty")]
    pub version: String,
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub platforms: Vec<String>,
}

impl LinkerReport {
    fn from_resolved(resolved: &linker::Resolved, probe: Option<&linker::Probed>) -> Self {
        let request = resolved.request();
        let (value, platforms) = match resolved {
            linker::Resolved::System { .. } => (Some("system".to_owned()), Vec::new()),
            linker::Resolved::Named { name, entry, .. } => {
                (Some(name.clone()), entry.platforms.clone())
            }
            linker::Resolved::Unavailable { .. } => (None, Vec::new()),
        };
        Self {
            strength: request.strength.as_str().to_owned(),
            source: request.source.as_str().to_owned(),
            chain: request.chain_strings(),
            value,
            used_fallback: matches!(
                resolved,
                linker::Resolved::Named {
                    used_fallback: true,
                    ..
                }
            ),
            injected: resolved.injected(),
            executable: probe.map(|p| p.executable.clone()).unwrap_or_default(),
            version: probe.map(|p| p.version.clone()).unwrap_or_default(),
            platforms,
        }
    }
}

/// 本次 LTO 的两个独立作用域。
#[derive(Debug, Serialize)]
pub struct LtoReport {
    pub product: LtoScopeReport,
    pub build_environment: LtoScopeReport,
}

#[derive(Debug, Serialize)]
pub struct LtoScopeReport {
    pub enabled: bool,
    /// `cli` / `state` / `product_bundle` / `platform_bundle` / `default`。
    pub source: String,
    /// 启用的编译器族；关闭时为空。
    #[serde(default, skip_serializing_if = "String::is_empty")]
    pub family: String,
    #[serde(default, skip_serializing_if = "String::is_empty")]
    pub compiler: String,
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub compile: Vec<String>,
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub link: Vec<String>,
    #[serde(default, skip_serializing_if = "String::is_empty")]
    pub archive_tool: String,
    #[serde(default, skip_serializing_if = "String::is_empty")]
    pub plugin: String,
    #[serde(default, skip_serializing_if = "String::is_empty")]
    pub note: String,
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub allowed_linkers: Vec<String>,
}

impl LtoScopeReport {
    fn from_effective(lto: &crate::lto::Effective) -> Self {
        let recipe = lto.recipe.as_ref();
        Self {
            enabled: lto.enabled,
            source: lto.source.as_str().to_owned(),
            family: lto.family.clone(),
            compiler: lto
                .compiler
                .as_ref()
                .map(|facts| format!("{} {} triple={}", facts.cc, facts.gcc, facts.triple))
                .unwrap_or_default(),
            compile: recipe.map(|item| item.compile.clone()).unwrap_or_default(),
            link: recipe.map(|item| item.link.clone()).unwrap_or_default(),
            archive_tool: recipe
                .map(|item| item.archive_tool.clone())
                .unwrap_or_default(),
            allowed_linkers: recipe
                .map(|item| item.allowed_linkers.clone())
                .unwrap_or_default(),
            plugin: lto.plugin.clone(),
            note: lto.note.clone(),
        }
    }
}

#[derive(Debug, Serialize)]
pub struct ToolchainReport {
    /// 显式选择的编译器族（gcc / clang）；未显式选择为空。
    #[serde(default, skip_serializing_if = "String::is_empty")]
    pub family: String,
    /// 编译器族来源：cli / state / bundle；未显式选择为空。
    #[serde(default, skip_serializing_if = "String::is_empty")]
    pub source: String,
    /// Bundle 回退或选择说明。
    #[serde(default, skip_serializing_if = "String::is_empty")]
    pub note: String,
    pub cc: String,
    pub gcc: String,
    pub cxx: String,
    pub gxx: String,
    pub triple: String,
    pub arch: String,
    /// 不在 PATH 的编译器命令；空数组表示齐全。
    pub missing: Vec<String>,
    pub gcc_band: String,
    pub gxx_band: String,
    pub cflags: String,
    pub cxxflags: String,
}

#[derive(Debug, Serialize)]
pub struct ToolReport {
    pub name: String,
    pub version: String,
    pub provider: String,
    pub prefix: String,
    /// built 工具被哪些节点使用（按名字去重）。
    #[serde(default, rename = "for", skip_serializing_if = "Vec::is_empty")]
    pub for_nodes: Vec<String>,
    /// 使用它的节点覆盖了全部非工具节点；文本用 `all nodes` 折叠。
    #[serde(default, skip_serializing_if = "is_false")]
    pub for_all: bool,
    /// 解析失败时的原因；正常为空。
    #[serde(default, skip_serializing_if = "String::is_empty")]
    pub reason: String,
}

#[derive(Debug, Serialize)]
pub struct Node {
    pub id: String,
    pub kind: String,
    pub name: String,
    pub version: String,
    pub line: String,
    /// dep 的构建变体：shared / static；不区分变体的 dep 和其他节点为空。
    #[serde(default, skip_serializing_if = "String::is_empty")]
    pub variant: String,
    /// dep 的具体包；普通节点为空。
    #[serde(default, skip_serializing_if = "String::is_empty")]
    pub package: String,
    pub source: String,
    pub mode: String,
    pub strategy: String,
    /// 编译器参数怎么传：`wrapper` / `env`；fold 组件（随产品编译）为空。
    #[serde(default, skip_serializing_if = "String::is_empty")]
    pub ccwrap: String,
    pub url: String,
    pub sha256: String,
    pub unpack: String,
    pub prefix: String,
    pub needs: Vec<String>,
    pub tools: Vec<String>,
    pub modules: Vec<String>,
    pub deps: Vec<DepNode>,
    pub features: Vec<String>,
    pub configure: Vec<String>,
    pub steps: Vec<String>,
    pub make: Vec<String>,
    pub artifacts: Vec<String>,
    pub ini: String,
    pub ini_dir: String,
    pub ini_lines: Vec<String>,
    pub source_path: String,
    /// 该节点实际采用的 Linker 注入方式；`system` / 工具节点为空。
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub linker: Option<String>,
    /// 产品输入：输入名 -> 绝对路径；非产品节点为空。
    #[serde(default, skip_serializing_if = "BTreeMap::is_empty")]
    pub inputs: BTreeMap<String, String>,
    /// 工具节点：谁需要这一版（按名字去重）。其他节点为空。
    #[serde(default, rename = "for", skip_serializing_if = "Vec::is_empty")]
    pub for_nodes: Vec<String>,
    /// 使用它的节点覆盖了全部非工具节点。
    #[serde(default, skip_serializing_if = "is_false")]
    pub for_all: bool,
}

fn is_false(value: &bool) -> bool {
    !*value
}

#[derive(Debug, Serialize)]
pub struct DepNode {
    /// 依赖名；也是 `dep:NAME` 里的名字。
    pub name: String,
    pub features: Vec<String>,
}

/// 一次构建跑多个库形态变体时的命令组。
#[derive(Debug, Serialize)]
pub(crate) struct Ctx<'a> {
    pub(crate) tree: &'a str,
    /// 当前用户安装目标，用于隔离不同 Bundle 实例的路径。
    pub(crate) target: String,
    pub(crate) build: String,
    /// 构建目录的根（`--build-dir`），跨产品共享。
    pub(crate) build_root: String,
    pub(crate) prefix: String,
    /// 依赖槽 -> opt 条目前缀（含 build_id）；`{dep:名字}` 用它。
    pub(crate) deps: BTreeMap<String, String>,
    /// opt 存储根；`{deps}` 用它。
    pub(crate) deps_dir: String,
    /// 产品输入：输入名 -> 绝对路径。
    pub(crate) inputs: BTreeMap<String, String>,
    /// 当前 recipe 所在的 Package 目录（绝对路径）；只给 tool feature 的 make 用
    /// （`{package_dir}/patches/...`），其他节点为空，写了 `{package_dir}` 报错。
    #[serde(skip)]
    pub(crate) package_dir: String,
}

#[allow(clippy::too_many_arguments)]
pub fn build(
    reg: &Registry,
    order: &[&Target],
    root: &str,
    target_name: &str,
    sel: &Selection,
    features: &BTreeMap<String, Vec<String>>,
    static_link: bool,
    layout: crate::config::DependencyLayout,
    dep_variants: &BTreeMap<String, String>,
    prepared: &crate::Prepared<'_>,
) -> Result<Sim> {
    let product = reg.product_any()?;
    let main = if static_link {
        crate::variant::Variant::Static
    } else {
        crate::variant::Variant::Shared
    };
    let requests = crate::build::variant_requests(reg, sel, features, order, main, dep_variants)?;
    // 只用于展示：变体本身已经在 requests 里体现。
    let mut constraints: Vec<Constraint> = crate::variant::active_conflicts(sel, order)
        .into_iter()
        .map(|rule| {
            let target = reg
                .get(&format!("dep:{}", rule.dep))
                .ok_or_else(|| anyhow::anyhow!("依赖 {} 不在 registry 里", rule.dep))?;
            Ok(Constraint {
                id: rule.id,
                dep: rule.dep,
                unit: rule.unit,
                variant: rule.variant.as_str().to_owned(),
                thread_safety: String::new(),
                only: crate::variant::allowed_variants(target, &[rule.variant])
                    .iter()
                    .map(|item| item.as_str().to_owned())
                    .collect(),
                by: rule.by,
                mode: rule.mode,
                reason: rule.reason,
            })
        })
        .collect::<Result<Vec<_>>>()?;
    let thread_support: Vec<String> = crate::domain::for_product(product)?
        .thread_safety()
        .map(|ts| ts.support.clone())
        .unwrap_or_default();
    for rule in crate::variant::active_thread_safety_conflicts(sel, order) {
        constraints.push(Constraint {
            id: rule.id,
            dep: String::new(),
            unit: "parent".to_owned(),
            variant: String::new(),
            thread_safety: rule.value.clone(),
            only: thread_support
                .iter()
                .filter(|value| *value != &rule.value)
                .cloned()
                .collect(),
            by: rule.by,
            mode: rule.mode,
            reason: rule.reason,
        });
    }
    let resolution = &prepared.tools;
    let root_path = std::path::Path::new(root);
    let tree = layout::display_path(
        root_path,
        &layout::tree_path(root_path, target_name, &product.version),
    );
    let tools_dir = layout::display_path(root_path, &layout::tools_dir(root_path));
    // 依赖条目的前缀带 build_id；预览拿不到最终哈希，用 `<build_id>` 占位。
    let opt_path = layout::opt_dir(root_path);
    let opt_dir = layout::display_path(root_path, &opt_path);
    // shared-opt 的 rpath 是绝对路径；预览按真实 opt 根显示，不缩成相对路径。
    let opt_abs = opt_path.display().to_string();
    let runtime_prefixes: BTreeMap<String, String> = order
        .iter()
        .filter(|t| t.kind == Kind::Dep)
        .map(|t| {
            (
                t.name.clone(),
                format!("{opt_abs}/{}-{}-<build_id>", t.build_key(), t.version),
            )
        })
        .collect();
    let dep_prefixes: BTreeMap<String, String> = order
        .iter()
        .filter(|t| t.kind == Kind::Dep)
        .map(|t| {
            (
                t.name.clone(),
                format!("{opt_dir}/{}-{}-<build_id>", t.build_key(), t.version),
            )
        })
        .collect();
    // 工具版本 -> 使用它的节点 id；展示时换成名字并折叠 all nodes。
    let mut consumers: BTreeMap<(String, String), BTreeSet<String>> = BTreeMap::new();
    let mut node_names: BTreeMap<String, String> = BTreeMap::new();
    let mut non_tool = 0;
    for node in order.iter().filter(|node| node.kind != Kind::Tool) {
        non_tool += 1;
        node_names.insert(node.id(), node.name.clone());
        for tool in resolution.tools_of(&node.id()) {
            if tool.provider == crate::tools::Provider::Store {
                consumers
                    .entry((tool.name.clone(), tool.version.clone()))
                    .or_default()
                    .insert(node.id());
            }
        }
    }
    let consumers_of = |name: &str, version: &str| -> (Vec<String>, bool) {
        let Some(ids) = consumers.get(&(name.to_owned(), version.to_owned())) else {
            return (Vec::new(), false);
        };
        let mut names: Vec<String> = ids
            .iter()
            .filter_map(|id| node_names.get(id).cloned())
            .collect();
        names.sort();
        names.dedup();
        (names, non_tool > 1 && ids.len() == non_tool)
    };
    let mut nodes = Vec::new();

    // 每个 dep 变体是一个独立构建节点；产品和组件各一个。
    let mut expanded: Vec<Target> = Vec::new();
    for t in order {
        if t.kind == Kind::Dep {
            for variant in crate::variant::variants_of(&requests, &t.name) {
                expanded.push(crate::variant::target_for_variant(t, variant)?);
            }
        } else {
            expanded.push((*t).clone());
        }
    }

    for t in &expanded {
        let mode = if t.kind == Kind::Component {
            Some(sel.mode_of(t))
        } else {
            None
        };
        let strategy = match (&mode, t.kind) {
            (Some(mode), Kind::Component) => Some(reg.product_mode(t, mode)?.strategy_kind()?),
            _ => None,
        };
        let linker_usage = linker::target_usage(
            &prepared.linker,
            t.kind,
            t.build.as_ref(),
            linker::cmake_version(resolution.tools_of(&t.id())),
        )?;

        let prefix = match t.kind {
            Kind::Dep => dep_prefixes
                .get(&t.name)
                .cloned()
                .unwrap_or_else(|| format!("{opt_dir}/{}-{}-<build_id>", t.build_key(), t.version)),
            Kind::Tool => format!("{tools_dir}/{}-{}-<build_id>", t.name, t.version),
            _ => tree.clone(),
        };
        let build_dir = layout::build_dir_of(target_name, product, t, &opt_path);
        // 预编译包解压到安装前缀；没有源码包的工具也在前缀里执行安装命令。
        let work = if t.kind == Kind::Tool && (t.prebuilt || t.url.is_empty()) {
            prefix.clone()
        } else {
            build_dir.clone()
        };
        let ctx = Ctx {
            tree: &tree,
            target: target_name.to_owned(),
            build: work.clone(),
            build_root: std::path::Path::new(root)
                .join(layout::build_dir_name())
                .display()
                .to_string(),
            prefix: prefix.clone(),
            deps: dep_prefixes.clone(),
            deps_dir: opt_dir.clone(),
            inputs: product.inputs.clone(),
            package_dir: String::new(),
        };

        let mut configure = match t.kind {
            Kind::Component if strategy == Some(Strategy::Fold) => {
                let mut out = component_configure(reg, t, sel, &ctx)?;
                if let Some(mode) = mode.as_deref() {
                    out.extend(fold_templates(reg, product, t, mode, &ctx)?);
                }
                out
            }
            Kind::Component => component_configure(reg, t, sel, &ctx)?,
            _ => Vec::new(),
        };
        let mut make = Vec::new();

        // 非 managed 的槽不生成节点，也不列在 needs 里（等价于没有这个依赖）。
        // 最终激活的 Feature needs 按 ResolvedTarget 的行为求值结果参与，不回写声明。
        let dep_enabled: Option<Vec<String>> = if t.kind == Kind::Dep {
            features.get(&t.name).cloned()
        } else {
            None
        };
        let mut needs: Vec<String> =
            crate::behavior::effective_needs(t, Some(sel), dep_enabled.as_deref())
                .into_iter()
                .filter(|need| reg.dep_source(need.slot()) == crate::recipe::DepSource::Managed)
                .map(|need| format!("dep:{}", need.slot()))
                .collect();
        for (_, name) in crate::behavior::component_needs_with_owner(t, Some(sel), None) {
            needs.push(format!("component:{name}"));
        }
        for need in t.runtime_lib_needs() {
            if reg.dep_source(need.slot()) == crate::recipe::DepSource::Managed {
                needs.push(format!("dep:{}", need.slot()));
            }
        }
        let tools: Vec<String> = resolution
            .tools_of(&t.id())
            .iter()
            .map(|tool| {
                if tool.version.is_empty() {
                    format!("{} ({})", tool.name, tool.provider.as_str())
                } else {
                    format!(
                        "{} {} ({})",
                        tool.name,
                        tool.version,
                        tool.provider.as_str()
                    )
                }
            })
            .collect();
        let enabled_features: Vec<String> = crate::behavior::active_features(
            t,
            Some(sel),
            if t.kind == Kind::Dep {
                features.get(&t.name).map(Vec::as_slice)
            } else {
                None
            },
        );

        if t.kind == Kind::Dep {
            let extra = dep_configure(reg, t, features.get(&t.name), &ctx)?;
            let flow = t
                .build
                .as_ref()
                .ok_or_else(|| anyhow!("dep:{} 缺少 build", t.name))?;
            let mut plan = match t.variant {
                Some(variant) => flow::explain_variant(flow, variant, &extra, &ctx, reg)?.plan,
                None => flow::explain(flow, &extra, &ctx, reg)?,
            };
            if let Some(usage) = &linker_usage {
                linker::apply_to_plan(usage, &mut plan)?;
            }
            append_dep_feature_make(reg, t, features.get(&t.name), &ctx, &mut plan)?;
            configure = plan.configure_list();
            make = plan.make_lines();
        }

        if t.kind == Kind::Tool
            && let Some(flow) = &t.build
        {
            let plan = flow::explain(flow, &[], &ctx, reg)?;
            configure = plan.configure_list();
            make = plan.make_lines();
        }

        // 产品的 configure 追加 fold 组件的参数和内置组件的关闭参数。
        if t.kind == Kind::Product {
            let product_ctx = Ctx {
                tree: &tree,
                target: target_name.to_owned(),
                build: build_dir.clone(),
                build_root: std::path::Path::new(root)
                    .join(layout::build_dir_name())
                    .display()
                    .to_string(),
                prefix: tree.clone(),
                deps: dep_prefixes.clone(),
                deps_dir: opt_dir.clone(),
                inputs: product.inputs.clone(),
                package_dir: String::new(),
            };
            let extra = product_configure_extra(reg, t, sel, &product_ctx)?;
            let flow = t
                .build
                .as_ref()
                .ok_or_else(|| anyhow!("product:{} 缺少 build", t.name))?;
            let mut plan = flow::explain(flow, &extra, &product_ctx, reg)?;
            if let Some(usage) = &linker_usage {
                linker::apply_to_plan(usage, &mut plan)?;
            }
            plan.dedupe_configure_args();
            configure = plan.configure_list();
            make = plan.make_lines();
        }

        let mut unpack = match t.kind {
            Kind::Component => String::new(),
            Kind::Tool if t.url.is_empty() => String::new(),
            Kind::Tool if t.prebuilt => work.clone(),
            _ => build_dir.clone(),
        };
        let mut steps = Vec::new();
        let mut artifacts = match t.kind {
            Kind::Dep => t.dep_artifacts(),
            Kind::Product => crate::behavior::product_artifacts(t),
            _ => t.artifacts.clone(),
        };
        let mut ini = String::new();
        let mut ini_dir = String::new();
        let mut ini_lines = t.ini_lines.clone();

        match (t.kind, strategy) {
            (Kind::Component, Some(Strategy::Standalone)) => {
                let mode_name = mode.clone().unwrap_or_default();
                let def = reg.product_mode(t, &mode_name)?;
                let flags = configure.join(" ");
                unpack = if t.source == "bundled" {
                    layout::component_build_dir(target_name, product, &t.name)
                } else {
                    build_dir.clone()
                };
                steps = def
                    .steps
                    .iter()
                    .map(|step| {
                        let step = step
                            .replace("{name}", &t.name)
                            .replace("{product}", ctx.tree)
                            .replace("{product_version}", &product.version)
                            .replace("{flags}", &flags)
                            .replace("{build}", &ctx.build)
                            .replace("{prefix}", &ctx.prefix);
                        expand(&step, &ctx, reg)
                    })
                    .collect::<Result<Vec<_>>>()?;
                if artifacts.is_empty() {
                    artifacts = def
                        .artifacts
                        .iter()
                        .map(|pattern| pattern.replace("{name}", &t.name))
                        .collect();
                }
                if let Some(dir) = register_action(product, &mode_name)
                    .and_then(|register| product.profile.register_dir(register))
                    && !t.ini.is_empty()
                {
                    ini = t.ini.clone();
                    ini_dir = dir.to_owned();
                    if ini_lines.is_empty() {
                        ini_lines = vec![format!("extension={}.so", t.name)];
                    }
                }
                needs.push(product.id());
            }
            (Kind::Component, Some(Strategy::Fold)) => {
                ini.clear();
                ini_lines.clear();
                if !t.ini.is_empty() {
                    ini.clear();
                }
            }
            (Kind::Product, _) => {
                for name in &t.components {
                    let component = reg.component(name)?;
                    let mode_name = sel.mode_of(component);
                    if reg.product_mode(component, &mode_name)?.strategy_kind()? == Strategy::Fold {
                        artifacts.extend(
                            reg.product_mode(component, &mode_name)?
                                .artifacts
                                .iter()
                                .map(|pattern| pattern.replace("{name}", &component.name)),
                        );
                    }
                }
                let domain = crate::domain::for_product(t)?;
                for section in domain.sections() {
                    let Some(entries) = domain.entries(section) else {
                        continue;
                    };
                    let selected = t.selected_sections.get(section);
                    for (name, target) in entries {
                        if selected.is_some_and(|selection| selection.contains_key(name)) {
                            artifacts.extend(target.artifacts.iter().cloned());
                        }
                    }
                }
                dedupe(&mut artifacts);
            }
            _ => {}
        }

        let dep_nodes = if t.kind == Kind::Component {
            sel.deps_of(t)
                .map(|(name, feats)| DepNode {
                    name: name.clone(),
                    features: feats.clone(),
                })
                .collect()
        } else {
            Vec::new()
        };

        nodes.push(Node {
            id: t.id(),
            kind: t.kind.as_str().to_owned(),
            name: t.name.clone(),
            version: t.version.clone(),
            line: t.line.clone(),
            variant: t.variant.map(|v| v.as_str().to_owned()).unwrap_or_default(),
            package: if t.kind == Kind::Dep && t.package != t.name {
                t.package.clone()
            } else {
                String::new()
            },
            source: if t.kind == Kind::Component {
                t.source.clone()
            } else {
                String::new()
            },
            mode: mode.unwrap_or_default(),
            strategy: strategy.map(|s| s.as_str()).unwrap_or_default().to_owned(),
            ccwrap: String::new(),
            url: t.url.clone(),
            sha256: t.sha256.clone(),
            unpack,
            prefix,
            needs,
            tools,
            modules: t.modules.clone(),
            deps: dep_nodes,
            features: enabled_features,
            configure,
            steps,
            make,
            artifacts,
            ini,
            ini_dir,
            ini_lines,
            source_path: t.source_path.clone(),
            linker: linker_usage.as_ref().map(|usage| usage.label()),
            inputs: if t.kind == Kind::Product {
                t.inputs.clone()
            } else {
                BTreeMap::new()
            },
            for_nodes: if t.kind == Kind::Tool {
                consumers_of(&t.name, &t.version).0
            } else {
                Vec::new()
            },
            for_all: t.kind == Kind::Tool && consumers_of(&t.name, &t.version).1,
        });
    }

    // 同一个工具既"解析到"又"解析不出"时，汇总列表只留解析不出那条：
    // 产品要求"有就行"、某个依赖要求"能用"，两条并存看着自相矛盾。
    let unresolved_names: BTreeSet<&str> = resolution
        .unresolved
        .iter()
        .map(|item| item.name.as_str())
        .collect();
    let mut reports: Vec<ToolReport> = resolution
        .report()
        .into_iter()
        .filter(|tool| !unresolved_names.contains(tool.name.as_str()))
        .map(|tool| {
            let (for_nodes, for_all) = consumers_of(&tool.name, &tool.version);
            ToolReport {
                name: tool.name.clone(),
                version: tool.version.clone(),
                provider: tool.provider.as_str().to_owned(),
                // 工具前缀带签名，预览拿不到，和依赖一样用 `<build_id>` 占位。
                prefix: tool
                    .prefix
                    .as_ref()
                    .map(|prefix| {
                        layout::display_path(root_path, prefix)
                            .replace(layout::BUILD_ID_PLACEHOLDER, "<build_id>")
                    })
                    .unwrap_or_default(),
                for_nodes,
                for_all,
                reason: String::new(),
            }
        })
        .collect();
    // plan 不因工具缺失失败：解析不出来的按名字去重列出来。
    let mut missing: BTreeMap<&str, &str> = BTreeMap::new();
    for item in &resolution.unresolved {
        missing
            .entry(item.name.as_str())
            .or_insert(item.reason.as_str());
    }
    for (name, reason) in missing {
        reports.push(ToolReport {
            name: name.to_owned(),
            version: String::new(),
            provider: "missing".to_owned(),
            prefix: String::new(),
            for_nodes: Vec::new(),
            for_all: false,
            reason: reason.to_owned(),
        });
    }
    let toolchain = match &prepared.toolchain.resolved {
        Some(selected) => Some(ToolchainReport {
            family: prepared
                .compiler
                .as_ref()
                .map(|item| item.family.clone())
                .unwrap_or_default(),
            source: prepared
                .compiler
                .as_ref()
                .map(|item| item.source.clone())
                .unwrap_or_default(),
            note: prepared
                .compiler
                .as_ref()
                .map(|item| item.note.clone())
                .unwrap_or_default(),
            cc: selected.facts.cc.clone(),
            gcc: selected.facts.gcc.clone(),
            cxx: selected.facts.cxx.clone(),
            gxx: selected.facts.gxx.clone(),
            triple: selected.facts.triple.clone(),
            arch: selected.facts.arch.clone(),
            missing: Vec::new(),
            gcc_band: selected.gcc_band.clone(),
            gxx_band: selected.gxx_band.clone(),
            cflags: selected.cflags.clone(),
            cxxflags: selected.cxxflags.clone(),
        }),
        None if !prepared.toolchain.missing.is_empty() => {
            let declares_cxx = product
                .toolchain
                .as_ref()
                .is_some_and(|toolchain| !toolchain.gxx.is_empty());
            Some(ToolchainReport {
                family: String::new(),
                source: String::new(),
                note: String::new(),
                cc: crate::toolchain::cc_name(Some(product)),
                gcc: String::new(),
                cxx: if declares_cxx {
                    crate::toolchain::cxx_name(Some(product))
                } else {
                    String::new()
                },
                gxx: String::new(),
                triple: "-".to_owned(),
                arch: crate::toolchain::arch(),
                missing: prepared.toolchain.missing.clone(),
                gcc_band: String::new(),
                gxx_band: String::new(),
                cflags: String::new(),
                cxxflags: String::new(),
            })
        }
        None => None,
    };

    // 运行时布局预览：只展示入口节点（产品 + standalone 组件）。
    let self_managed: BTreeSet<String> = product
        .profile
        .runtime
        .self_managed
        .iter()
        .cloned()
        .collect();
    let mut runtime: Vec<RuntimeReport> = Vec::new();
    for t in order {
        if !matches!(t.kind, Kind::Product | Kind::Component) {
            continue;
        }
        if t.kind == Kind::Component {
            let mode = sel.mode_of(t);
            if reg.product_mode(t, &mode)?.strategy_kind()? != Strategy::Standalone {
                continue;
            }
        }
        let mut slots = crate::build::link_closure(reg, sel, features, t)?;
        slots.extend(crate::build::runtime_lib_closure(reg, features, t));
        let mut dirs: Vec<String> = Vec::new();
        for name in &slots {
            if self_managed.contains(name) {
                continue;
            }
            if crate::variant::resolve(&requests, name, Some(crate::variant::Variant::Shared))
                != Some(Some(crate::variant::Variant::Shared))
            {
                continue;
            }
            if let Some(prefix) = runtime_prefixes.get(name) {
                dirs.push(format!("{prefix}/lib"));
            }
        }
        let mut artifacts: Vec<String> = if t.kind == Kind::Product {
            crate::behavior::product_artifacts(t)
        } else {
            t.artifacts.clone()
        };
        if t.kind == Kind::Product {
            for name in &t.components {
                let component = reg.component(name)?;
                let mode = sel.mode_of(component);
                let def = reg.product_mode(component, &mode)?;
                if def.strategy_kind()? == Strategy::Fold {
                    artifacts.extend(
                        def.artifacts
                            .iter()
                            .map(|pattern| pattern.replace("{name}", &component.name)),
                    );
                }
            }
        } else if artifacts.is_empty() {
            let mode = sel.mode_of(t);
            artifacts = reg
                .product_mode(t, &mode)?
                .artifacts
                .iter()
                .map(|pattern| pattern.replace("{name}", &t.name))
                .collect();
        }
        let lib_dir = &product.profile.runtime.lib_dir;
        let report = match layout {
            crate::config::DependencyLayout::ProductLocal => {
                let rpath = artifacts
                    .first()
                    .filter(|_| !lib_dir.is_empty())
                    .map(|artifact| origin_rpath(artifact, lib_dir))
                    .unwrap_or_default();
                let copy = if lib_dir.is_empty() {
                    String::new()
                } else {
                    format!("{} shared libs -> {{tree}}/{lib_dir}", dirs.len())
                };
                RuntimeReport {
                    node: t.id(),
                    mode: "install-time".to_owned(),
                    rpath,
                    copy,
                }
            }
            crate::config::DependencyLayout::SharedOpt => {
                let mut parts: Vec<String> = Vec::new();
                let first = artifacts.first().cloned().unwrap_or_default();
                for (glob, value) in &product.profile.runtime.rpath {
                    if first.is_empty() || glob_match_path(glob, &first) {
                        parts.push(expand_inputs(value, product));
                    }
                }
                parts.extend(dirs);
                RuntimeReport {
                    node: t.id(),
                    mode: "link-time".to_owned(),
                    rpath: dedupe_rpath_parts(parts),
                    copy: String::new(),
                }
            }
        };
        runtime.push(report);
    }

    Ok(Sim {
        root: root.to_owned(),
        tree,
        dependency_layout: layout.as_str().to_owned(),
        platform_bundle: String::new(),
        sections: product.selected_sections.clone(),
        features: product.selected_features.clone(),
        toolchain,
        linker: LinkerReport::from_resolved(&prepared.linker, prepared.probe.as_ref()),
        lto: LtoReport {
            product: LtoScopeReport::from_effective(&prepared.product_lto),
            build_environment: LtoScopeReport::from_effective(&prepared.build_environment_lto),
        },
        tools: reports,
        host_commands: prepared.host.clone(),
        order: nodes,
        constraints,
        runtime,
    })
}

/// 把 `{input:NAME}` 换成产品输入值；plan 里其他占位符由 flow 展开。
fn expand_inputs(value: &str, product: &Target) -> String {
    let mut out = value.to_owned();
    while let Some(start) = out.find("{input:") {
        let after = &out[start + 7..];
        let Some(end) = after.find('}') else {
            break;
        };
        let name = &after[..end];
        let Some(path) = product.inputs.get(name) else {
            break;
        };
        let end_index = start + 7 + end + 1;
        out.replace_range(start..end_index, path);
    }
    out
}

/// 相对路径 glob 匹配，按 `/` 分段。
fn glob_match_path(pattern: &str, path: &str) -> bool {
    let pattern: Vec<&str> = pattern.split('/').filter(|p| !p.is_empty()).collect();
    let path: Vec<&str> = path.split('/').filter(|p| !p.is_empty()).collect();
    pattern.len() == path.len()
        && pattern
            .iter()
            .zip(path.iter())
            .all(|(pattern, name)| glob_name_match(pattern, name))
}

fn glob_name_match(pattern: &str, name: &str) -> bool {
    let parts: Vec<&str> = pattern.split('*').collect();
    if parts.len() == 1 {
        return pattern == name;
    }
    if !name.starts_with(parts[0]) {
        return false;
    }
    let mut rest = &name[parts[0].len()..];
    let count = parts.len();
    for (index, part) in parts[1..].iter().enumerate() {
        let last = index + 2 == count;
        if last {
            return rest.ends_with(part);
        }
        if part.is_empty() {
            continue;
        }
        match rest.find(part) {
            Some(position) => rest = &rest[position + part.len()..],
            None => return false,
        }
    }
    true
}

/// 入口产物所在目录到 `lib_dir` 的 `$ORIGIN` 相对路径。
fn origin_rpath(artifact: &str, lib_dir: &str) -> String {
    let parts: Vec<&str> = artifact.split('/').collect();
    let dir = &parts[..parts.len().saturating_sub(1)];
    let target: Vec<&str> = lib_dir.split('/').filter(|p| !p.is_empty()).collect();
    let mut common = 0;
    while common < dir.len() && common < target.len() && dir[common] == target[common] {
        common += 1;
    }
    let mut out: Vec<&str> = vec![".."; dir.len() - common];
    out.extend(&target[common..]);
    format!("$ORIGIN/{}", out.join("/"))
}

fn dedupe_rpath_parts(parts: Vec<String>) -> String {
    let mut seen = BTreeSet::new();
    parts
        .into_iter()
        .filter(|part| !part.is_empty())
        .filter(|part| seen.insert(part.clone()))
        .collect::<Vec<_>>()
        .join(":")
}

/// 把已启用 dep feature 的 `make` 命令按 feature 名顺序追加到 Flow 命令之后。
/// 展开后的命令进入 build_id 与 plan 输出。
pub(crate) fn append_dep_feature_make(
    reg: &Registry,
    dep: &Target,
    enabled: Option<&Vec<String>>,
    ctx: &Ctx<'_>,
    plan: &mut flow::FlowPlan,
) -> Result<()> {
    let empty = Vec::new();
    let enabled = enabled.unwrap_or(&empty);
    for (name, feature) in &dep.features {
        if !enabled.contains(name) {
            continue;
        }
        for line in &feature.make {
            plan.commands.push(Cmd::Shell(expand(line, ctx, reg)?));
        }
    }
    Ok(())
}

/// dep 的额外 configure 参数：启用 feature 的参数 + 未启用 feature 的 disable 参数。
/// recipe 自己的参数由 Build Flow 生成，这里不再拼。
pub(crate) fn dep_configure(
    reg: &Registry,
    dep: &Target,
    enabled: Option<&Vec<String>>,
    ctx: &Ctx<'_>,
) -> Result<Vec<String>> {
    let mut out = Vec::new();
    // 迁移包的 NeedContribution 未被追加到声明里，在最终来源/Feature 下展开；
    // 顺序保持「Flow 基础参数 → Need 参数 → Feature 参数」。
    for contribution in crate::behavior::need_contributions(reg, dep) {
        for arg in &contribution.arguments {
            out.push(expand(arg, ctx, reg)?);
        }
    }
    let empty = Vec::new();
    let enabled = enabled.unwrap_or(&empty);
    for (name, feature) in &dep.features {
        if enabled.contains(name) {
            for arg in &feature.configure {
                out.push(expand(arg, ctx, reg)?);
            }
        } else {
            for arg in &feature.disable {
                out.push(expand(arg, ctx, reg)?);
            }
        }
    }
    Ok(out)
}

/// 把用户输入去重，保留首次出现的顺序。
pub(crate) fn dedupe(items: &mut Vec<String>) {
    let mut seen = BTreeSet::new();
    items.retain(|item| seen.insert(item.clone()));
}

/// 把单个参数渲染成一个 shell 词：安全字符原样输出，其余用单引号包起来。
pub(crate) fn shell_quote(value: &str) -> String {
    if !value.is_empty()
        && value
            .chars()
            .all(|c| c.is_ascii_alphanumeric() || "-_./:=@+".contains(c))
    {
        return value.to_owned();
    }
    format!("'{}'", value.replace('\'', "'\\''"))
}

/// 按产品声明的 sapi 生成 configure 参数。
///
/// 选中的 target 用 `flags`，未选中的用 `disable_flags`；配置项只对选中的 target 生效。
pub(crate) fn target_configure_flags(
    reg: &Registry,
    product: &Target,
    ctx: &Ctx<'_>,
) -> Result<Vec<String>> {
    let domain = crate::domain::for_product(product)?;
    let mut out = Vec::new();
    for section in domain.sections() {
        let Some(entries) = domain.entries(section) else {
            continue;
        };
        let selected = product.selected_sections.get(section);
        for (name, target) in entries {
            if selected.is_some_and(|selection| selection.contains_key(name)) {
                out.extend(target.flags.iter().cloned());
            } else {
                out.extend(target.disable_flags.iter().cloned());
            }
        }
        for (name, target) in entries {
            let Some(config) = selected.and_then(|selection| selection.get(name)) else {
                continue;
            };
            for (key, decl) in &target.config {
                let Some(value) = config.get(key) else {
                    continue;
                };
                let values = match (decl.kind.as_str(), value) {
                    ("string", TargetValue::One(value)) => vec![value.clone()],
                    ("list", TargetValue::Many(values)) => values.clone(),
                    (kind, _) => bail!("{section} {name} 的配置项 {key} 类型 {kind} 不支持"),
                };
                for value in values {
                    out.push(decl.flags.replace("{value}", &value));
                }
            }
        }
    }
    out.extend(domain.thread_safety_flags(&product.selected_thread_safety)?);
    let mut expanded = Vec::new();
    for flag in out {
        expanded.push(expand(&flag, ctx, reg)?);
    }
    dedupe(&mut expanded);
    // 用户附加的参数按原样追加在最后：不展开模板，后出现的同名开关覆盖前面的。
    expanded.extend(product.extra_configure.iter().cloned());
    dedupe(&mut expanded);
    Ok(expanded)
}

/// 产品的 `configure_options`：每个选项只生成一条参数。
///
/// 值在 recipe 加载时已经按「产品基础 → 启用的 feature 按启用顺序」累加好，
/// 这里只做模板展开和拼接：同一个选项的多个值用空格连起来，作为单个参数传给
/// configure，避免单值选项（nginx 的 `--with-ld-opt`）被后面的值覆盖。
/// 值不排序、不去重：`-L` 这类参数的位置会影响链接结果。
pub(crate) fn product_configure_options(
    reg: &Registry,
    product: &Target,
    ctx: &Ctx<'_>,
) -> Result<Vec<String>> {
    let options = crate::behavior::product_configure_options(product);
    let mut out = Vec::with_capacity(options.len());
    for (key, values) in &options {
        let mut expanded = Vec::with_capacity(values.len());
        for value in values {
            expanded.push(expand(value, ctx, reg)?);
        }
        out.push(format!("{key}={}", expanded.join(" ")));
    }
    Ok(out)
}

/// 产品的额外 configure 参数：configure_options + 组件 / SAPI / thread_safety。
/// 去重由调用方在 Flow 合并后统一做。
pub(crate) fn product_configure_extra(
    reg: &Registry,
    product: &Target,
    sel: &Selection,
    ctx: &Ctx<'_>,
) -> Result<Vec<String>> {
    // 迁移包：Feature configure/disable 与 Need 贡献由行为求值按最终解析结果
    // 展开，顺序保持 Flow 基础参数之后、options/flags 之前。
    let mut out = crate::behavior::product_feature_configure_args(reg, product, ctx)?;
    for contribution in crate::behavior::need_contributions(reg, product) {
        for arg in &contribution.arguments {
            out.push(expand(arg, ctx, reg)?);
        }
    }
    out.extend(product_configure_options(reg, product, ctx)?);
    out.extend(product_configure_flags(reg, product, sel, ctx)?);
    Ok(out)
}

/// 产品 configure 里由组件和构建目标贡献的参数：
/// `bundled_disable` 里的组件没选 fold 时用它的关闭参数，
/// 选了 fold 时用 profile 的模板和组件自己的 configure；sapi 按选中状态追加。
pub(crate) fn product_configure_flags(
    reg: &Registry,
    product: &Target,
    sel: &Selection,
    ctx: &Ctx<'_>,
) -> Result<Vec<String>> {
    let mut folded = BTreeSet::new();
    for name in &product.components {
        let component = reg.component(name)?;
        let mode = sel.mode_of(component);
        if reg.product_mode(component, &mode)?.strategy_kind()? == Strategy::Fold {
            folded.insert(name.as_str());
        }
    }

    let mut out = Vec::new();
    for (name, flag) in &product.bundled_disable {
        if folded.contains(name.as_str()) {
            continue;
        }
        out.push(expand(flag, ctx, reg)?);
    }
    for name in &product.components {
        let component = reg.component(name)?;
        if !folded.contains(name.as_str()) {
            continue;
        }
        let mode = sel.mode_of(component);
        out.extend(component_configure(reg, component, sel, ctx)?);
        out.extend(fold_templates(reg, product, component, &mode, ctx)?);
    }
    out.extend(target_configure_flags(reg, product, ctx)?);
    dedupe(&mut out);
    Ok(out)
}

/// profile 为一个 fold 模式声明的参数模板。
fn fold_templates(
    reg: &Registry,
    product: &Target,
    component: &Target,
    mode: &str,
    ctx: &Ctx<'_>,
) -> Result<Vec<String>> {
    let def = reg.product_mode(component, mode)?;
    let source = absolute_source(
        ctx,
        &component_source(reg, &ctx.target, product, component)?,
    );
    def.configure
        .iter()
        .map(|template| {
            let replaced = template.replace("{component_source}", &source);
            expand(&replaced, ctx, reg)
        })
        .collect()
}

pub(crate) fn component_configure(
    reg: &Registry,
    component: &Target,
    sel: &Selection,
    ctx: &Ctx<'_>,
) -> Result<Vec<String>> {
    let mut out = Vec::new();
    for arg in &component.configure {
        out.push(expand(arg, ctx, reg)?);
    }
    // 迁移包的 NeedContribution 在基础 configure 之后、Feature 参数之前展开。
    for contribution in crate::behavior::need_contributions(reg, component) {
        for arg in &contribution.arguments {
            out.push(expand(arg, ctx, reg)?);
        }
    }
    // 未选中且可用的 feature 也要应用关闭参数；不可用的默认值不碰。
    for (name, def) in &component.features {
        let selected = sel
            .features_of(component)
            .is_some_and(|selected| selected.contains(name));
        if selected {
            for arg in &def.configure {
                out.push(expand(arg, ctx, reg)?);
            }
            continue;
        }
        if def.disable.is_empty() {
            continue;
        }
        if matches!(
            crate::recipe::feature_available(reg, component, name)?,
            crate::recipe::FeatureAvailability::Available
        ) {
            for arg in &def.disable {
                out.push(expand(arg, ctx, reg)?);
            }
        }
    }
    for (dep, _) in sel.deps_of(component) {
        let Some(flags) = component.dep_configure.get(dep) else {
            continue;
        };
        for arg in flags {
            out.push(expand(arg, ctx, reg)?);
        }
    }
    for (target, _) in sel.component_deps_of(component) {
        let Some(flags) = component.component_configure.get(target) else {
            continue;
        };
        for arg in flags {
            out.push(expand(arg, ctx, reg)?);
        }
    }
    Ok(out)
}

fn register_action<'a>(product: &'a Target, mode: &str) -> Option<&'a str> {
    product.profile.register.get(mode).map(String::as_str)
}

/// bundled 组件的源码位于产品源码树里；external 组件和 dep 用解压目录。
fn component_source(
    _reg: &Registry,
    requested_target: &str,
    product: &Target,
    component: &Target,
) -> Result<String> {
    match component.kind {
        Kind::Component if component.source == "bundled" => Ok(format!(
            "{}/{}",
            layout::build_dir_of(requested_target, product, product, std::path::Path::new("")),
            bundled_source_path(product, component)?
        )),
        _ => Ok(layout::build_dir_of(
            requested_target,
            product,
            component,
            std::path::Path::new(""),
        )),
    }
}

/// 构建时 ctx.tree 是绝对路径，源码根也要绝对化；plan 仍用相对路径。
fn absolute_source(ctx: &Ctx<'_>, relative: &str) -> String {
    let tree = std::path::Path::new(ctx.tree);
    if !tree.is_absolute() {
        return relative.to_owned();
    }
    let Some(root) = tree.parent().and_then(|p| p.parent()) else {
        return relative.to_owned();
    };
    root.join(relative).display().to_string()
}

/// bundled 组件在产品源码树里的相对路径：组件声明优先，否则用产品 profile 的模板。
pub(crate) fn bundled_source_path(product: &Target, component: &Target) -> Result<String> {
    if !component.source_path.is_empty() {
        return Ok(component.source_path.clone());
    }
    if product.profile.bundled_path.is_empty() {
        bail!(
            "component:{} 是 bundled，但没有 source_path，产品 {} 的 profile 也没有 bundled_path",
            component.name,
            product.name
        );
    }
    Ok(product
        .profile
        .bundled_path
        .replace("{name}", &component.name))
}

pub fn to_json(sim: &Sim) -> Result<String> {
    Ok(serde_json::to_string_pretty(sim)?)
}

/// 消费者文本：覆盖全部非工具节点时折叠成 `all nodes`。
fn consumers_text(nodes: &[String], all: bool) -> String {
    if all {
        return "all nodes".to_owned();
    }
    nodes.join(", ")
}

fn render_lto_scope(out: &mut String, name: &str, lto: &LtoScopeReport) {
    out.push_str(&format!("  {name}\n"));
    out.push_str(&format!("    enabled   {}\n", lto.enabled));
    out.push_str(&format!("    source    {}\n", lto.source));
    if !lto.note.is_empty() {
        out.push_str(&format!("    reason    {}\n", lto.note));
    }
    if lto.enabled {
        if !lto.compiler.is_empty() {
            out.push_str(&format!("    compiler  {}\n", lto.compiler));
        }
        if !lto.family.is_empty() {
            out.push_str(&format!("    family    {}\n", lto.family));
        }
        if !lto.compile.is_empty() {
            out.push_str(&format!("    compile   {}\n", lto.compile.join(" ")));
        }
        if !lto.link.is_empty() {
            out.push_str(&format!("    link      {}\n", lto.link.join(" ")));
        }
        if !lto.archive_tool.is_empty() {
            out.push_str(&format!("    archive   {}\n", lto.archive_tool));
        }
        if !lto.plugin.is_empty() {
            out.push_str(&format!("    plugin    {}\n", lto.plugin));
        }
        if !lto.allowed_linkers.is_empty() {
            out.push_str(&format!(
                "    linkers   {}\n",
                lto.allowed_linkers.join(", ")
            ));
        }
    }
}

pub fn to_text(sim: &Sim) -> String {
    let mut out = String::new();
    out.push_str("phprt plan\n");
    out.push_str(&format!("  root    {}\n", sim.root));
    out.push_str(&format!("  tree    {}\n", sim.tree));
    out.push_str(&format!("  layout  {}\n", sim.dependency_layout));
    if !sim.platform_bundle.is_empty() {
        out.push_str(&format!("  platform-bundle {}\n", sim.platform_bundle));
    }
    if !sim.features.is_empty() {
        out.push_str(&format!("  features {}\n", sim.features.join(",")));
    }
    out.push_str(&format!(
        "  sections {}\n",
        if sim.sections.is_empty() {
            "无".to_owned()
        } else {
            sim.sections
                .iter()
                .map(|(section, selection)| {
                    format!("{section}={}", crate::sections::canonical(selection))
                })
                .collect::<Vec<_>>()
                .join(" ")
        }
    ));

    if let Some(tc) = &sim.toolchain {
        out.push_str("\ntoolchain\n");
        if !tc.family.is_empty() {
            out.push_str(&format!("  family    {} ({})\n", tc.family, tc.source));
        }
        if !tc.note.is_empty() {
            out.push_str(&format!("  note      {}\n", tc.note));
        }
        if tc.missing.iter().any(|name| name == &tc.cc) {
            out.push_str(&format!("  cc        {} (缺少)\n", tc.cc));
        } else {
            out.push_str(&format!(
                "  cc        {} {} ({})\n",
                tc.cc, tc.gcc, tc.gcc_band
            ));
        }
        if !tc.cxx.is_empty() {
            if tc.missing.iter().any(|name| name == &tc.cxx) {
                out.push_str(&format!("  cxx       {} (缺少)\n", tc.cxx));
            } else {
                out.push_str(&format!(
                    "  cxx       {} {} ({})\n",
                    tc.cxx, tc.gxx, tc.gxx_band
                ));
            }
        }
        out.push_str(&format!("  triple    {} / {}\n", tc.triple, tc.arch));
        if !tc.cflags.is_empty() {
            out.push_str(&format!("  cflags    {}\n", tc.cflags));
        }
        if !tc.cxxflags.is_empty() {
            out.push_str(&format!("  cxxflags  {}\n", tc.cxxflags));
        }
    }

    out.push_str("\nlinker\n");
    let report = &sim.linker;
    out.push_str(&format!("  strength  {}\n", report.strength));
    out.push_str(&format!("  source    {}\n", report.source));
    out.push_str(&format!("  chain     {}\n", report.chain.join(" -> ")));
    out.push_str(&format!(
        "  value     {}\n",
        report.value.as_deref().unwrap_or("不可用")
    ));
    out.push_str(&format!(
        "  injected  {}\n",
        if report.injected { "yes" } else { "no" }
    ));
    if report.used_fallback {
        out.push_str("  fallback  用了首选之外的候选\n");
    }
    if !report.executable.is_empty() {
        out.push_str(&format!(
            "  executable {} {}\n",
            report.executable, report.version
        ));
    }
    if !report.platforms.is_empty() {
        out.push_str(&format!("  platforms {}\n", report.platforms.join(", ")));
    }

    out.push_str("\nlto\n");
    let lto = &sim.lto;
    render_lto_scope(&mut out, "product", &lto.product);
    render_lto_scope(&mut out, "build_environment", &lto.build_environment);

    out.push_str("\nruntime\n");
    if sim.runtime.is_empty() {
        out.push_str("  (none)\n");
    }
    for report in &sim.runtime {
        out.push_str(&format!("  {}\n", report.node));
        out.push_str(&format!("    mode  {}\n", report.mode));
        if !report.copy.is_empty() {
            out.push_str(&format!("    copy  {}\n", report.copy));
        }
        if !report.rpath.is_empty() {
            out.push_str(&format!("    rpath {}\n", report.rpath));
        }
    }

    out.push_str("\ntools\n");
    if sim.tools.is_empty() {
        out.push_str("  (none)\n");
    }
    for tool in &sim.tools {
        let consumers = consumers_text(&tool.for_nodes, tool.for_all);
        if tool.provider == "missing" {
            out.push_str(&format!("  {} (无法解析: {})\n", tool.name, tool.reason));
        } else if tool.prefix.is_empty() {
            out.push_str(&format!(
                "  {} {} ({})\n",
                tool.name, tool.version, tool.provider
            ));
        } else if consumers.is_empty() {
            out.push_str(&format!(
                "  {} {} ({}) -> {}\n",
                tool.name, tool.version, tool.provider, tool.prefix
            ));
        } else {
            out.push_str(&format!(
                "  {} {} ({}) -> {}  for {consumers}\n",
                tool.name, tool.version, tool.provider, tool.prefix
            ));
        }
    }

    if let Some(host) = &sim.host_commands {
        out.push_str("\nhost commands\n");
        out.push_str(&format!("  missing   {}\n", host.missing.join(" ")));
        for (name, reason) in &host.reasons {
            out.push_str(&format!("  reason    {name}：{reason}\n"));
        }
        out.push_str(&format!("  install   {}\n", host.plan_install()));
        if !host.unmapped.is_empty() {
            out.push_str(&format!(
                "  unmapped  {}（请自行确认包名）\n",
                host.unmapped.join(" ")
            ));
        }
    }

    if !sim.constraints.is_empty() {
        out.push_str("\nconstraints\n");
        for item in &sim.constraints {
            let only = if item.only.is_empty() {
                "无".to_owned()
            } else {
                item.only.join(" / ")
            };
            if !item.thread_safety.is_empty() {
                out.push_str(&format!(
                    "  thread_safety:{:<8} ({})  only {}  ← {}({})  [{}]\n",
                    item.thread_safety,
                    crate::variant::unit_label(&item.unit),
                    only,
                    item.by,
                    item.mode,
                    item.id
                ));
            } else {
                out.push_str(&format!(
                    "  dep:{:<20} ({})  only {}  ← {}({})  [{}]\n",
                    item.dep,
                    crate::variant::unit_label(&item.unit),
                    only,
                    item.by,
                    item.mode,
                    item.id
                ));
            }
        }
    }

    out.push_str("\nbuild order\n");
    for (i, n) in sim.order.iter().enumerate() {
        let mut extra = match n.kind.as_str() {
            "component" => {
                let line = if n.line.is_empty() {
                    String::new()
                } else {
                    format!(", line {}", n.line)
                };
                format!("  ({} {}{})", n.source, n.mode, line)
            }
            // 工具 id 已带 @版本，不再重复版本号。
            "product" | "tool" => String::new(),
            _ => {
                let mut extra = format!("  {}", n.version);
                if !n.variant.is_empty() {
                    extra.push_str(&format!("  {}", n.variant));
                }
                if !n.package.is_empty() && n.package != n.name {
                    extra.push_str(&format!("  package {}", n.package));
                }
                extra
            }
        };
        let consumers = consumers_text(&n.for_nodes, n.for_all);
        if !consumers.is_empty() {
            extra.push_str(&format!("  for {consumers}"));
        }
        out.push_str(&format!("  {:>2}. {:<24}{}\n", i + 1, n.id, extra));
    }

    for (i, n) in sim.order.iter().enumerate() {
        let version = if matches!(n.kind.as_str(), "product" | "tool") {
            String::new()
        } else {
            format!(" {}", n.version)
        };
        let variant = if n.variant.is_empty() {
            String::new()
        } else {
            format!(" ({})", n.variant)
        };
        out.push_str(&format!(
            "\n[{}/{}] {}{}{}\n",
            i + 1,
            sim.order.len(),
            n.id,
            version,
            variant
        ));
        if !n.url.is_empty() {
            out.push_str(&format!("  source     {}\n", n.url));
        }
        if n.kind == "component" && n.source == "bundled" {
            out.push_str(&format!("  from       {}\n", n.source_path));
        }
        if !n.sha256.is_empty() {
            out.push_str(&format!("  sha256     {}\n", n.sha256));
        }
        if !n.unpack.is_empty() {
            out.push_str(&format!("  unpack     {}\n", n.unpack));
        }
        out.push_str(&format!("  prefix     {}\n", n.prefix));
        if !n.for_nodes.is_empty() {
            out.push_str(&format!(
                "  for        {}\n",
                consumers_text(&n.for_nodes, n.for_all)
            ));
        }
        if !n.line.is_empty() {
            out.push_str(&format!("  line       {}\n", n.line));
        }
        if !n.variant.is_empty() {
            out.push_str(&format!("  variant    {}\n", n.variant));
        }
        if let Some(linker) = &n.linker {
            out.push_str(&format!("  linker     {linker}\n"));
        }
        if !n.ccwrap.is_empty() {
            out.push_str(&format!("  ccwrap     {}\n", n.ccwrap));
        }
        if !n.needs.is_empty() {
            out.push_str(&format!("  needs      {}\n", n.needs.join(", ")));
        }
        if !n.tools.is_empty() {
            out.push_str(&format!("  tools      {}\n", n.tools.join(", ")));
        }
        if !n.modules.is_empty() {
            out.push_str(&format!("  modules    {}\n", n.modules.join(", ")));
        }
        for dep in &n.deps {
            let feats = if dep.features.is_empty() {
                String::new()
            } else {
                format!(" [{}]", dep.features.join(", "))
            };
            out.push_str(&format!("  dep        {}{}\n", dep.name, feats));
        }
        if !n.features.is_empty() {
            out.push_str(&format!("  features   {}\n", n.features.join(", ")));
        }
        match n.kind.as_str() {
            "component" if n.strategy == "fold" => {
                for arg in &n.configure {
                    out.push_str(&format!("  flag       {}\n", arg));
                }
            }
            "component" => {
                for step in &n.steps {
                    out.push_str(&format!("  step       {}\n", step));
                }
            }
            _ => {
                for arg in &n.configure {
                    out.push_str(&format!("  configure  {}\n", arg));
                }
                for step in &n.make {
                    out.push_str(&format!("  make       {}\n", step));
                }
            }
        }
        if !n.artifacts.is_empty() {
            out.push_str(&format!("  outputs    {}\n", n.artifacts.join(", ")));
        }
        if !n.ini.is_empty() {
            let path = if n.ini_dir.is_empty() {
                n.ini.clone()
            } else {
                format!("{}/{}", n.ini_dir, n.ini)
            };
            out.push_str(&format!("  ini        {path}\n"));
            for line in &n.ini_lines {
                out.push_str(&format!("             {}\n", line));
            }
        }
    }
    out
}

pub fn graph_text(
    reg: &Registry,
    order: &[&Target],
    sel: &Selection,
    features: &BTreeMap<String, Vec<String>>,
) -> Result<String> {
    let reachable: BTreeSet<String> = order.iter().map(|t| t.id()).collect();
    let mut out = String::new();
    for t in reg.targets.values() {
        let from = t.id();
        if !reachable.contains(&from) {
            continue;
        }
        match t.kind {
            Kind::Dep => {
                for dep in &t.needs {
                    edge(&mut out, &reachable, &from, &format!("dep:{dep}"), "");
                }
                if let Some(enabled) = features.get(&t.name) {
                    for name in enabled {
                        if let Some(f) = t.features.get(name) {
                            for need in &f.needs {
                                edge(
                                    &mut out,
                                    &reachable,
                                    &from,
                                    &format!("dep:{need}"),
                                    &format!("  (feature {name})"),
                                );
                            }
                        }
                    }
                }
            }
            Kind::Component => {
                for dep in &t.needs {
                    edge(&mut out, &reachable, &from, &format!("dep:{dep}"), "");
                }
                for owner in &t.component_needs {
                    edge(
                        &mut out,
                        &reachable,
                        &from,
                        &format!("component:{owner}"),
                        "",
                    );
                }
                for (owner, name) in crate::behavior::component_needs_with_owner(t, Some(sel), None)
                {
                    if t.component_needs.contains(&name) {
                        continue;
                    }
                    edge(
                        &mut out,
                        &reachable,
                        &from,
                        &format!("component:{name}"),
                        &format!("  (feature {})", owner.trim_start_matches("feature ")),
                    );
                }
                let mode = sel.mode_of(t);
                if reg.product_mode(t, &mode)?.strategy_kind()? == Strategy::Standalone {
                    // 工具节点不在 graph 里画：它们按解析结果动态出现。
                    if let Some(product) = reg.get(&format!(
                        "product:{}@{}",
                        t.product,
                        reg.product_any()?.version
                    )) {
                        edge(&mut out, &reachable, &from, &product.id(), "  (standalone)");
                    }
                }
            }
            Kind::Product => {
                for name in &t.components {
                    let component = reg.component(name)?;
                    let mode = sel.mode_of(component);
                    if reg.product_mode(component, &mode)?.strategy_kind()? == Strategy::Fold {
                        edge(
                            &mut out,
                            &reachable,
                            &from,
                            &format!("component:{name}"),
                            "",
                        );
                    }
                }
            }
            Kind::Tool => {}
        }
    }
    Ok(out)
}

/// 只打印本次构建闭包内的边，避免把其它产品的依赖混进来。
fn edge(out: &mut String, reachable: &BTreeSet<String>, from: &str, to: &str, note: &str) {
    if reachable.contains(from) && reachable.contains(to) {
        out.push_str(&format!("{from} -> {to}{note}\n"));
    }
}

pub fn component_list_text(
    reg: &Registry,
    state: &ProjectState,
    installed_only: bool,
    pending_only: bool,
) -> String {
    let mut out = format!(
        "{:<16} {:<9} {:<18} {:<10} {:<9} {}\n",
        "name", "source", "modes", "version", "status", "options"
    );
    for component in reg.of_kind(Kind::Component) {
        let status = state.component_status(&component.name);
        if installed_only && status != "installed" {
            continue;
        }
        if pending_only && status != "pending" {
            continue;
        }
        let options = if state
            .components
            .get(&component.name)
            .is_some_and(|entry| entry.options_source == "migrated")
        {
            "migrated"
        } else {
            ""
        };
        out.push_str(&format!(
            "{:<16} {:<9} {:<18} {:<10} {:<9} {}\n",
            component.name,
            component.source,
            component.modes.join(","),
            component.version,
            status,
            options
        ));
    }
    out
}

/// 产品 feature 的默认值 / 当前值；没有声明 feature 时返回空串。
pub fn product_features_text(product: &Target, defaults: &[String], state: &[String]) -> String {
    if product.features.is_empty() {
        return String::new();
    }
    let default_set: BTreeSet<&str> = defaults.iter().map(String::as_str).collect();
    let effective: BTreeSet<String> = crate::spec::FeatureExpr::parse(state)
        .map(|expr| expr.eval(defaults))
        .unwrap_or_default()
        .into_iter()
        .collect();
    let with_desc = product
        .features
        .values()
        .any(|feature| !feature.desc.is_empty());
    let mut out = if with_desc {
        format!(
            "\n{:<16} {:<8} {:<8} {}\n",
            "feature", "default", "current", "desc"
        )
    } else {
        format!("\n{:<16} {:<8} {}\n", "feature", "default", "current")
    };
    let mut names: Vec<&String> = product.features.keys().collect();
    names.sort();
    for name in names {
        let current = if effective.contains(name) {
            "on"
        } else {
            "off"
        };
        let default = if default_set.contains(name.as_str()) {
            "on"
        } else {
            "off"
        };
        if with_desc {
            out.push_str(&format!(
                "{:<16} {:<8} {:<8} {}\n",
                name, default, current, product.features[name].desc
            ));
        } else {
            out.push_str(&format!("{:<16} {:<8} {}\n", name, default, current));
        }
    }
    out
}

/// recipe 所在的 Package 目录（绝对路径）；`{package_dir}` 用它。
pub(crate) fn package_dir_of(target: &Target) -> String {
    std::path::Path::new(&target.recipe)
        .parent()
        .map(|dir| {
            std::fs::canonicalize(dir)
                .unwrap_or_else(|_| dir.to_path_buf())
                .display()
                .to_string()
        })
        .unwrap_or_default()
}

pub(crate) fn expand(input: &str, ctx: &Ctx<'_>, reg: &Registry) -> Result<String> {
    let mut out = String::new();
    let mut rest = input;
    while let Some(start) = rest.find('{') {
        let after = &rest[start + 1..];
        let Some(end) = after.find('}') else {
            break;
        };
        out.push_str(&rest[..start]);
        let key = &after[..end];
        let value = match key {
            "tree" | "product" => ctx.tree.to_owned(),
            "deps" => ctx.deps_dir.clone(),
            "build" => ctx.build.clone(),
            "build_root" => ctx.build_root.clone(),
            "prefix" => ctx.prefix.clone(),
            "package_dir" if !ctx.package_dir.is_empty() => ctx.package_dir.clone(),
            _ if key.starts_with("input:") => {
                let name = &key[6..];
                ctx.inputs.get(name).cloned().ok_or_else(|| {
                    anyhow!("占位符 {{input:{name}}} 没有对应输入；检查 recipe 的 profile.inputs")
                })?
            }
            _ if key.starts_with("dep:") => {
                let name = &key[4..];
                ctx.deps.get(name).cloned().ok_or_else(|| {
                    anyhow!("占位符 {{dep:{name}}} 没有构建前缀；检查依赖是否在构建顺序里")
                })?
            }
            _ if key.starts_with("source:") => {
                let name = &key[7..];
                let product = reg.product_any()?;
                let target = reg
                    .get(&format!("dep:{name}"))
                    .or_else(|| reg.get(&format!("component:{name}")))
                    .ok_or_else(|| anyhow!("占位符 {{source:{name}}} 找不到 dep 或 component"))?;
                absolute_source(ctx, &component_source(reg, &ctx.target, product, target)?)
            }
            _ => bail!("未知占位符 {{{key}}}（在 {input:?} 里）"),
        };
        out.push_str(&value);
        rest = &after[end + 1..];
    }
    out.push_str(rest);
    Ok(out)
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::recipe::{Feature, Profile, ProfileMode};

    fn autoconf_flow(configure: &[&str]) -> Option<crate::flow::BuildFlow> {
        Some(crate::flow::BuildFlow::Autoconf(
            crate::flow::AutoconfFlow {
                script: "./configure".into(),
                configure: configure.iter().map(|s| s.to_string()).collect(),
                make: vec!["make".into(), "make install".into()],
                shared: None,
                static_: None,
            },
        ))
    }

    fn libcurl() -> Target {
        let mut target = Target {
            prebuilt: false,
            kind: Kind::Dep,
            name: "libcurl".into(),
            version: "8.23.0".into(),
            url: "https://example.com/curl.tar.xz".into(),
            configure: vec!["./configure".into(), "--prefix={prefix}".into()],
            ..blank()
        };
        target.features.insert(
            "ssl".into(),
            Feature {
                needs: vec!["openssl".into()],
                component_needs: vec![],
                configure: vec!["--with-openssl={dep:openssl}".into()],
                configure_options: Default::default(),
                disable: vec!["--without-ssl".into()],
                make: vec![],
                tools: vec![],
                requires: Default::default(),
                artifacts: vec![],
                verify: vec![],
                desc: String::new(),
            },
        );
        target
    }

    fn blank() -> Target {
        Target {
            prebuilt: false,
            kind: Kind::Dep,
            name: String::new(),
            version: String::new(),
            url: String::new(),
            sha256: String::new(),
            needs: vec![],
            component_needs: vec![],
            tools: vec![],
            toolchain: None,
            compiler_conflicts: Vec::new(),
            bundled: vec![],
            bundled_disable: Default::default(),
            components: vec![],
            deps: Default::default(),
            profile: Default::default(),
            domain: Default::default(),
            selected_sections: Default::default(),
            selected_features: Vec::new(),
            feature_verify: Vec::new(),
            selected_thread_safety: String::new(),
            entry_override: String::new(),
            extra_configure: Vec::new(),
            inputs: Default::default(),
            product: String::new(),
            source: String::new(),
            modes: vec![],
            default_mode: String::new(),
            source_path: String::new(),
            modules: vec![],
            ini: String::new(),
            ini_lines: vec![],
            env: Default::default(),
            constraints: Default::default(),
            dep_configure: Default::default(),
            component_configure: Default::default(),
            prepare: vec![],
            feature_checks: Default::default(),
            features: Default::default(),
            ignored: Default::default(),
            runtime_ignore: Default::default(),
            runtime_libs: Default::default(),
            configure: vec![],
            configure_options: Default::default(),
            build: None,
            variant: None,
            artifacts: vec![],
            runtime_dirs: vec![],
            rebuild: None,
            lto: None,
            ccwrap: None,
            desc: String::new(),
            line: String::new(),
            series: String::new(),
            package: String::new(),
            catalog: String::new(),
            platform: String::new(),
            recipe: String::new(),
            definition: None,
            slot_line: String::new(),
        }
    }

    fn openssl() -> Target {
        Target {
            prebuilt: false,
            kind: Kind::Dep,
            name: "openssl".into(),
            version: "3.5.9".into(),
            url: "https://example.com/openssl.tar.gz".into(),
            ..blank()
        }
    }

    fn openssl_component() -> Target {
        let mut profile = Profile::default();
        profile.modes.insert(
            "static".into(),
            ProfileMode {
                strategy: "fold".into(),
                ..Default::default()
            },
        );
        profile.modes.insert(
            "shared".into(),
            ProfileMode {
                strategy: "standalone".into(),
                ..Default::default()
            },
        );
        profile.defaults.insert("bundled".into(), "static".into());
        profile.bundled_path = "ext/{name}".into();
        Target {
            prebuilt: false,
            kind: Kind::Component,
            name: "openssl".into(),
            product: "php".into(),
            source: "bundled".into(),
            modes: vec!["static".into(), "shared".into()],
            default_mode: "static".into(),
            version: "8.5.12".into(),
            modules: vec!["openssl".into()],
            needs: vec!["openssl".into()],
            configure: vec!["--with-openssl={dep:openssl}".into()],
            ..blank()
        }
    }

    fn product(components: &[&str]) -> Target {
        let mut profile = Profile::default();
        profile.modes.insert(
            "static".into(),
            ProfileMode {
                strategy: "fold".into(),
                ..Default::default()
            },
        );
        profile.modes.insert(
            "shared".into(),
            ProfileMode {
                strategy: "standalone".into(),
                ..Default::default()
            },
        );
        profile.defaults.insert("bundled".into(), "static".into());
        profile.bundled_path = "ext/{name}".into();
        Target {
            prebuilt: false,
            kind: Kind::Product,
            name: "php".into(),
            version: "8.5.12".into(),
            url: "https://example.com/php.tar.xz".into(),
            series: "8.5".into(),
            bundled: vec!["openssl".into()],
            bundled_disable: BTreeMap::from([(
                "openssl".to_owned(),
                "--without-openssl".to_owned(),
            )]),
            components: components.iter().map(|s| s.to_string()).collect(),
            profile,
            domain: Some(serde_json::json!({"sapi": {}})),
            ..blank()
        }
    }

    #[test]
    fn product_gets_one_side_of_the_fold_flags() {
        let reg =
            Registry::from_targets(vec![openssl(), openssl_component(), product(&[])]).unwrap();
        let product_target = reg.product_any().unwrap();
        let ctx = Ctx {
            tree: "/t",
            target: String::new(),
            build: "/b".into(),
            build_root: "/b".into(),
            deps: [("openssl".to_owned(), "/opt/openssl-3.5.9".to_owned())]
                .into_iter()
                .collect(),
            deps_dir: "/opt".into(),
            inputs: Default::default(),
            prefix: "/t".into(),
            package_dir: String::new(),
        };
        let sel = Selection::default();
        let args = product_configure_flags(&reg, product_target, &sel, &ctx).unwrap();
        assert!(args.contains(&"--without-openssl".to_owned()));
        assert!(!args.iter().any(|arg| arg.starts_with("--with-openssl")));

        let reg =
            Registry::from_targets(vec![openssl(), openssl_component(), product(&["openssl"])])
                .unwrap();
        let product_target = reg.product_any().unwrap();
        let sel = Selection::default();
        let args = product_configure_flags(&reg, product_target, &sel, &ctx).unwrap();
        assert!(args.contains(&"--with-openssl=/opt/openssl-3.5.9".to_owned()));
        assert!(!args.contains(&"--without-openssl".to_owned()));
    }

    #[test]
    fn component_feature_disable_applies_when_unselected() {
        let mut component = openssl_component();
        component.features.insert(
            "argon2".into(),
            Feature {
                configure: vec!["--with-argon2".into()],
                disable: vec!["--without-argon2".into()],
                ..Feature::default()
            },
        );
        let reg =
            Registry::from_targets(vec![openssl(), component, product(&["openssl"])]).unwrap();
        let target = reg.component("openssl").unwrap();
        let ctx = Ctx {
            tree: "/t",
            target: String::new(),
            build: "/b".into(),
            build_root: "/b".into(),
            deps: [("openssl".to_owned(), "/opt/openssl-3.5.9".to_owned())]
                .into_iter()
                .collect(),
            deps_dir: "/opt".into(),
            inputs: Default::default(),
            prefix: "/t".into(),
            package_dir: String::new(),
        };

        let args = component_configure(&reg, target, &Selection::default(), &ctx).unwrap();
        assert!(args.contains(&"--without-argon2".to_owned()), "{args:?}");
        assert!(!args.contains(&"--with-argon2".to_owned()), "{args:?}");

        let sel = Selection::parse(&reg, &["openssl=feature:[argon2]".into()]).unwrap();
        let args = component_configure(&reg, target, &sel, &ctx).unwrap();
        assert!(args.contains(&"--with-argon2".to_owned()), "{args:?}");
        assert!(!args.contains(&"--without-argon2".to_owned()), "{args:?}");
    }

    #[test]
    fn component_configure_flags_apply_on_component_request() {
        let mut child = openssl_component();
        child.name = "child".into();
        child.modules = vec!["child".into()];
        child.ini = "20-child.ini".into();
        child.features.insert(
            "foo".into(),
            Feature {
                configure: vec!["--enable-child-foo".into()],
                ..Feature::default()
            },
        );
        let mut parent = openssl_component();
        parent.name = "parent".into();
        parent.modules = vec!["parent".into()];
        parent.ini = "20-parent.ini".into();
        parent.needs = vec![];
        parent.configure = vec![];
        parent.component_needs = vec!["child".into()];
        parent
            .component_configure
            .insert("child".into(), vec!["--enable-parent-child".into()]);
        let mut product = product(&["parent", "child"]);
        product.bundled = vec!["openssl".into(), "parent".into(), "child".into()];
        let reg = Registry::from_targets(vec![openssl(), parent, child, product]).unwrap();
        let ctx = Ctx {
            tree: "/t",
            target: String::new(),
            build: "/b".into(),
            build_root: "/b".into(),
            deps: [("openssl".to_owned(), "/opt/openssl-3.5.9".to_owned())]
                .into_iter()
                .collect(),
            deps_dir: "/opt".into(),
            inputs: Default::default(),
            prefix: "/t".into(),
            package_dir: String::new(),
        };
        let target = reg.component("parent").unwrap();
        let base = Selection::default();
        let args = component_configure(&reg, target, &base, &ctx).unwrap();
        assert!(
            !args.iter().any(|arg| arg == "--enable-parent-child"),
            "{args:?}"
        );
        let sel = Selection::parse(&reg, &["parent=component:child[foo]".into()]).unwrap();
        let args = component_configure(&reg, target, &sel, &ctx).unwrap();
        assert!(
            args.iter().any(|arg| arg == "--enable-parent-child"),
            "{args:?}"
        );
        let sel = Selection::parse(&reg, &["parent=component:child".into()]).unwrap();
        assert_eq!(
            sel.per_component["parent"].component_deps["child"],
            Vec::<String>::new()
        );
        let args = component_configure(&reg, target, &sel, &ctx).unwrap();
        assert!(
            args.iter().any(|arg| arg == "--enable-parent-child"),
            "{args:?}"
        );
    }

    #[test]
    fn graph_only_shows_the_current_closure() {
        let unrelated = Target {
            prebuilt: false,
            kind: Kind::Dep,
            name: "luajit".into(),
            version: "2.1".into(),
            ..blank()
        };
        let resty = Target {
            prebuilt: false,
            kind: Kind::Dep,
            name: "lua-resty-core".into(),
            version: "0.1".into(),
            needs: vec!["luajit".into()],
            ..blank()
        };
        let autoconf = Target {
            prebuilt: false,
            kind: Kind::Dep,
            name: "autoconf".into(),
            version: "2.72".into(),
            ..blank()
        };
        let component = openssl_component();
        let mut prod = product(&["openssl"]);
        prod.needs = vec!["autoconf".into()];
        let reg =
            Registry::from_targets(vec![openssl(), component, prod, autoconf, resty, unrelated])
                .unwrap();
        let sel = Selection::default();
        let features = BTreeMap::new();
        let order = crate::plan::resolve(
            &reg,
            "product:php@8.5.12",
            &sel,
            &features,
            &BTreeMap::new(),
        )
        .unwrap();
        let text = graph_text(&reg, &order, &sel, &features).unwrap();

        assert!(text.contains("component:openssl -> dep:openssl"));
        assert!(text.contains("product:php@8.5.12 -> component:openssl"));
        assert!(!text.contains("component:openssl -> dep:autoconf"));
        assert!(!text.contains("lua-resty-core"));
        assert!(!text.contains("luajit"));
    }

    #[test]
    fn disabled_feature_adds_its_disable_args() {
        let reg = Registry::from_targets(vec![libcurl(), openssl()]).unwrap();
        let dep = reg.get("dep:libcurl").unwrap();
        let ctx = Ctx {
            tree: "/t",
            target: String::new(),
            build: "/b".into(),
            build_root: "/b".into(),
            deps: [("openssl".to_owned(), "/opt/openssl-3.5.9".to_owned())]
                .into_iter()
                .collect(),
            deps_dir: "/opt".into(),
            inputs: Default::default(),
            prefix: "/p".into(),
            package_dir: String::new(),
        };

        let args = dep_configure(&reg, dep, None, &ctx).unwrap();
        assert!(args.contains(&"--without-ssl".to_owned()));

        let enabled = vec!["ssl".to_owned()];
        let args = dep_configure(&reg, dep, Some(&enabled), &ctx).unwrap();
        assert!(args.contains(&"--with-openssl=/opt/openssl-3.5.9".to_owned()));
        assert!(!args.contains(&"--without-ssl".to_owned()));
    }

    #[test]
    fn dep_feature_make_appends_after_flow_in_feature_order() {
        let mut dep = openssl();
        dep.build = Some(crate::flow::BuildFlow::Autoconf(
            crate::flow::AutoconfFlow {
                script: "./configure".into(),
                configure: vec!["--prefix={prefix}".into()],
                make: vec!["make".into(), "make install".into()],
                shared: None,
                static_: None,
            },
        ));
        dep.features.insert(
            "bin".into(),
            Feature {
                make: vec![
                    "make -C src install-binPROGRAMS".into(),
                    "make install-binSCRIPTS".into(),
                ],
                ..Feature::default()
            },
        );
        dep.features.insert(
            "alpha".into(),
            Feature {
                make: vec!["make alpha {prefix}".into()],
                ..Feature::default()
            },
        );
        let reg = Registry::from_targets(vec![dep]).unwrap();
        let dep = reg.get("dep:openssl").unwrap();
        let ctx = Ctx {
            tree: "/t",
            target: String::new(),
            build: "/b".into(),
            build_root: "/b".into(),
            deps: Default::default(),
            deps_dir: "/opt".into(),
            inputs: Default::default(),
            prefix: "/p".into(),
            package_dir: String::new(),
        };
        let flow = dep.build.as_ref().unwrap();
        let make_for = |enabled: Vec<String>| {
            let mut plan = crate::flow::explain(flow, &[], &ctx, &reg).unwrap();
            append_dep_feature_make(&reg, dep, Some(&enabled), &ctx, &mut plan).unwrap();
            plan.make_lines()
        };

        assert_eq!(make_for(vec![]), ["make", "make install"]);
        assert_eq!(
            make_for(vec!["bin".into()]),
            [
                "make",
                "make install",
                "make -C src install-binPROGRAMS",
                "make install-binSCRIPTS",
            ]
        );
        // BTreeMap 的 feature 顺序是确定的，与启用列表的书写顺序无关。
        assert_eq!(
            make_for(vec!["bin".into(), "alpha".into()]),
            [
                "make",
                "make install",
                "make alpha /p",
                "make -C src install-binPROGRAMS",
                "make install-binSCRIPTS",
            ]
        );
    }

    #[test]
    fn product_configure_options_expand_and_join_in_order() {
        let zlib = Target {
            prebuilt: false,
            kind: Kind::Dep,
            name: "zlib".into(),
            version: "1.3.2".into(),
            ..blank()
        };
        let mut prod = product(&[]);
        prod.bundled.clear();
        prod.build = autoconf_flow(&["--prefix={tree}"]);
        prod.configure_options = BTreeMap::from([
            (
                "--with-cc-opt".to_owned(),
                vec!["-I{dep:openssl}/include".to_owned()],
            ),
            (
                "--with-ld-opt".to_owned(),
                vec![
                    "-L{dep:openssl}/lib".to_owned(),
                    "-L{dep:openssl}/lib".to_owned(),
                    "-L{dep:zlib}/lib".to_owned(),
                ],
            ),
        ]);
        let reg = Registry::from_targets(vec![openssl(), zlib, prod]).unwrap();
        let product = reg.product_any().unwrap();
        let ctx = Ctx {
            tree: "/t",
            target: String::new(),
            build: "/b".into(),
            build_root: "/b".into(),
            deps: [
                ("openssl".to_owned(), "/opt/openssl-3.5.9".to_owned()),
                ("zlib".to_owned(), "/opt/zlib-1.3.2".to_owned()),
            ]
            .into_iter()
            .collect(),
            deps_dir: "/opt".into(),
            inputs: Default::default(),
            prefix: "/t".into(),
            package_dir: String::new(),
        };

        let args = product_configure_options(&reg, product, &ctx).unwrap();
        let expected_ld = concat!(
            "--with-ld-opt=-L/opt/openssl-3.5.9/lib ",
            "-L/opt/openssl-3.5.9/lib -L/opt/zlib-1.3.2/lib"
        );
        assert_eq!(
            args,
            [
                "--with-cc-opt=-I/opt/openssl-3.5.9/include".to_owned(),
                expected_ld.to_owned(),
            ]
        );
        // 普通 configure 列表保持原样，合并只发生在 configure_options 里。
        assert_eq!(product.declared_configure(), ["--prefix={tree}"]);
    }

    #[test]
    fn consumers_text_collapses_all_nodes() {
        assert_eq!(consumers_text(&[], false), "");
        assert_eq!(consumers_text(&["xdebug".into()], false), "xdebug");
        assert_eq!(
            consumers_text(&["xdebug".into(), "zlib".into()], false),
            "xdebug, zlib"
        );
        assert_eq!(consumers_text(&["xdebug".into()], true), "all nodes");
    }

    #[test]
    fn behavior_evaluates_features_and_need_contributions_without_mutating_definition() {
        use crate::recipe::{BuildDefinition, Need, NeedSpec};

        let xcrypt_need = Need::Spec(NeedSpec {
            slot: "libxcrypt".to_owned(),
            sources: vec!["managed".to_owned()],
            configure: BTreeMap::from([("managed".to_owned(), vec!["-lcrypt".to_owned()])]),
        });
        let features = BTreeMap::from([
            (
                "xcrypt".to_owned(),
                Feature {
                    needs: vec![xcrypt_need],
                    configure: vec!["--enable-xcrypt".to_owned()],
                    configure_options: BTreeMap::from([(
                        "--with-ld-opt".to_owned(),
                        vec!["-L{dep:libxcrypt}/lib".to_owned()],
                    )]),
                    artifacts: vec!["lib/xcrypt.a".to_owned()],
                    verify: vec!["test -f {tree}/lib/xcrypt.a".to_owned()],
                    ..Feature::default()
                },
            ),
            (
                "legacy".to_owned(),
                Feature {
                    disable: vec!["--disable-legacy".to_owned()],
                    ..Feature::default()
                },
            ),
        ]);
        let definition = BuildDefinition {
            needs: vec![Need::from("pcre2")],
            features: features.clone(),
            configure_options: BTreeMap::from([(
                "--with-ld-opt".to_owned(),
                vec!["-L{dep:libxcrypt}/lib".to_owned()],
            )]),
            artifacts: vec!["sbin/demo".to_owned()],
            build: autoconf_flow(&["--prefix={tree}"]),
            ..BuildDefinition::default()
        };
        let make_target = |selected: &[&str]| Target {
            kind: Kind::Product,
            name: "demo".to_owned(),
            version: "1.0".to_owned(),
            series: "1.0".to_owned(),
            needs: vec![Need::from("pcre2")],
            features: features.clone(),
            configure_options: BTreeMap::from([(
                "--with-ld-opt".to_owned(),
                vec!["-L{dep:libxcrypt}/lib".to_owned()],
            )]),
            artifacts: vec!["sbin/demo".to_owned()],
            build: autoconf_flow(&["--prefix={tree}"]),
            selected_features: selected.iter().map(|s| (*s).to_owned()).collect(),
            definition: Some(Box::new(definition.clone())),
            ..blank()
        };
        let ctx = Ctx {
            tree: "/t",
            target: String::new(),
            build: "/b".into(),
            build_root: "/b".into(),
            deps: [("libxcrypt".to_owned(), "/opt/libxcrypt".to_owned())]
                .into_iter()
                .collect(),
            deps_dir: "/opt".into(),
            inputs: Default::default(),
            prefix: "/t".into(),
            package_dir: String::new(),
        };
        let sources = BTreeMap::from([("libxcrypt".to_owned(), crate::recipe::DepSource::Managed)]);

        let mut reg = Registry::from_targets(vec![make_target(&["xcrypt"])]).unwrap();
        crate::dep_source::apply_configure_full(
            &mut reg,
            &sources,
            None,
            &BTreeMap::new(),
            &BTreeMap::new(),
        )
        .unwrap();
        let product = reg.product_any().unwrap();
        let extra = product_configure_extra(&reg, product, &Selection::default(), &ctx).unwrap();
        assert!(extra.contains(&"--enable-xcrypt".to_owned()), "{extra:?}");
        assert!(extra.contains(&"-lcrypt".to_owned()), "{extra:?}");
        assert!(extra.contains(&"--disable-legacy".to_owned()), "{extra:?}");
        assert!(
            extra.contains(&"--with-ld-opt=-L/opt/libxcrypt/lib -L/opt/libxcrypt/lib".to_owned()),
            "{extra:?}"
        );
        assert_eq!(
            crate::behavior::product_artifacts(product),
            ["sbin/demo".to_owned(), "lib/xcrypt.a".to_owned()]
        );
        assert_eq!(
            crate::behavior::product_feature_verify(product),
            ["test -f {tree}/lib/xcrypt.a".to_owned()]
        );
        // 声明本身保持不可变。
        assert_eq!(product.declared_configure(), ["--prefix={tree}"]);
        assert_eq!(
            product.features["xcrypt"].needs.len(),
            1,
            "feature needs 仍保留在声明里"
        );
        assert_eq!(product.needs.len(), 1, "feature need 不回写顶层 needs");
        assert_eq!(
            product.configure_options["--with-ld-opt"],
            ["-L{dep:libxcrypt}/lib".to_owned()]
        );
        assert_eq!(
            product.artifacts,
            ["sbin/demo".to_owned()],
            "feature artifacts 不回写声明"
        );
        assert!(product.feature_verify.is_empty());

        // 同一份 BuildDefinition 换一组解析结果复用，行为结果随之变化。
        let mut reg = Registry::from_targets(vec![make_target(&[])]).unwrap();
        crate::dep_source::apply_configure_full(
            &mut reg,
            &sources,
            None,
            &BTreeMap::new(),
            &BTreeMap::new(),
        )
        .unwrap();
        let product = reg.product_any().unwrap();
        let extra = product_configure_extra(&reg, product, &Selection::default(), &ctx).unwrap();
        assert!(!extra.contains(&"--enable-xcrypt".to_owned()), "{extra:?}");
        assert!(!extra.contains(&"-lcrypt".to_owned()), "{extra:?}");
        assert!(extra.contains(&"--disable-legacy".to_owned()), "{extra:?}");
        assert_eq!(
            crate::behavior::product_configure_options(product)["--with-ld-opt"],
            ["-L{dep:libxcrypt}/lib".to_owned()]
        );
        assert_eq!(
            crate::behavior::product_artifacts(product),
            ["sbin/demo".to_owned()]
        );
        assert!(crate::behavior::product_feature_verify(product).is_empty());
    }

    #[test]
    fn behavior_orders_component_need_contributions_before_features() {
        use crate::recipe::{BuildDefinition, Need, NeedSpec};

        let need = Need::Spec(NeedSpec {
            slot: "icu".to_owned(),
            sources: vec!["managed".to_owned()],
            configure: BTreeMap::from([("managed".to_owned(), vec!["-DNEED=1".to_owned()])]),
        });
        let features = BTreeMap::from([(
            "fast".to_owned(),
            Feature {
                configure: vec!["--with-fast".to_owned()],
                ..Feature::default()
            },
        )]);
        let definition = BuildDefinition {
            needs: vec![need.clone()],
            features: features.clone(),
            ..BuildDefinition::default()
        };
        let component = Target {
            kind: Kind::Component,
            name: "demo".to_owned(),
            product: "nginx".to_owned(),
            source: "external".to_owned(),
            modes: vec!["dynamic".to_owned()],
            default_mode: "dynamic".to_owned(),
            needs: vec![need],
            features,
            configure: vec!["--base".to_owned()],
            definition: Some(Box::new(definition)),
            ..blank()
        };
        let mut profile = Profile::default();
        profile.modes.insert(
            "dynamic".to_owned(),
            ProfileMode {
                strategy: "fold".to_owned(),
                ..ProfileMode::default()
            },
        );
        let product = Target {
            kind: Kind::Product,
            name: "nginx".to_owned(),
            version: "1.29.8".to_owned(),
            series: "1.29".to_owned(),
            profile,
            ..blank()
        };
        let mut reg = Registry::from_targets(vec![product, component]).unwrap();
        let sources = BTreeMap::from([("icu".to_owned(), crate::recipe::DepSource::Managed)]);
        crate::dep_source::apply_configure_full(
            &mut reg,
            &sources,
            None,
            &BTreeMap::new(),
            &BTreeMap::new(),
        )
        .unwrap();
        let target = reg.component("demo").unwrap();
        let sel = Selection::parse(&reg, &["demo=feature:[fast]".into()]).unwrap();
        let ctx = Ctx {
            tree: "/t",
            target: String::new(),
            build: "/b".into(),
            build_root: "/b".into(),
            deps: Default::default(),
            deps_dir: "/opt".into(),
            inputs: Default::default(),
            prefix: "/t".into(),
            package_dir: String::new(),
        };
        let args = component_configure(&reg, target, &sel, &ctx).unwrap();
        assert_eq!(args, ["--base", "-DNEED=1", "--with-fast"]);
        assert_eq!(target.configure, ["--base"]);
        assert_eq!(target.definition.as_ref().unwrap().needs.len(), 1);
    }
}
