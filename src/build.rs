use std::collections::{BTreeMap, BTreeSet};
use std::fs;
use std::os::unix::fs::PermissionsExt;
use std::path::{Path, PathBuf};
use std::process::Command;

use anyhow::{Context, Result, bail};
use phprt_build::{Action, Cmd, Handler, Step};
use phprt_source::Source;
use phprt_ui::Mode;

use crate::actions;
use crate::config::DependencyLayout;
use crate::elf;
use crate::layout;
use crate::marker;
use crate::recipe::{Kind, Registry, Selection, Strategy, Target};
use crate::render::{self, Ctx};
use crate::session;
use crate::sources;
use crate::variant::{self, DepKey, DepVariant, Requests, Variant};

pub struct Options<'a> {
    pub root: &'a Path,
    /// 当前安装目标身份；Recipe / Component 仍使用逻辑 Product。
    pub target: &'a crate::bundle::InstallTarget,
    pub ui: Mode,
    /// 整机同时运行的编译任务总数：命令行 `--parallel` > `phprt.toml` 的 `parallel` > CPU 数 - 1。
    pub parallel: usize,
    /// 同时构建的节点数：命令行 `--nodes` > `phprt.toml` 的 `nodes`；None 按 `--parallel` 自动定。
    pub nodes: Option<usize>,
    /// 方案指纹和可复制的 install 命令，写进完成标记。
    pub scheme: &'a marker::Scheme,
    /// 本次构建的工具解析结果。
    pub tools: &'a crate::tools::Resolution,
    /// 选中的编译器档位；产品没有 toolchain 声明时为 None。
    pub toolchain: Option<&'a crate::toolchain::Resolved>,
    /// 显式选择的编译器族；None 表示沿用现有 CC / CXX 行为。
    pub compiler: Option<&'a crate::compiler::Selected>,
    /// 本次解析出的 Linker；None 表示不注入（测试或未解析）。
    pub linker: Option<&'a crate::linker::Resolved>,
    /// 是否按产品规则备份被改写的登记文件。
    pub backup: bool,
    /// 构建环境：host 或 oci:<digest>。进签名，换环境必须重编。
    pub build: &'a str,
    /// `phprt.toml` 的 goproxy；Some 时在执行期覆盖子进程的 `GOPROXY`，不进签名。
    pub goproxy: Option<&'a str>,
    /// `gocache`：Go 的三个缓存目录放哪，和 `goruntime` 独立。
    pub gocache: crate::config::GoCache,
    /// `goruntime`：Go 的来源策略；只影响 `go`，进构建参数指纹。
    pub goruntime: crate::config::GoRuntime,
    /// 主 link unit 是否静态：`--static` 或 state 记住的静态意向。
    /// `mode:shared` 组件不受它影响，始终使用 shared 依赖。
    pub static_link: bool,
    /// 运行时共享库布局；决定复制还是写 opt rpath。
    pub dependency_layout: DependencyLayout,
    /// bundle `[dep_options]` 的依赖槽默认变体。
    pub dep_variants: &'a BTreeMap<String, String>,
    /// Build Environment Strip 有效策略（Dep / Tool）。
    pub build_environment_strip: crate::strip::StripConfig,
    /// Product Strip 有效策略（Product / Extension）。
    pub product_strip: crate::strip::StripConfig,
    /// Build Environment LTO 有效配方（Dep）；关闭时 enabled=false。
    pub build_environment_lto: crate::lto::Effective,
    /// Product LTO 有效配方（Product / 组件 / 扩展）；关闭时 enabled=false。
    pub product_lto: crate::lto::Effective,
    /// bundle 给的编译器 wrapper 默认（依赖库 / 产品两个作用域）。
    pub ccwrap: crate::ccwrap::Defaults,
    /// `phprt.toml` 的 `ccwrap_audit`：走 wrapper 的节点写调用日志和泄漏审计。
    pub ccwrap_audit: bool,
    /// `packages/buildflow.toml` 的 `[jobserver]`：分层并发时按宿主 make 版本选池的形式。
    pub jobserver: crate::jobserver::Rules,
    /// `--type=runtime-lib` 的根依赖槽：它用产品作用域的 Strip / LTO（`--strip` / `--lto`），
    /// 闭包里其余依赖仍用构建环境作用域。产品构建为 None。
    pub root_dep: Option<&'a str>,
}

/// `build::plan` 和 `build::run` 共用的路径口径。
///
/// `build.json` 里的规范化文本和产物检查都依赖这些路径，两处必须完全一致；
/// 否则相对 `--root` 和绝对 `--root` 会算出不同的条目，复用永远不命中。
pub struct Paths {
    pub root: PathBuf,
    pub tree: PathBuf,
    pub tree_display: String,
    pub opt: PathBuf,
    pub tools: PathBuf,
    pub build_dir: PathBuf,
    pub product_build: PathBuf,
}

impl Paths {
    fn resolve(root: &Path, product: &Target, target_name: &str) -> Result<Self> {
        let root =
            fs::canonicalize(root).with_context(|| format!("读不到项目根 {}", root.display()))?;
        let tree = layout::tree_path(&root, target_name, &product.version);
        let opt = layout::opt_dir(&root);
        Ok(Self {
            tree_display: tree.display().to_string(),
            tree,
            opt: opt.clone(),
            tools: layout::tools_dir(&root),
            build_dir: root.join(layout::build_dir_name()),
            product_build: root.join(layout::build_dir_of(target_name, product, product, &opt)),
            root,
        })
    }
}

/// 一个依赖的判定结果；命令 / 环境已在 plan 里渲染好，执行阶段直接用。
struct PlannedDep {
    entry: DepEntry,
    /// 判定时 opt 条目是否完整。
    ready: bool,
    /// 相对前缀的产物模式。
    artifacts: Vec<String>,
    /// 实际命令对应的变体节点（用于校验 configure 生成状态）。
    target: Target,
    /// 源码包与解压目标（工作区下的 `src/`）。
    source: Source,
    /// 工作区根：`<build-dir>/deps/src/<包名>/<stem>-<short8>/`。
    workspace: PathBuf,
    /// 源码根：`<workspace>/src`，也是构建 cwd 和 `{build}`。
    work: PathBuf,
    /// 依赖日志：`dep-<name>-<version>[-variant]-<short8>.log`。
    log: PathBuf,
    /// 每条命令的实际步骤标签（configure / build / install / ...）。
    labels: Vec<String>,
    /// 真实前缀下的构建命令；已复用时为空。
    commands: Vec<Cmd>,
    /// 执行前的环境（不含宿主 PATH / CFLAGS、sccache、GOPROXY）。
    env: BTreeMap<String, String>,
    /// 该 dep 静态库的 Strip 方式，由有效 LTO 是否开启推出（recipe `lto = "off"` 关闭本节点）。
    static_strip: crate::strip::StaticMode,
    /// 该 dep 的 Strip 策略：runtime-lib 根用产品作用域，其余用构建环境作用域。
    strip: crate::strip::StripConfig,
}

/// 一个工具的判定结果；签名在这里算一次，执行阶段直接复用。
struct PlannedTool {
    /// 安装前缀：`<tools>/<名字>-<版本>-<签名前 8 位>`。
    prefix: PathBuf,
    sig: String,
    artifacts: Vec<String>,
    work: PathBuf,
    commands: Vec<Cmd>,
    env: BTreeMap<String, String>,
}

/// 一次只读判定：复用前提、工具签名都在这里定下，下载/解压/编译读同一份结果。
pub struct DepPlan {
    deps: BTreeMap<DepKey, PlannedDep>,
    tools: BTreeMap<String, PlannedTool>,
    requests: Requests,
    /// 换上真实前缀的工具解析结果；执行阶段用它，不用 `Options::tools`（那里前缀是占位）。
    resolution: crate::tools::Resolution,
    /// 每个 dep 启用的 feature；调度按它算 feature 引入的依赖边。
    features: BTreeMap<String, Vec<String>>,
}

impl DepPlan {
    /// 这个依赖变体在判定时是否可直接复用。
    pub fn is_ready(&self, name: &str, variant: DepVariant) -> bool {
        self.deps
            .get(&(name.to_owned(), variant))
            .map(|dep| dep.ready)
            .unwrap_or(false)
    }

    /// 本次构建要物化的依赖变体。
    pub fn requests(&self) -> &Requests {
        &self.requests
    }

    /// 工具的真实安装前缀（预编译包直接解压到这里）。
    pub fn tool_prefix(&self, id: &str) -> Option<&Path> {
        self.tools.get(id).map(|tool| tool.prefix.as_path())
    }

    /// 某个依赖变体对应的源码条目；下载和清单使用同一份工作区路径。
    pub fn dep_source(&self, name: &str, variant: DepVariant) -> Option<&Source> {
        self.deps
            .get(&(name.to_owned(), variant))
            .map(|dep| &dep.source)
    }
}

/// 按 link unit 求每个 dep 需要的变体并集。
///
/// 主 unit（产品 + fold 组件）跟随 `main`；每个独立组件是一个恒为 shared 的
/// unit。变体沿依赖闭包传播：一个 dep 被 static unit 用到，它的依赖也请求 static。
///
/// 组件声明了 `constraints` 时只做校验：`when` 成立且父产品主 unit 以被禁的
/// 链接方式构建点名的 dep 就直接报错，不改写请求、不自动换成别的变体。
/// 声明是约束，不是默认行为。
///
/// 声明了 Build Flow 但 shared / static 都没写的 dep 不区分变体：不管谁请求，
/// 只合并成一条 `None`，只构建一次。
pub fn variant_requests(
    reg: &Registry,
    sel: &Selection,
    features: &BTreeMap<String, Vec<String>>,
    order: &[&Target],
    main: Variant,
    dep_variants: &BTreeMap<String, String>,
) -> Result<Requests> {
    let product = reg.product_any()?;
    let conflicts = variant::active_conflicts(sel, order);
    let mut out: Requests = BTreeMap::new();
    let mut record = |names: BTreeSet<String>, variant: DepVariant, unit: &str| {
        for name in names {
            out.entry(name)
                .or_default()
                .entry(variant)
                .or_insert_with(|| unit.to_owned());
        }
    };
    let main_deps = link_closure(reg, sel, features, product)?;
    record(main_deps.clone(), Some(main), "主 unit");
    let mut linked = main_deps.clone();
    for target in order.iter().filter(|t| t.kind == Kind::Component) {
        let mode = sel.mode_of(target);
        if reg.product_mode(target, &mode)?.strategy_kind()? == Strategy::Standalone {
            let closure = link_closure(reg, sel, features, target)?;
            linked.extend(closure.iter().cloned());
            record(
                closure,
                Some(Variant::Shared),
                &format!("组件 {}", target.name),
            );
        }
    }
    let mut shared_with_product: BTreeMap<String, String> = BTreeMap::new();
    // 产品的 --runtime-lib：根库和与产品共用的依赖固定 shared（dlopen 只能加载 .so，共用的
    // 依赖进程里只能有一份）；只属于 runtime-lib 的依赖按值上的 deps-variant: 取。
    // 别的 runtime-lib 的根库固定 shared，在这里按「deps-variant 为 shared」登记，冲突时同样报错。
    let mut exclusive: BTreeMap<String, (Variant, String)> = product
        .runtime_libs
        .iter()
        .filter(|lib| !linked.contains(&lib.slot))
        .map(|lib| {
            (
                lib.slot.clone(),
                (
                    Variant::Shared,
                    format!("--runtime-lib {}（根库固定 shared）", lib.slot),
                ),
            )
        })
        .collect();
    for lib in &product.runtime_libs {
        let mut closure = BTreeSet::new();
        walk_dep(reg, features, &lib.slot, &mut closure);
        let unit = format!("--runtime-lib {}", lib.slot);
        let wanted = lib.deps_variant.unwrap_or(Variant::Shared);
        for name in closure {
            if linked.contains(&name) {
                shared_with_product
                    .entry(name.clone())
                    .or_insert_with(|| lib.slot.clone());
            }
            let variant = if name == lib.slot || linked.contains(&name) {
                Variant::Shared
            } else {
                if let Some((other, owner)) = exclusive.get(&name)
                    && *other != wanted
                {
                    bail!(
                        "依赖 {name} 同时在 {owner} 和 {unit} 的闭包里，要求的形态不同（{other} / {wanted}）；\
                         一个依赖只有一种形态：把 deps-variant: 写成一样，或去掉其中一个 --runtime-lib"
                    );
                }
                exclusive.insert(name.clone(), (wanted, unit.clone()));
                wanted
            };
            out.entry(name)
                .or_default()
                .entry(Some(variant))
                .or_insert_with(|| unit.clone());
        }
    }
    let out = finish_variant_requests(reg, sel, order, dep_variants, out, &main_deps, &conflicts)?;
    check_runtime_lib_shared(&out, &shared_with_product)?;
    let runtime_lib_slots: BTreeSet<&str> = product
        .runtime_libs
        .iter()
        .map(|lib| lib.slot.as_str())
        .collect();
    check_dep_constraints(
        order,
        features,
        &out,
        &|dep, item| {
            if runtime_lib_slots.contains(dep) {
                format!("--runtime-lib '{dep}@<线>=feature:[{item}]'")
            } else {
                format!("--dep '{dep}=feature:[{item}]'")
            }
        },
        &|dep, variant| {
            (!shared_with_product.contains_key(dep) && !runtime_lib_slots.contains(dep))
                .then(|| format!("--dep {dep}=variant:{variant}"))
        },
    )?;
    Ok(out)
}

/// dep 自己声明的 `constraints`（`fact.unit = "self"`）：按求出的变体和 feature 逐份校验。
///
/// 只报错，不改请求。每个 dep 的每个变体各查一次：它链接到的依赖按
/// `variant::resolve` 取实际变体（和构建时 `plan_dep_variant` 选前缀的规则一致）。
/// `feature_arg(dep, item)` 生成在已有选择上加减一项（`item` 如 `-cgif`、`imagequant`）的写法：
/// 普通依赖是 `--dep`，单独安装的根库是 `--feature`，产品的运行时库写在 `--runtime-lib` 值上。
fn check_dep_constraints(
    order: &[&Target],
    features: &BTreeMap<String, Vec<String>>,
    requests: &Requests,
    feature_arg: &dyn Fn(&str, &str) -> String,
    variant_arg: &dyn Fn(&str, &str) -> Option<String>,
) -> Result<()> {
    let no_features = Vec::new();
    for target in order.iter().filter(|t| t.kind == Kind::Dep) {
        if target.constraints.is_empty() {
            continue;
        }
        let name = &target.name;
        let enabled = features.get(name).unwrap_or(&no_features);
        let Some(items) = requests.get(name) else {
            continue;
        };
        for (variant, unit) in items {
            for rule in &target.constraints {
                let own = variant.map(|v| v.as_str()).unwrap_or("-");
                if !rule.when.variant.is_empty() && own != rule.when.variant {
                    continue;
                }
                if !rule.when.feature.is_empty() && !enabled.contains(&rule.when.feature) {
                    continue;
                }
                let mut when: Vec<String> = Vec::new();
                if !rule.when.variant.is_empty() {
                    when.push(format!("是 {}", rule.when.variant));
                }
                if !rule.when.feature.is_empty() {
                    when.push(format!("开了 {}", rule.when.feature));
                }
                let mut fixes: Vec<String> = Vec::new();
                if !rule.when.feature.is_empty() {
                    fixes.push(format!(
                        "去掉 {}：{}",
                        rule.when.feature,
                        feature_arg(name, &format!("-{}", rule.when.feature))
                    ));
                }
                let detail = if let Some(want) = rule.fact.enabled {
                    if enabled.contains(&rule.fact.feature) != want {
                        continue;
                    }
                    let (text, verb, set) = if want {
                        (
                            format!("开 {}", rule.fact.feature),
                            "去掉",
                            format!("-{}", rule.fact.feature),
                        )
                    } else {
                        (
                            format!("不开 {}", rule.fact.feature),
                            "加上",
                            rule.fact.feature.clone(),
                        )
                    };
                    fixes.push(format!(
                        "{verb} {}：{}",
                        rule.fact.feature,
                        feature_arg(name, &set)
                    ));
                    text
                } else {
                    let Some(Some(linked)) = variant::resolve(requests, &rule.fact.dep, *variant)
                    else {
                        continue;
                    };
                    if linked.as_str() != rule.fact.variant {
                        continue;
                    }
                    let other = if linked == Variant::Shared {
                        "static"
                    } else {
                        "shared"
                    };
                    fixes.push(match variant_arg(&rule.fact.dep, other) {
                        Some(arg) => format!("{} 改 {other}：{arg}", rule.fact.dep),
                        None => format!(
                            "{} 改不了 {other}：它和 --runtime-lib 共用，两边都必须是 shared",
                            rule.fact.dep
                        ),
                    });
                    if !rule.when.variant.is_empty() {
                        let other_self = if rule.when.variant == "shared" {
                            "static"
                        } else {
                            "shared"
                        };
                        if let Some(arg) = variant_arg(name, other_self) {
                            fixes.push(format!("{name} 改 {other_self}：{arg}"));
                        }
                    }
                    format!("链接 {} 的 {}", linked, rule.fact.dep)
                };
                let mut message = format!(
                    "error[{}]: dep:{name} {} 时不能{detail}\n  本次：{name} {own}（{unit}）",
                    rule.id,
                    when.join("、")
                );
                if rule.reason.is_empty() {
                    message.push_str(&format!("\n  规则：{}（{}）", target.recipe, rule.id));
                } else {
                    message.push_str(&format!("\n  原因：{}", rule.reason));
                }
                message.push_str("\n  改法：");
                for fix in &fixes {
                    message.push_str(&format!("\n    {fix}"));
                }
                bail!("{message}");
            }
        }
    }
    Ok(())
}

/// 产品和 `--runtime-lib` 闭包共用的依赖两边都必须是 shared：任一边 static，进程里就有两份
/// 代码（一份链进产品，一份在运行时库那边）。只看 phprt 求出的变体，不按产品实测能否共存。
fn check_runtime_lib_shared(out: &Requests, shared: &BTreeMap<String, String>) -> Result<()> {
    let mut bad: Vec<(&str, &str, &str)> = Vec::new();
    for (name, lib) in shared {
        let Some(items) = out.get(name) else {
            continue;
        };
        if let Some(unit) = items.get(&Some(Variant::Static)) {
            bad.push((name, lib, unit));
        }
    }
    if bad.is_empty() {
        return Ok(());
    }
    let lines: Vec<String> = bad
        .iter()
        .map(|(name, lib, unit)| {
            format!("  {name}：产品这份是 static（{unit}），--runtime-lib {lib} 也要加载它")
        })
        .collect();
    let deps: Vec<String> = bad
        .iter()
        .map(|(name, _, _)| format!("--dep {name}=variant:shared"))
        .collect();
    let mut libs: Vec<&str> = bad.iter().map(|(_, lib, _)| *lib).collect();
    libs.sort();
    libs.dedup();
    bail!(
        "产品和 --runtime-lib 共用的依赖必须两边都是 shared，否则进程里会有两份：\n{}\n改法：\n  \
         产品这份改 shared: {}\n  或去掉运行时库: {}",
        lines.join("\n"),
        deps.join(" "),
        libs.iter()
            .map(|lib| format!("不写 --runtime-lib {lib}"))
            .collect::<Vec<_>>()
            .join(" / ")
    )
}

/// `--type=runtime-lib` 单独构建：根 dep 和它的闭包是唯一的 link unit。根库按
/// `--lib-variant`、闭包按 `--deps-variant` 取形态，`--dep <槽>=variant:` 显式覆盖闭包里的单个依赖。
#[allow(clippy::too_many_arguments)]
pub fn lib_variant_requests(
    reg: &Registry,
    sel: &Selection,
    features: &BTreeMap<String, Vec<String>>,
    order: &[&Target],
    root: &str,
    root_variant: Variant,
    deps_variant: Variant,
    dep_variants: &BTreeMap<String, String>,
) -> Result<Requests> {
    let mut closure = BTreeSet::new();
    walk_dep(reg, features, root, &mut closure);
    let unit = format!("runtime-lib {root}");
    let mut out: Requests = BTreeMap::new();
    for name in &closure {
        let wanted = if name == root {
            root_variant
        } else {
            deps_variant
        };
        out.entry(name.clone())
            .or_default()
            .insert(Some(wanted), unit.clone());
    }
    // 根库形态是本次的显式选择：recipe 没声明这种变体时报错，不按「只声明一种」静默换掉。
    if let Some(target) = order
        .iter()
        .find(|target| target.kind == Kind::Dep && target.name == root)
    {
        let available = variant::declared(target);
        if !available.is_empty() && !available.contains(&root_variant) {
            let declared: Vec<&str> = available.iter().map(|item| item.as_str()).collect();
            bail!(
                "--lib-variant {root_variant}：dep:{root} 只声明 {}",
                declared.join(" / ")
            );
        }
    }
    let out = finish_variant_requests(reg, sel, order, dep_variants, out, &closure, &[])?;
    check_dep_constraints(
        order,
        features,
        &out,
        &|dep, item| {
            if dep == root {
                format!("--feature={item}")
            } else {
                format!("--dep '{dep}=feature:[{item}]'")
            }
        },
        &|dep, variant| {
            Some(if dep == root {
                format!("--lib-variant {variant}")
            } else {
                format!("--dep {dep}=variant:{variant}")
            })
        },
    )?;
    Ok(out)
}

/// 显式 `--dep variant:`、bundle 默认变体和 recipe 声明的变体能力，按同一套规则收尾。
fn finish_variant_requests(
    reg: &Registry,
    sel: &Selection,
    order: &[&Target],
    dep_variants: &BTreeMap<String, String>,
    mut out: Requests,
    main_deps: &BTreeSet<String>,
    conflicts: &[variant::Rule],
) -> Result<Requests> {
    // 显式 `--dep name=variant:...` 覆盖自动推导；recipe 没声明这种变体时
    // 直接报错，不静默换成它能编的另一种。
    for (name, intent) in &sel.dep_intents {
        let Some(text) = &intent.variant else {
            continue;
        };
        let Some(variant) = Variant::parse(text) else {
            continue;
        };
        let Some(target) = order
            .iter()
            .find(|target| target.kind == Kind::Dep && &target.name == name)
        else {
            // 不在本次闭包里的依赖不参与构建，和版本 pin 一样忽略。
            continue;
        };
        let available = variant::declared(target);
        if available.is_empty() {
            bail!("dep:{name} 不区分变体，不能指定 variant:{variant}");
        }
        if !available.contains(&variant) {
            let declared: Vec<&str> = available.iter().map(|item| item.as_str()).collect();
            bail!(
                "--dep {name} 指定了 variant:{variant}，\
                 但 dep:{name} 只声明 {}",
                declared.join(" / ")
            );
        }
        out.insert(
            name.clone(),
            BTreeMap::from([(Some(variant), "显式 --dep variant:".to_owned())]),
        );
    }
    // bundle 的 [dep_options] 是默认值：显式 variant 已经覆盖则跳过；
    // static 把自然 shared 请求改成 static，shared 不把 static 意向降级。
    for (name, text) in dep_variants {
        let Some(target) = order
            .iter()
            .find(|target| target.kind == Kind::Dep && &target.name == name)
        else {
            // 不在本次闭包里的依赖不参与构建，忽略默认值。
            continue;
        };
        if sel
            .dep_intents
            .get(name)
            .and_then(|intent| intent.variant.as_deref())
            .is_some()
        {
            continue;
        }
        let Some(variant) = Variant::parse(text) else {
            continue;
        };
        let available = variant::declared(target);
        if available.is_empty() {
            bail!("bundle [dep_options] 指定了 {name}={text}，但 dep:{name} 不区分变体");
        }
        if !available.contains(&variant) {
            let declared: Vec<&str> = available.iter().map(|item| item.as_str()).collect();
            bail!(
                "bundle [dep_options] 指定了 {name}={text}，\
                 但 dep:{name} 只声明 {}",
                declared.join(" / ")
            );
        }
        if variant == Variant::Static
            && let Some(items) = out.get_mut(name)
        {
            let unit = items
                .values()
                .next()
                .cloned()
                .unwrap_or_else(|| "bundle [dep_options]".to_owned());
            *items = BTreeMap::from([(Some(Variant::Static), unit)]);
        }
    }
    for target in order.iter().filter(|t| t.kind == Kind::Dep) {
        let Some(items) = out.get_mut(&target.name) else {
            bail!("依赖 {} 不属于任何 link unit", target.name);
        };
        let available = variant::declared(target);
        if available.is_empty() {
            let unit = items.values().next().cloned().unwrap_or_default();
            *items = BTreeMap::from([(None, unit)]);
            continue;
        }
        let mut normalized: BTreeMap<DepVariant, String> = BTreeMap::new();
        for (requested, unit) in std::mem::take(items) {
            let Some(requested) = requested else {
                continue;
            };
            let actual = if available.contains(&requested) {
                requested
            } else {
                // 只声明一种变体是 recipe 的显式能力，按声明构建。
                *available.iter().next().expect("至少有一种变体")
            };
            normalized.entry(Some(actual)).or_insert(unit);
        }
        *items = normalized;
    }
    // 约束是声明：只报第一条（按 dep、id 排序），不替用户改写变体。
    for rule in conflicts {
        if !main_deps.contains(&rule.dep) {
            continue;
        }
        let Some(items) = out.get(&rule.dep) else {
            continue;
        };
        let Some(unit) = items.get(&Some(rule.variant)) else {
            continue;
        };
        bail!("{}", conflict_message(reg, rule, unit)?);
    }
    Ok(out)
}

/// 违反 `constraints` 时的报错：只支持哪些变体、请求来自谁、原因、怎么改。
fn conflict_message(reg: &Registry, rule: &variant::Rule, unit: &str) -> Result<String> {
    let target = reg
        .get(&format!("dep:{}", rule.dep))
        .ok_or_else(|| anyhow::anyhow!("依赖 {} 不在 registry 里", rule.dep))?;
    let allowed = variant::allowed_variants(target, &[rule.variant]);
    let allowed: Vec<String> = allowed
        .iter()
        .map(|item| item.as_str().to_owned())
        .collect();
    let component = reg.component(&rule.by)?;
    let others: Vec<String> = component
        .modes
        .iter()
        .filter(|mode| **mode != rule.mode)
        .map(|mode| format!("mode:{mode}"))
        .collect();
    let hint = if others.is_empty() {
        "去掉 --static".to_owned()
    } else {
        format!("改用 {}，或去掉 --static", others.join(" / "))
    };
    let head = if allowed.is_empty() {
        format!("dep:{} 不能再以 {} 构建", rule.dep, rule.variant)
    } else {
        format!("dep:{} 只支持 {} 变体", rule.dep, allowed.join(" / "))
    };
    let mut message = format!(
        "error[{}]: {head}（{}；component:{} 的 {} 约束）\n  \
         本次请求：{}（{unit}）",
        rule.id,
        variant::unit_label(&rule.unit),
        rule.by,
        rule.mode,
        rule.variant
    );
    if rule.reason.is_empty() {
        message.push_str(&format!("\n  规则：{}（{}）", rule.recipe, rule.id));
    } else {
        message.push_str(&format!("\n  原因：{}", rule.reason));
    }
    message.push_str(&format!("\n  {hint}"));
    Ok(message)
}

pub fn run(
    reg: &Registry,
    order: &[&Target],
    sel: &Selection,
    features: &BTreeMap<String, Vec<String>>,
    opts: &Options<'_>,
    plan: &DepPlan,
) -> Result<()> {
    let product = reg.product_any()?;
    let paths = Paths::resolve(opts.root, product, &opts.target.target)?;
    let root = paths.root.clone();
    // 在可能修改产品树之前先使旧的完成标记失效；中途失败不能让旧 marker 继续有效。
    let marker_path = crate::marker::marker_path(&root, &opts.target.target, &product.version);
    match fs::remove_file(&marker_path) {
        Ok(()) => {}
        Err(err) if err.kind() == std::io::ErrorKind::NotFound => {}
        Err(err) => {
            return Err(err)
                .with_context(|| format!("删除旧完成标记 {} 失败", marker_path.display()));
        }
    }
    let tree_path = paths.tree.clone();
    let tree = paths.tree_display.clone();
    let product_build = paths.product_build.clone();
    let parallel = opts.parallel;
    let host = HostEnv::from_process();
    let sccache = Sccache::from_process(Some(product))?;
    let ccwrap_dir = crate::ccwrap::prepare(&paths.build_dir)?;
    let (wrap_cc, wrap_cxx) = (
        crate::toolchain::cc_name(Some(product)),
        crate::toolchain::cxx_name(Some(product)),
    );
    let ccwrap = crate::ccwrap::Apply {
        dir: &ccwrap_dir,
        cc: &wrap_cc,
        cxx: &wrap_cxx,
        sccache: sccache.is_some(),
        audit: ccwrap_audit(opts, &paths),
    };
    let main = variant::main_variant(opts.static_link);
    let requests = &plan.requests;
    // 只要有任何 static 变体，就可能需要 pkg-config --static。
    let pkgconfig_dir = pkgconfig_wrapper_dir(
        &root,
        product,
        &opts.target.target,
        requests
            .values()
            .any(|items| items.contains_key(&Some(Variant::Static))),
    )?;
    // 依赖共享存储：<root>/<opt>/<包名>-<版本>-<build_id 前 8 位>，跨产品复用。
    let opt_dir = paths.opt.clone();
    // plan 的判定结果就是这次构建的依据：命令、环境、签名、依赖 build_id 都直接用。
    let dep_builds: BTreeMap<DepKey, DepEntry> = plan
        .deps
        .iter()
        .map(|(key, dep)| (key.clone(), dep.entry.clone()))
        .collect();
    let mut dep_sigs: BTreeMap<DepKey, String> = dep_builds
        .iter()
        .map(|(key, entry)| (key.clone(), entry.build_id.clone()))
        .collect();
    let tool_sigs: BTreeMap<String, String> = plan
        .tools
        .iter()
        .map(|(key, tool)| (key.clone(), tool.sig.clone()))
        .collect();

    // 每个 dep 变体是一个独立节点；产品和组件各一个节点。
    let mut nodes: Vec<Target> = Vec::new();
    for target in order {
        if target.kind == Kind::Dep {
            for variant in variant::variants_of(requests, &target.name) {
                nodes.push(variant::target_for_variant(target, variant)?);
            }
        } else {
            nodes.push((*target).clone());
        }
    }

    let mut steps = Vec::new();
    // 工具步骤的收尾信息：按步骤 tag 查。Strip 和完成标记在工具锁内、本次实际构建时做。
    let mut tool_finish: BTreeMap<String, ToolFinish> = BTreeMap::new();
    let mut component_artifacts: BTreeMap<String, Vec<String>> = BTreeMap::new();
    // 运行时布局要用的信息：产品自管的依赖槽，以及每个入口节点的产物模式和闭包。
    let self_managed: BTreeSet<String> = product
        .profile
        .runtime
        .self_managed
        .iter()
        .cloned()
        .collect();
    let mut entry_specs: Vec<EntrySpec> = Vec::new();
    // 每个步骤对应的节点：给分层并发算依赖边。
    let mut step_targets: Vec<&Target> = Vec::new();
    for target in &nodes {
        let node_variant: DepVariant = match target.kind {
            Kind::Dep => target.variant,
            _ => Some(variant::unit_variant(reg, sel, target, main)?),
        };
        // 不区分变体的 dep 没有自己的变体，展开 {dep:X} 时按主 unit 取前缀。
        let preferred = node_variant.unwrap_or(main);
        let mode = if target.kind == Kind::Component {
            Some(sel.mode_of(target))
        } else {
            None
        };
        let strategy = match (&mode, target.kind) {
            (Some(mode), Kind::Component) => Some(reg.product_mode(target, mode)?.strategy_kind()?),
            _ => None,
        };
        if strategy == Some(Strategy::Fold) {
            continue;
        }

        // 工具和依赖在 build::plan 里已经算好（环境见 plan_dep_variant）；这里只压步骤，
        // 不再重算签名。下面的环境只用于产品和组件。
        if matches!(target.kind, Kind::Tool | Kind::Dep) {
            steps.push(node_step(
                target,
                node_variant,
                plan,
                &NodeStepEnv {
                    host: &host,
                    jobserver: &opts.jobserver,
                    parallel,
                    sccache: sccache.as_ref(),
                    ccwrap: Some(&ccwrap),
                    ccwrap_defaults: &opts.ccwrap,
                    goproxy: opts.goproxy,
                    root: &root,
                    tool_sigs: &tool_sigs,
                    build_dir: &paths.build_dir,
                    requested_target: &opts.target.target,
                    product_name: &product.name,
                },
                &mut tool_finish,
            )?);
            step_targets.push(target);
            continue;
        }

        // dep 的前缀由 build_id 决定；先用占位符渲染一次，算出 build_id 后再换成真路径。
        let prefix = match target.kind {
            Kind::Dep => layout::opt_prefix(
                &opt_dir,
                target.build_key(),
                &target.version,
                BUILD_ID_PLACEHOLDER,
            ),
            // 工具节点在上面已经交给 node_step。
            Kind::Tool => unreachable!("工具节点不走产品循环"),
            _ => tree_path.clone(),
        };
        let work = work_dir(
            &root,
            &opts.target.target,
            target,
            product,
            strategy,
            mode.as_deref(),
        );
        let deps = if target.kind == Kind::Tool {
            BTreeSet::new()
        } else {
            link_closure(reg, sel, features, target)?
        };
        let component_deps = component_dependency_names(reg, sel, target)?;
        // 每个节点只链接自己变体的前缀：static 主 unit 用 .a，shared 组件用 .so。
        // 不区分变体的 dep 没有自己的变体，按主 unit 的前缀解析。
        let mut linked: Vec<(String, Option<Variant>, PathBuf)> = Vec::new();
        for name in &deps {
            let Some(actual) = variant::resolve(requests, name, Some(preferred)) else {
                continue;
            };
            if let Some(entry) = dep_builds.get(&(name.clone(), actual)) {
                linked.push((name.clone(), actual, entry.prefix.clone()));
            }
        }
        let link_prefixes: Vec<PathBuf> = linked.iter().map(|(_, _, p)| p.clone()).collect();
        let tool_prefixes: Vec<PathBuf> = plan.resolution.prefixes(&target.id());

        let mut env = if target.kind == Kind::Tool {
            BuildEnv::from_vars(tool_build_env(&tool_prefixes))
        } else {
            build_env(&tree, &link_prefixes, &tool_prefixes)
        };
        // 产品输入只给产品和组件；依赖编译与产品无关，不带产品指定的目录。
        if matches!(target.kind, Kind::Product | Kind::Component) {
            let bins = crate::domain::for_product(product)?.input_bins(product);
            prepend_input_bins(&mut env, &bins);
        }
        if target.kind == Kind::Component {
            // 组件步骤会运行产品自己的可执行文件（phpize / php）。产品可能已经
            // 链接了折叠组件的共享依赖（例如 libzip），这些依赖的传递运行时库
            // 不在本组件的 link_closure 里；缺了它们，php 会在加载阶段失败。
            let runtime_prefixes: Vec<PathBuf> = link_closure(reg, sel, features, product)?
                .iter()
                .filter_map(|name| {
                    let actual = variant::resolve(requests, name, Some(main))?;
                    dep_builds
                        .get(&(name.clone(), actual))
                        .map(|entry| entry.prefix.clone())
                })
                .collect();
            append_runtime_rpath(&mut env, &runtime_prefixes);
        }
        // 构建期 rpath 目录在 profile / recipe 追加之前已经定下；CMake flow 要单独
        // 把它写进三个 linker flags 变量（CMake 只看第一次 configure 的环境 LDFLAGS）。
        let build_rpath_flags = rpath_link_flags(&env.rpath_dirs);
        let node_ctx = ctx(
            &tree,
            &opts.target.target,
            &root,
            &work,
            &prefix,
            &product.inputs,
            &ctx_deps(&dep_builds, requests, Some(preferred)),
            &opt_dir,
        );
        if !matches!(target.kind, Kind::Dep | Kind::Tool) {
            for (key, value) in profile_env(
                product,
                target,
                &node_ctx,
                plan.resolution.tools_of(&target.id()),
                opts.gocache,
            )? {
                // 构建环境已经把每个依赖前缀的 -L 放进 LDFLAGS；产品 profile 追加的
                // 链接标志（如 PHP 7.4–8.5 LTO 的 -ffixed-*）不能覆盖这些搜索路径。
                if key == "LDFLAGS" {
                    append_env(&mut env, &key, &value);
                } else {
                    env.insert(key, value);
                }
            }
        }
        if target.kind == Kind::Component {
            env.extend(component_env(reg, target, &node_ctx)?);
        }
        if target.kind == Kind::Product {
            for name in &target.components {
                let component = reg.component(name)?;
                let component_mode = sel.mode_of(component);
                if reg
                    .product_mode(component, &component_mode)?
                    .strategy_kind()?
                    == Strategy::Fold
                {
                    let extra = component_env(reg, component, &node_ctx)?;
                    for (key, value) in extra {
                        // 多个 fold 组件都可能需要往 LIBS 末尾补链接库（如 ldap 的
                        // -lssl -lcrypto 与 memcached 的 -lstdc++）；按组件顺序拼接。
                        if key == "LIBS"
                            && let Some(previous) = env.get_mut(&key)
                        {
                            if !previous.is_empty() {
                                previous.push(' ');
                            }
                            previous.push_str(&value);
                            continue;
                        }
                        if let Some(previous) = env.get(&key)
                            && previous != &value
                        {
                            bail!(
                                "组件 {} 的 {key} 与已有环境变量冲突（{previous} / {value}）",
                                component.name
                            );
                        }
                        env.insert(key, value);
                    }
                }
            }
        }

        if target.kind != Kind::Tool {
            append_compiler_env(&mut env, opts.compiler);
        }
        if target.kind != Kind::Tool
            && let Some(dir) = &pkgconfig_dir
        {
            prepend_pkgconfig(&mut env, dir);
        }
        if target.kind != Kind::Tool && node_variant == Some(Variant::Static) {
            env.insert("PHPRT_PKG_STATIC".to_owned(), "1".to_owned());
        }

        // 档位参数永远在最后：宿主 CFLAGS 在执行时才前置，recipe 的 env 已经
        // 覆盖了 -O2 基础值，这里再追加保证 -std=gnu17 之类的参数不被顶掉。
        // 工具节点不加：工具跨产品共享，不能带某个产品的兼容参数。
        if target.kind != Kind::Tool
            && let Some(selected) = opts.toolchain
        {
            append_env(&mut env, "CFLAGS", &selected.cflags);
            append_env(&mut env, "CXXFLAGS", &selected.cxxflags);
        }
        if target.kind != Kind::Tool {
            append_lto_env(&mut env, &opts.product_lto);
        }
        let linker_usage = match opts.linker {
            Some(resolved) => crate::linker::target_usage(
                resolved,
                target.kind,
                target.build.as_ref(),
                crate::linker::cmake_version(plan.resolution.tools_of(&target.id())),
            )?,
            None => None,
        };
        if target.kind != Kind::Tool
            && let Some(usage) = &linker_usage
        {
            crate::linker::append_env(&mut env, usage)?;
        }
        // shared-opt：入口产物链接时写 DT_RPATH，指向自己的共享闭包 opt 前缀。
        // 产品自管（self_managed）的依赖不进 rpath，编译期 -L 照常。
        let runtime_rpath_dirs: Vec<String> = linked
            .iter()
            .filter(|(name, actual, _)| {
                *actual == Some(Variant::Shared) && !self_managed.contains(name)
            })
            .map(|(_, _, prefix)| prefix.join("lib").display().to_string())
            .collect();
        let entry_rpath_flags = rpath_link_flags(&runtime_rpath_dirs);
        let inject_rpath = opts.dependency_layout == DependencyLayout::SharedOpt
            && matches!(target.kind, Kind::Product | Kind::Component)
            && node_variant == Some(Variant::Shared)
            && !runtime_rpath_dirs.is_empty();
        if inject_rpath {
            append_env(&mut env, "LDFLAGS", &entry_rpath_flags);
        }

        let (mut commands, artifacts) = match target.kind {
            Kind::Product => {
                let extra = render::product_configure_extra(reg, target, sel, &node_ctx)?;
                let flow = target
                    .build
                    .as_ref()
                    .ok_or_else(|| anyhow::anyhow!("product:{} 缺少 build", target.name))?;
                let mut plan = crate::flow::explain(flow, &extra, &node_ctx, reg)?;
                apply_compiler_to_plan(&mut plan, opts.compiler);
                if let Some(usage) = &linker_usage {
                    crate::linker::apply_to_plan(usage, &mut plan)?;
                }
                // CMake 不读环境 LDFLAGS，要单独追加到三个 linker flags 变量。
                // 构建期 rpath 先追加，shared-opt 的入口 rpath 再追加在后。
                if matches!(target.build, Some(crate::flow::BuildFlow::Cmake(_))) {
                    append_cmake_linker_flags(&mut plan, &build_rpath_flags)?;
                    if inject_rpath {
                        append_cmake_linker_flags(&mut plan, &entry_rpath_flags)?;
                    }
                }
                plan.dedupe_configure_args();
                let flowed = flow_commands(plan);
                let mut commands = folded_prepare_commands(
                    reg,
                    &opts.target.target,
                    target,
                    sel,
                    &root,
                    &tree,
                    &prefix,
                    &ctx_deps(&dep_builds, requests, Some(main)),
                    &opt_dir,
                )?;
                for line in &target.prepare {
                    commands.push(Cmd::Shell(render::expand(line, &node_ctx, reg)?));
                }
                commands.extend(flowed);
                let mut artifacts =
                    artifacts_expanded(&crate::behavior::product_artifacts(target), target);
                for name in &target.components {
                    let component = reg.component(name)?;
                    let component_mode = sel.mode_of(component);
                    let def = reg.product_mode(component, &component_mode)?;
                    if def.strategy_kind()? == Strategy::Fold {
                        artifacts.extend(artifacts_expanded(&def.artifacts, component));
                    }
                }
                let domain = crate::domain::for_product(target)?;
                for section in domain.sections() {
                    let Some(entries) = domain.entries(section) else {
                        continue;
                    };
                    let selected = target.selected_sections.get(section);
                    for (name, build_target) in entries {
                        if selected.is_some_and(|selection| selection.contains_key(name)) {
                            artifacts.extend(artifacts_expanded(&build_target.artifacts, target));
                        }
                    }
                }
                let mut seen = std::collections::BTreeSet::new();
                artifacts.retain(|item| seen.insert(item.clone()));
                (commands, artifacts)
            }
            Kind::Component => {
                let mode_name = mode.clone().unwrap_or_default();
                let def = reg.product_mode(target, &mode_name)?;
                let flags = render::component_configure(reg, target, sel, &node_ctx)?;
                let commands = component_commands(target, def, &flags, &node_ctx, reg)?;
                let artifacts = if target.artifacts.is_empty() {
                    artifacts_expanded(&def.artifacts, target)
                } else {
                    artifacts_expanded(&target.artifacts, target)
                };
                component_artifacts.insert(target.name.clone(), artifacts.clone());
                (commands, artifacts)
            }
            _ => unreachable!("dep 和 tool 在前面已经处理并 continue"),
        };

        // 入口产物：产品主二进制、libphp.so、standalone 组件 .so。运行时布局按它们
        // 逐个写 rpath；fold 组件的产物已经并进产品 artifacts，不单独记。
        if matches!(target.kind, Kind::Product | Kind::Component) {
            // 运行时库由产品进程 dlopen：shared-opt 下把它们的 opt lib 目录追加到
            // 产品入口产物的 DT_RPATH；组件自己的产物不加。
            let runtime_lib_dirs = if target.kind == Kind::Product {
                runtime_lib_dirs(reg, features, order, requests, &dep_builds, &self_managed)
            } else {
                Vec::new()
            };
            entry_specs.push(EntrySpec {
                patterns: artifacts.clone(),
                rpath_dirs: runtime_rpath_dirs.clone(),
                runtime_lib_dirs,
                runtime_ignore: target.runtime_ignore.keys().cloned().collect(),
            });
        }

        let artifacts: Vec<PathBuf> = artifacts.into_iter().map(|rel| prefix.join(rel)).collect();

        let copy_from = match (target.kind, target.source.as_str(), strategy) {
            (Kind::Component, "bundled", Some(Strategy::Standalone)) => {
                Some(product_build.join(render::bundled_source_path(product, target)?))
            }
            _ => None,
        };
        let copy_sig = copy_from.as_deref().map(source_sig).transpose()?;
        let sig = signature(
            reg,
            target,
            &SigInputs {
                strategy,
                variant: node_variant,
                commands: &commands,
                env: &env,
                artifacts: &artifacts,
                copy_from: copy_sig.as_deref(),
                dep_sigs: &dep_sigs,
                deps: &deps,
                component_deps: &component_deps,
                tools: plan.resolution.tools_of(&target.id()),
                tool_sigs: &tool_sigs,
                build: opts.build,
            },
        )?;
        dep_sigs.insert((target.name.clone(), node_variant), sig.clone());

        // 签名只用工具生成的确定性环境；宿主的 PATH / CFLAGS 和并行度在这里才接上，
        // 换 shell、上 CI、机器核数不同都不会让整棵树重编。sccache 同理：
        // 只改执行用的 CC / CXX 或 cmake launcher，签名里仍然是真实编译器名。
        // 宿主 LDFLAGS 可能带 -fuse-ld=，和 Linker 注入冲突时必须在执行前报错。
        if target.kind != Kind::Tool
            && let Some(usage) = &linker_usage
            && crate::linker::host_conflicts(host.ldflags(), usage)
        {
            bail!(
                "宿主 LDFLAGS 里已经有 {}，和 linker 注入冲突；\
                 去掉宿主里的链接器参数，或改用 linker=system",
                usage.label()
            );
        }
        let decision = ccwrap_decision(reg, sel, target, &opts.ccwrap)?;
        if let Some(note) = &decision.note {
            println!("注意: {note}");
        }
        let wrap = decision.wrapper;
        if wrap {
            crate::ccwrap::take_paths(&mut env, &mut commands);
        }
        add_host_env(&mut env, &host, parallel);
        if wrap {
            ccwrap.apply(&mut env, &mut commands);
            ccwrap.audit_env(&mut env, &step_tag(target));
        } else if let Some(sccache) = &sccache {
            // CMake 里 CC="sccache gcc" 会被当成"编译器是 sccache、gcc 是第一个参数"，
            // bundled 项目的 autoconf / ASM 步骤会直接跑 `sccache -D...` 失败；
            // cmake 自己的编译走 CMAKE_*_COMPILER_LAUNCHER，环境里的 CC / CXX
            // 保持真实编译器。
            if matches!(target.build, Some(crate::flow::BuildFlow::Cmake(_))) {
                sccache.apply_launcher(&mut commands);
            } else {
                sccache.apply(&mut env);
            }
        }
        // Go 模块代理只影响这次执行，不进签名；disable 时保持宿主 go 的配置。
        if let Some(value) = opts.goproxy {
            env.insert("GOPROXY".to_owned(), value.to_owned());
        }

        // 没有源码包的节点：产品（如 FrankenPHP 由 xcaddy 取源码）或工具
        // （`go install` 那类）只需要一个空的工作目录。
        if target.url.is_empty() && matches!(target.kind, Kind::Product | Kind::Tool) {
            fs::create_dir_all(&work)
                .with_context(|| format!("建不了构建目录 {}", work.display()))?;
        }

        steps.push(Step {
            tag: step_tag(target),
            dep: None,
            cwd: work.clone(),
            copy_from,
            commands,
            labels: Vec::new(),
            env: env.into_vars(),
            artifacts,
            sig,
            log: step_log(
                &paths.build_dir,
                &opts.target.target,
                &product.name,
                target,
                None,
            ),
            reuse: None,
            after: Vec::new(),
            exclusive: false,
            jobserver: jobserver_use(
                &opts.jobserver,
                target,
                plan.resolution.tools_of(&target.id()),
            ),
        });
        step_targets.push(target);
    }
    schedule_steps(Some(sel), features, &step_targets, &mut steps);

    // 非 dep 节点签名变化时删掉旧工作目录并重新准备源码，不再执行 recipe 清理命令。
    let cache = layout::downloads_dir(&root);
    let sources = sources::collect(
        Some(product),
        &opts.target.target,
        order,
        &root,
        &cache,
        Some(plan),
    )?;
    reset_stale_workdirs(&steps, &sources, |source| {
        phprt_extract::extract_with_session(source, None, opts.ui)
    })?;

    // pkg-config 包装脚本必须在执行前写好；是否加 --static 由每个步骤的环境变量决定。
    if let Some(dir) = &pkgconfig_dir {
        write_pkgconfig_wrapper(dir)?;
    }

    // 每个依赖步骤在 dep 锁内执行：复核 opt、恢复工作区/会话、写 build.json。
    let handler = DepHandler {
        root: &root,
        ui: opts.ui,
        deps: &plan.deps,
        active: std::sync::Mutex::new(BTreeMap::new()),
        strip: &opts.build_environment_strip,
        tools: &tool_finish,
        active_tool: std::sync::Mutex::new(BTreeMap::new()),
    };
    let times_path = layout::node_times_file(opts.root, &opts.target.target, &opts.target.series);
    let times = read_node_times(&times_path);
    let summary = phprt_build::run_with(
        &steps,
        &phprt_build::Options {
            ui: opts.ui,
            parallel: opts.parallel,
            nodes: opts.nodes,
            times: times.clone(),
            stats_dir: crate::runlog::dir().map(Path::to_path_buf),
            sample_system: !crate::buildenv::in_container(),
            jobserver: build_jobserver(opts, &paths.build_dir)?,
        },
        Some(&handler),
    )?;
    write_node_times(&times_path, times, &summary.took);
    // 产品对 opt 条目的本地引用，供 GC 和增量重建使用；和 state / scheme 无关。
    write_dep_relations(&tree_path, &dep_builds)?;

    let tree = PathBuf::from(&tree);
    // rpath 用本产品解析到的 patchelf：宿主满足就用宿主，否则用 build/tools 里
    // 刚构建的那一版，避免“检查通过但实际没用到它”。
    let patchelf = plan
        .resolution
        .tools_of(&product.id())
        .iter()
        .find(|tool| tool.name == "patchelf")
        .and_then(|tool| tool.prefix.as_ref())
        .map(|prefix| absolute_tool_prefix(prefix).join("bin/patchelf"));
    deploy_libs(
        reg,
        sel,
        features,
        product,
        order,
        requests,
        &tree,
        &dep_builds,
        patchelf.as_deref(),
        opts.dependency_layout,
        &self_managed,
        &entry_specs,
        &paths.opt,
    )?;
    actions::run(
        reg,
        product,
        sel,
        &tree,
        &actions::Options {
            root: opts.root,
            backup: opts.backup,
        },
    )?;
    let notes =
        crate::strip::run_with(&tree, &opts.product_strip, opts.product_lto.static_strip())?;
    append_log_lines(
        &step_log(
            &paths.build_dir,
            &opts.target.target,
            &product.name,
            product,
            None,
        ),
        &notes,
    )?;
    verify(reg, product, &tree)?;
    let target = format!("{}@{}", opts.target.target, opts.target.series);
    write_entry(&root, product, &opts.target.target, &target)?;
    // 整条流水线（含产品校验和入口）都成功了才写完成标记，且是最后一步。
    let compiler_identity = opts
        .compiler
        .map(|selected| selected.identity_text())
        .unwrap_or_default();
    let installed = marker::InstalledTree {
        version: product.version.clone(),
        target: opts.target.target.clone(),
        product: opts.target.product.clone(),
        series: opts.target.series.clone(),
        tag: opts.target.tag.clone(),
        package_name: opts.target.package_name.clone(),
        scheme: opts.scheme.digest.clone(),
        resolution: marker::resolution_digest(
            &product.version,
            &resolution_nodes(reg, sel, features, order)?,
        ),
        inputs: marker::inputs_digest_with_linker(
            order,
            sel,
            opts.build,
            opts.goruntime,
            opts.gocache,
            opts.linker,
            opts.dependency_layout,
            &opt_dir,
            opts.dep_variants,
            &opts.product_strip,
            &opts.product_lto.identity_text(),
            &compiler_identity,
        ),
        scheme_cmd: opts.scheme.command.clone(),
        toolchain: opts
            .toolchain
            .map(|tc| {
                format!(
                    "{} {} triple={}",
                    tc.facts.cc, tc.facts.gcc, tc.facts.triple
                )
            })
            .unwrap_or_default(),
        components: component_facts(reg, product, sel, &tree, &component_artifacts)?,
    };
    marker::write(&root, &opts.target.target, &product.version, &installed)?;
    Ok(())
}

/// 工具 / 依赖步骤的执行期环境：宿主变量、并行度、sccache、GOPROXY。
struct NodeStepEnv<'a> {
    host: &'a HostEnv,
    jobserver: &'a crate::jobserver::Rules,
    parallel: usize,
    sccache: Option<&'a Sccache>,
    ccwrap: Option<&'a crate::ccwrap::Apply<'a>>,
    ccwrap_defaults: &'a crate::ccwrap::Defaults,
    goproxy: Option<&'a str>,
    root: &'a Path,
    tool_sigs: &'a BTreeMap<String, String>,
    build_dir: &'a Path,
    requested_target: &'a str,
    product_name: &'a str,
}

/// wrapper 审计设置：`ccwrap_audit` 开着且有批次目录时启用。允许的前缀是 opt、构建目录、
/// 安装树和下载目录；其他绝对路径的 `-I` / `-isystem` / `-L` 记为泄漏。
fn ccwrap_audit(opts: &Options<'_>, paths: &Paths) -> Option<crate::ccwrap::Audit> {
    if !opts.ccwrap_audit {
        return None;
    }
    let dir = crate::runlog::dir()?.to_path_buf();
    let canon = |p: PathBuf| fs::canonicalize(&p).unwrap_or(p);
    let mut allow = vec![
        canon(paths.opt.clone()),
        canon(paths.build_dir.clone()),
        canon(paths.tree.clone()),
        canon(layout::downloads_dir(&paths.root)),
    ];
    allow.dedup();
    let mut compilers = Vec::new();
    if let Some(tc) = opts.toolchain {
        for c in [tc.facts.cc.as_str(), tc.facts.cxx.as_str()] {
            if !c.is_empty() {
                compilers.push(c.to_owned());
            }
        }
    }
    if compilers.is_empty() {
        compilers.push(crate::toolchain::cc_name(None));
        compilers.push(crate::toolchain::cxx_name(None));
    }
    let mut ignore = Vec::new();
    for compiler in compilers {
        ignore.extend(crate::ccwrap::default_search_dirs(&compiler));
    }
    ignore.sort();
    ignore.dedup();
    Some(crate::ccwrap::Audit { dir, allow, ignore })
}

/// 节点的编译器 wrapper 推导。产品节点合并产品 recipe 和 fold 组件的声明（同一次编译）；
/// 其他节点只看自己。
pub(crate) fn ccwrap_decision(
    reg: &Registry,
    sel: &Selection,
    target: &Target,
    defaults: &crate::ccwrap::Defaults,
) -> Result<crate::ccwrap::Decision> {
    let constraint = if target.kind == Kind::Product {
        let mut items = vec![(target.id(), target.ccwrap)];
        for name in &target.components {
            let component = reg.component(name)?;
            let mode = sel.mode_of(component);
            if reg.product_mode(component, &mode)?.strategy_kind()? == Strategy::Fold {
                items.push((component.id(), component.ccwrap));
            }
        }
        crate::ccwrap::merge_constraints(items)?
    } else {
        target.ccwrap
    };
    crate::ccwrap::decide(
        target,
        defaults.for_kind(target.kind),
        constraint,
        &defaults.flows,
    )
}

/// 把计划里已经算好的工具 / 依赖节点压成执行步骤；不重算签名。
fn node_step(
    target: &Target,
    node_variant: DepVariant,
    plan: &DepPlan,
    run: &NodeStepEnv<'_>,
    tool_finish: &mut BTreeMap<String, ToolFinish>,
) -> Result<Step> {
    // 两条路径：走 wrapper 的节点在这里改执行环境；其余节点照原样用环境变量。
    let decision = crate::ccwrap::decide(
        target,
        run.ccwrap_defaults.for_kind(target.kind),
        target.ccwrap,
        &run.ccwrap_defaults.flows,
    )?;
    if let Some(note) = &decision.note {
        println!("注意: {note}");
    }
    let wrap = run.ccwrap.filter(|_| decision.wrapper);
    let jobserver = jobserver_use(
        run.jobserver,
        target,
        plan.resolution.tools_of(&target.id()),
    );
    let finish_env = |env: &mut BTreeMap<String, String>, commands: &mut [Cmd]| {
        if wrap.is_some() {
            crate::ccwrap::take_paths(env, commands);
        }
        add_host_env(env, run.host, run.parallel);
        match (wrap, run.sccache) {
            // sccache 放进 wrapper 里（Apply::sccache），外面不再套。
            (Some(apply), _) => {
                apply.apply(env, commands);
                apply.audit_env(env, &step_tag(target));
            }
            (None, Some(sccache)) => sccache.apply(env),
            (None, None) => {}
        }
        if let Some(value) = run.goproxy {
            env.insert("GOPROXY".to_owned(), value.to_owned());
        }
    };
    if target.kind == Kind::Tool {
        let planned = plan
            .tools
            .get(&target.id())
            .with_context(|| format!("构建计划里缺少工具 {}", target.id()))?;
        let prefix = planned.prefix.clone();
        let artifacts: Vec<PathBuf> = planned
            .artifacts
            .iter()
            .map(|item| prefix.join(item))
            .collect();
        let mut env = planned.env.clone();
        let mut commands = planned.commands.clone();
        finish_env(&mut env, &mut commands);
        if target.url.is_empty() {
            fs::create_dir_all(&planned.work)
                .with_context(|| format!("建不了构建目录 {}", planned.work.display()))?;
        }
        tool_finish.insert(
            step_tag(target),
            ToolFinish {
                prefix: prefix.clone(),
                sig: run.tool_sigs.get(&target.id()).cloned().unwrap_or_default(),
                artifacts: artifacts.clone(),
                lock: layout::tool_lock_path(run.root, &target.name, &target.version, &planned.sig),
            },
        );
        return Ok(Step {
            tag: step_tag(target),
            dep: None,
            cwd: planned.work.clone(),
            copy_from: None,
            commands,
            labels: Vec::new(),
            env,
            artifacts,
            sig: planned.sig.clone(),
            log: step_log(
                run.build_dir,
                run.requested_target,
                run.product_name,
                target,
                None,
            ),
            reuse: None,
            after: Vec::new(),
            exclusive: false,
            jobserver: jobserver.clone(),
        });
    }
    let key = (target.name.clone(), node_variant);
    let planned = plan
        .deps
        .get(&key)
        .with_context(|| format!("构建计划里缺少依赖 {}", dep_key(&target.name, node_variant)))?;
    let entry = &planned.entry;
    let artifacts_abs: Vec<PathBuf> = planned
        .artifacts
        .iter()
        .map(|item| entry.prefix.join(item))
        .collect();
    let mut env = planned.env.clone();
    let mut commands = planned.commands.clone();
    finish_env(&mut env, &mut commands);
    Ok(Step {
        tag: step_tag(target),
        dep: Some(dep_key(&target.name, node_variant)),
        cwd: planned.work.clone(),
        copy_from: None,
        commands,
        labels: planned.labels.clone(),
        env,
        artifacts: artifacts_abs,
        sig: String::new(),
        log: planned.log.clone(),
        reuse: None,
        after: Vec::new(),
        exclusive: false,
        jobserver,
    })
}

/// 在下载/解压之前做一次只读判定：工具签名、依赖条目和复用状态。
///
/// 这里只算不写：`build.json`、静态视图、opt 目录都由 `build::run` 在执行时落盘。
/// 判定结果同时交给下载、解压和编译，三段读同一份，避免“解压跳过了、编译要重编”。
pub fn plan(
    reg: &Registry,
    order: &[&Target],
    sel: &Selection,
    features: &BTreeMap<String, Vec<String>>,
    opts: &Options<'_>,
) -> Result<DepPlan> {
    let product = reg.product_any()?;
    let paths = Paths::resolve(opts.root, product, &opts.target.target)?;
    let main = variant::main_variant(opts.static_link);
    let requests = variant_requests(reg, sel, features, order, main, opts.dep_variants)?;
    plan_nodes(
        reg,
        order,
        sel,
        features,
        opts,
        &paths,
        Some(product),
        requests,
    )
}

/// 工具和依赖节点的只读判定；产品构建和 `--type=runtime-lib` 单独构建共用。
///
/// `product` 只用来取 profile 里的 `CC` / 产品输入；runtime-lib 没有产品时为 None，
/// 依赖的 build_id 本来就与产品无关。
#[allow(clippy::too_many_arguments)]
fn plan_nodes(
    reg: &Registry,
    order: &[&Target],
    sel: &Selection,
    features: &BTreeMap<String, Vec<String>>,
    opts: &Options<'_>,
    paths: &Paths,
    product: Option<&Target>,
    requests: Requests,
) -> Result<DepPlan> {
    let no_inputs = BTreeMap::new();
    let inputs = product.map(|product| &product.inputs).unwrap_or(&no_inputs);
    let main = variant::main_variant(opts.static_link);
    let mut deps: BTreeMap<DepKey, PlannedDep> = BTreeMap::new();
    let mut tools: BTreeMap<String, PlannedTool> = BTreeMap::new();
    let mut dep_builds: BTreeMap<DepKey, DepEntry> = BTreeMap::new();
    let mut tool_sigs: BTreeMap<String, String> = BTreeMap::new();
    let mut real_prefixes: BTreeMap<String, PathBuf> = BTreeMap::new();
    let mut resolution = opts.tools.clone();
    // 工具节点按宿主工具链构建，不继承显式选择的编译器族；签名要记实际使用的
    // 宿主编译器，不能把产品选中的 Clang 事实套到仍由宿主 GCC 编译的工具上。
    let compiler = if order.iter().any(|node| node.kind == Kind::Tool) {
        Some(crate::toolchain::probe(product, false)?)
    } else {
        None
    };
    // dep 的 build.json 要记编译器版本：换编译器必须重编，不能假命中。
    // oci 构建的编译器由镜像摘要（`build=`）决定，不再记宿主的探测结果。
    let dep_compiler: Option<crate::toolchain::Facts> =
        if opts.build == "host" && order.iter().any(|node| node.kind == Kind::Dep) {
            Some(match opts.toolchain {
                Some(selected) => selected.facts.clone(),
                None => crate::toolchain::probe(product, false)?,
            })
        } else {
            None
        };

    for target in order {
        match target.kind {
            Kind::Tool => {
                // 前缀由签名决定：先用占位前缀渲染一次算签名，再用真实前缀渲染执行用的命令。
                let node_tools = resolution.tools_of(&target.id()).to_vec();
                let tool_prefixes = resolution.prefixes(&target.id());
                // `for_sig` 时 `{package_dir}` 留成原文：签名不随仓库位置变，文件内容另按
                // package_file_digests 进签名。
                let render =
                    |prefix: &Path,
                     for_sig: bool|
                     -> Result<(PathBuf, BTreeMap<String, String>, Vec<Cmd>)> {
                        let work = tool_work_dir(&paths.root, target, prefix);
                        let mut env = tool_build_env(&tool_prefixes);
                        let mut node_ctx = ctx(
                            &paths.tree_display,
                            &opts.target.target,
                            &paths.root,
                            &work,
                            prefix,
                            inputs,
                            &ctx_deps(&dep_builds, &requests, Some(main)),
                            &paths.opt,
                        );
                        env.extend(tool_env(target, &node_ctx, &node_tools, opts.gocache)?);
                        let mut commands = match &target.build {
                            Some(flow) => {
                                let plan = crate::flow::explain(flow, &[], &node_ctx, reg)?;
                                flow_commands(plan)
                            }
                            None => Vec::new(),
                        };
                        // 选中的 tool feature：make 追加在基础 Flow 之后，`{package_dir}` 指 recipe 目录。
                        node_ctx.package_dir = if for_sig {
                            "{package_dir}".to_owned()
                        } else {
                            render::package_dir_of(target)
                        };
                        for name in &target.selected_features {
                            let feature = target
                                .features
                                .get(name)
                                .with_context(|| format!("{} 没有 feature {name}", target.id()))?;
                            for line in &feature.make {
                                commands.push(Cmd::Shell(render::expand(line, &node_ctx, reg)?));
                            }
                        }
                        Ok((work, env, commands))
                    };
                let placeholder = layout::tool_prefix(
                    &paths.tools,
                    &target.name,
                    &target.version,
                    BUILD_ID_PLACEHOLDER,
                );
                let (_, env, commands) = render(&placeholder, true)?;
                let artifacts = artifacts_expanded(&target.artifacts, target);
                let facts = compiler
                    .as_ref()
                    .ok_or_else(|| anyhow::anyhow!("缺少编译器信息，无法计算工具签名"))?;
                let sig = tool_signature(
                    target,
                    &commands,
                    &env,
                    facts,
                    &node_tools,
                    &tool_sigs,
                    opts.build,
                    &opts.build_environment_strip.with_tool(None),
                );
                let prefix = layout::tool_prefix(&paths.tools, &target.name, &target.version, &sig);
                let (work, env, commands) = render(&prefix, false)?;
                let key = target.id();
                real_prefixes.insert(key.clone(), prefix.clone());
                resolution = opts.tools.with_prefixes(&real_prefixes);
                tool_sigs.insert(key.clone(), sig.clone());
                tools.insert(
                    key,
                    PlannedTool {
                        prefix,
                        sig,
                        artifacts,
                        work,
                        commands,
                        env,
                    },
                );
            }
            Kind::Dep => {
                for variant in variant::variants_of(&requests, &target.name) {
                    let (entry, planned) = plan_dep_variant(
                        reg,
                        target,
                        variant,
                        sel,
                        features,
                        opts,
                        paths,
                        inputs,
                        &dep_builds,
                        &requests,
                        &tool_sigs,
                        dep_compiler.as_ref(),
                        &resolution,
                    )?;
                    dep_builds.insert((target.name.clone(), variant), entry);
                    deps.insert((target.name.clone(), variant), planned);
                }
            }
            _ => {}
        }
    }
    Ok(DepPlan {
        deps,
        tools,
        requests,
        resolution,
        features: features.clone(),
    })
}

/// `--type=runtime-lib` 单独构建的路径口径：没有安装树。`{tree}` 指向一个不创建的占位目录，
/// 它和产品树一样被规范化成 `{tree}`，所以同条件下 build_id 与产品构建相同。
fn lib_paths(root: &Path) -> Result<Paths> {
    let root =
        fs::canonicalize(root).with_context(|| format!("读不到项目根 {}", root.display()))?;
    let opt = layout::opt_dir(&root);
    let tree = layout::internal_dir(&root).join("lib");
    Ok(Paths {
        tree_display: tree.display().to_string(),
        tree,
        opt,
        tools: layout::tools_dir(&root),
        build_dir: root.join(layout::build_dir_name()),
        product_build: root.join(layout::build_dir_name()),
        root,
    })
}

/// `--type=runtime-lib` 单独构建的只读判定：根 dep 的闭包 + 工具，没有产品。
#[allow(clippy::too_many_arguments)]
pub fn plan_lib(
    reg: &Registry,
    order: &[&Target],
    sel: &Selection,
    features: &BTreeMap<String, Vec<String>>,
    opts: &Options<'_>,
    root_dep: &str,
    root_variant: Variant,
    deps_variant: Variant,
) -> Result<DepPlan> {
    let paths = lib_paths(opts.root)?;
    let requests = lib_variant_requests(
        reg,
        sel,
        features,
        order,
        root_dep,
        root_variant,
        deps_variant,
        opts.dep_variants,
    )?;
    plan_nodes(reg, order, sel, features, opts, &paths, None, requests)
}

/// 本次实际编译（不是复用）的 dep 条目：名字 + 变体 + 前缀。
pub struct BuiltDep {
    pub name: String,
    pub variant: DepVariant,
    pub prefix: PathBuf,
    pub build_id: String,
    pub built: bool,
}

impl DepPlan {
    /// 计划里的全部 dep 条目；`built` 表示判定时 opt 条目不完整、要编译。
    pub fn dep_entries(&self) -> Vec<BuiltDep> {
        self.deps
            .iter()
            .map(|((name, variant), dep)| BuiltDep {
                name: name.clone(),
                variant: *variant,
                prefix: dep.entry.prefix.clone(),
                build_id: dep.entry.build_id.clone(),
                built: !dep.ready,
            })
            .collect()
    }
}

/// `--type=runtime-lib` 单独构建的执行：只跑工具和 dep 步骤，写 build.json，不建安装树、不写 marker。
pub fn run_lib(order: &[&Target], opts: &Options<'_>, plan: &DepPlan) -> Result<()> {
    let paths = lib_paths(opts.root)?;
    let root = paths.root.clone();
    let host = HostEnv::from_process();
    let sccache = Sccache::from_process(None)?;
    let ccwrap_dir = crate::ccwrap::prepare(&paths.build_dir)?;
    let (wrap_cc, wrap_cxx) = (
        crate::toolchain::cc_name(None),
        crate::toolchain::cxx_name(None),
    );
    let ccwrap = crate::ccwrap::Apply {
        dir: &ccwrap_dir,
        cc: &wrap_cc,
        cxx: &wrap_cxx,
        sccache: sccache.is_some(),
        audit: ccwrap_audit(opts, &paths),
    };
    let requests = &plan.requests;
    let tool_sigs: BTreeMap<String, String> = plan
        .tools
        .iter()
        .map(|(key, tool)| (key.clone(), tool.sig.clone()))
        .collect();
    let mut steps = Vec::new();
    let mut tool_finish: BTreeMap<String, ToolFinish> = BTreeMap::new();
    let mut step_nodes: Vec<Target> = Vec::new();
    for target in order {
        let variants: Vec<DepVariant> = match target.kind {
            Kind::Dep => variant::variants_of(requests, &target.name)
                .into_iter()
                .collect(),
            Kind::Tool => vec![None],
            _ => bail!("runtime-lib 构建顺序里不应有 {}", target.id()),
        };
        for node_variant in variants {
            let node = if target.kind == Kind::Dep {
                variant::target_for_variant(target, node_variant)?
            } else {
                (*target).clone()
            };
            let step = node_step(
                &node,
                node_variant,
                plan,
                &NodeStepEnv {
                    host: &host,
                    jobserver: &opts.jobserver,
                    parallel: opts.parallel,
                    sccache: sccache.as_ref(),
                    ccwrap: Some(&ccwrap),
                    ccwrap_defaults: &opts.ccwrap,
                    goproxy: opts.goproxy,
                    root: &root,
                    tool_sigs: &tool_sigs,
                    build_dir: &paths.build_dir,
                    requested_target: &opts.target.target,
                    product_name: "",
                },
                &mut tool_finish,
            )?;
            steps.push(step);
            step_nodes.push(node);
        }
    }
    let step_targets: Vec<&Target> = step_nodes.iter().collect();
    schedule_steps(None, &plan.features, &step_targets, &mut steps);
    let handler = DepHandler {
        root: &root,
        ui: opts.ui,
        deps: &plan.deps,
        active: std::sync::Mutex::new(BTreeMap::new()),
        strip: &opts.build_environment_strip,
        tools: &tool_finish,
        active_tool: std::sync::Mutex::new(BTreeMap::new()),
    };
    phprt_build::run_with(
        &steps,
        &phprt_build::Options {
            ui: opts.ui,
            parallel: opts.parallel,
            nodes: opts.nodes,
            times: BTreeMap::new(),
            stats_dir: crate::runlog::dir().map(Path::to_path_buf),
            sample_system: !crate::buildenv::in_container(),
            jobserver: build_jobserver(opts, &paths.build_dir)?,
        },
        Some(&handler),
    )?;
    Ok(())
}

/// 节点的编译工具怎么接共享 jobserver：按它的 Build Flow 查 `[flow.<名>.jobserver]`，工具版本取
/// 本节点解析到的那个（如 meson 节点的 ninja）。
fn jobserver_use(
    rules: &crate::jobserver::Rules,
    target: &Target,
    tools: &[crate::tools::ResolvedTool],
) -> phprt_build::JobserverUse {
    rules.usage_of(
        crate::linker::flow_kind(target.kind, target.build.as_ref()),
        |name| {
            let tool = tools.iter().find(|tool| tool.name == name)?;
            if !tool.version.is_empty() {
                return Some(tool.version.clone());
            }
            // 宿主工具没写版本约束时解析结果里没有版本：这里查一次（`<名字> --version`）。
            crate::tools::probe_program(name, &["--version"]).ok()
        },
    )
}

/// 本次构建的 jobserver 形式：只在会分层并发时读宿主 make 版本（串行构建不用池）。
fn build_jobserver(opts: &Options<'_>, build_dir: &Path) -> Result<phprt_build::Jobserver> {
    if phprt_build::Tier::resolve(opts.parallel, opts.nodes).is_none() {
        return Ok(phprt_build::Jobserver::Pipe);
    }
    opts.jobserver.resolve(build_dir)
}

/// 分层并发的依赖边：给每个步骤填 `after` 和 `exclusive`（`targets[i]` 对应 `steps[i]`）。
///
/// - tool：自己 `tools` 里声明的工具节点（如 xcaddy 等 go）；
/// - dep：自己 `tools` 里声明的工具节点，和 needs 里直接的 dep 节点（同名的所有变体）；
/// - 产品：所有工具和 dep 节点（fold 组件和产品是同一节点），独占；
/// - standalone / shared 组件：所有工具节点、产品，以及自己的 dep needs 和组件依赖。
fn schedule_steps(
    sel: Option<&Selection>,
    features: &BTreeMap<String, Vec<String>>,
    targets: &[&Target],
    steps: &mut [Step],
) {
    let index_of = |kind: Kind, name: &str| -> Vec<usize> {
        targets
            .iter()
            .enumerate()
            .filter(|(_, t)| t.kind == kind && t.name == name)
            .map(|(i, _)| i)
            .collect()
    };
    let all_of = |kind: Kind| -> Vec<usize> {
        targets
            .iter()
            .enumerate()
            .filter(|(_, t)| t.kind == kind)
            .map(|(i, _)| i)
            .collect()
    };
    let (tools, deps, products) = (all_of(Kind::Tool), all_of(Kind::Dep), all_of(Kind::Product));
    for (i, target) in targets.iter().enumerate() {
        let mut after: BTreeSet<usize> = BTreeSet::new();
        match target.kind {
            // 工具也可能用别的工具构建（xcaddy 用 go）：等自己 tools 里声明的工具节点。
            Kind::Tool => {
                for tool in &target.tools {
                    after.extend(index_of(Kind::Tool, &tool.name));
                }
            }
            Kind::Dep => {
                for tool in &target.tools {
                    after.extend(index_of(Kind::Tool, &tool.name));
                }
                let enabled = features.get(&target.name).map(Vec::as_slice);
                for need in crate::behavior::effective_needs(target, None, enabled) {
                    after.extend(index_of(Kind::Dep, need.slot()));
                }
            }
            Kind::Product => {
                after.extend(tools.iter().copied());
                after.extend(deps.iter().copied());
                steps[i].exclusive = true;
            }
            Kind::Component => {
                after.extend(tools.iter().copied());
                after.extend(products.iter().copied());
                for need in crate::behavior::effective_needs(target, sel, None) {
                    after.extend(index_of(Kind::Dep, need.slot()));
                }
                for name in crate::behavior::effective_component_needs(target, sel, None) {
                    after.extend(index_of(Kind::Component, &name));
                }
            }
        }
        after.remove(&i);
        steps[i].after = after.into_iter().collect();
    }
}

/// 读上次的节点耗时；文件不存在或行写坏了就跳过，按没有记录处理。
fn read_node_times(path: &Path) -> BTreeMap<String, u64> {
    fs::read_to_string(path)
        .unwrap_or_default()
        .lines()
        .filter_map(|line| {
            let (tag, secs) = line.rsplit_once('\t')?;
            Some((tag.to_owned(), secs.parse().ok()?))
        })
        .collect()
}

/// 把本次实际构建的耗时合并进记录：没构建的节点保留上次的值。
fn write_node_times(path: &Path, mut times: BTreeMap<String, u64>, took: &BTreeMap<String, u64>) {
    if took.is_empty() {
        return;
    }
    times.extend(took.iter().map(|(tag, secs)| (tag.clone(), *secs)));
    let text: String = times
        .iter()
        .map(|(tag, secs)| format!("{tag}\t{secs}\n"))
        .collect();
    if let Some(dir) = path.parent() {
        let _ = fs::create_dir_all(dir);
    }
    let _ = fs::write(path, text);
}

/// 判定一个 dep 变体的命令、环境和构建身份。
#[allow(clippy::too_many_arguments)]
fn plan_dep_variant(
    reg: &Registry,
    target: &Target,
    variant: DepVariant,
    sel: &Selection,
    features: &BTreeMap<String, Vec<String>>,
    opts: &Options<'_>,
    paths: &Paths,
    inputs: &BTreeMap<String, String>,
    dep_builds: &BTreeMap<DepKey, DepEntry>,
    requests: &Requests,
    tool_sigs: &BTreeMap<String, String>,
    dep_compiler: Option<&crate::toolchain::Facts>,
    resolution: &crate::tools::Resolution,
) -> Result<(DepEntry, PlannedDep)> {
    let target = &variant::target_for_variant(target, variant)?;
    let is_root = opts.root_dep == Some(target.name.as_str());
    let (dep_strip, configured_lto) = if is_root {
        (&opts.product_strip, &opts.product_lto)
    } else {
        (&opts.build_environment_strip, &opts.build_environment_lto)
    };
    let dep_lto = crate::lto::Effective::for_dep(target, configured_lto);
    // 不区分变体的 dep 没有自己的变体，依赖前缀按主 unit 取。
    let preferred = variant.unwrap_or(variant::main_variant(opts.static_link));
    // 先用占位前缀和占位工作区渲染一次，规范化后得到 build.json；
    // 算出 build_id 后再换成真实前缀、带 short8 的工作区和源码根。
    let mut prefix = layout::opt_prefix(
        &paths.opt,
        target.build_key(),
        &target.version,
        BUILD_ID_PLACEHOLDER,
    );
    let provisional_workspace = paths.root.join(layout::dep_workspace(
        target,
        BUILD_ID_PLACEHOLDER,
        &paths.opt,
    ));
    let provisional_work = provisional_workspace.join("src");
    let closure = link_closure(reg, sel, features, target)?;
    let link_prefixes: Vec<PathBuf> = closure
        .iter()
        .filter_map(|name| {
            let actual = variant::resolve(requests, name, Some(preferred))?;
            dep_builds.get(&(name.clone(), actual))
        })
        .map(|entry| entry.prefix.clone())
        .collect();
    // 链接了 static 依赖（如 runtime-lib 的 deps-variant:static 把闭包编成 .a、根库是
    // .so）时，`.a` 的传递依赖只在 Requires.private / Libs.private 里，要 pkg-config
    // --static 才拿得到；否则 libtiff.a 缺 lzma / zstd 符号。只看实际链接的变体。
    // 自己是 static 的节点不加：它不做最终链接，加了只会改动所有 --static 构建的 build_id。
    // meson、CMake FindPkgConfig、autoconf PKG_CHECK_MODULES 都按空格拆开 PKG_CONFIG。
    // 只算「选成 static」的依赖（recipe 两种都声明，本次请求了 static）：只声明 static 的依赖
    // （如 jbigkit、libxcrypt）一直按原样链接，不因为它改动 shared 节点的 build_id。
    let links_static = variant != Some(Variant::Static)
        && closure.iter().any(|name| {
            variant::resolve(requests, name, Some(preferred)) == Some(Some(Variant::Static))
                && reg
                    .get(&format!("dep:{name}"))
                    .is_some_and(|dep| variant::declared(dep).len() > 1)
        });
    let tool_prefixes = resolution.prefixes(&target.id());
    let linker_usage = match opts.linker {
        Some(resolved) => crate::linker::target_usage(
            resolved,
            target.kind,
            target.build.as_ref(),
            crate::linker::cmake_version(resolution.tools_of(&target.id())),
        )?,
        None => None,
    };
    // 构建期 rpath 最前面是这个 dep 自己的 `<prefix>/lib` / `lib64`：同包的库互相
    // 依赖（如 libgio -> libglib、libssl -> libcrypto），单独 ldd 时也要解析到自己
    // 的前缀，不能落到系统同名库。前缀随 build_id 变化，所以环境按前缀各算一次：
    // 占位前缀算出的环境进 build.json（规范化成 `{prefix}`），真实前缀的环境用于执行。
    let dep_env = |prefix: &Path| -> Result<(BuildEnv, String)> {
        let mut env = build_env(&paths.tree_display, &link_prefixes, &tool_prefixes);
        env.prepend_rpath_prefix(prefix);
        let build_rpath_flags = rpath_link_flags(&env.rpath_dirs);
        if let Some(selected) = opts.toolchain {
            append_env(&mut env, "CFLAGS", &selected.cflags);
            append_env(&mut env, "CXXFLAGS", &selected.cxxflags);
        }
        append_compiler_env(&mut env, opts.compiler);
        append_lto_env(&mut env, &dep_lto);
        if links_static {
            env.insert("PKG_CONFIG".to_owned(), "pkg-config --static".to_owned());
        }
        // 静态库可能被链进共享库或 PIE，统一按 PIC 编译。
        if let Some(variant) = variant {
            add_static_pic(&mut env, variant);
        }
        if let Some(usage) = &linker_usage {
            crate::linker::append_env(&mut env, usage)?;
        }
        Ok((env, build_rpath_flags))
    };
    let (env, build_rpath_flags) = dep_env(&prefix)?;
    // 产品输入（如 FrankenPHP 的 php_path）只给产品和组件；依赖的
    // 编译与产品无关，PATH 里也不该出现产品指定的目录。
    let node_ctx = ctx(
        &paths.tree_display,
        &opts.target.target,
        &paths.root,
        &provisional_work,
        &prefix,
        inputs,
        &ctx_deps(dep_builds, requests, Some(preferred)),
        &paths.opt,
    );

    let (provisional_commands, _) = dep_build_commands(
        reg,
        target,
        features,
        &node_ctx,
        linker_usage.as_ref(),
        opts.compiler,
        &build_rpath_flags,
    )?;
    let artifacts = artifacts_expanded(&target.dep_artifacts(), target);
    let provisional_artifacts: Vec<PathBuf> =
        artifacts.iter().map(|item| prefix.join(item)).collect();
    let norm = dep_normalizer(
        &prefix,
        dep_builds,
        &paths.tree,
        &provisional_work,
        &paths.root,
        &paths.opt,
    );
    let record = dep_record(
        target,
        &provisional_commands,
        &env,
        &provisional_artifacts,
        &closure,
        reg,
        dep_builds,
        Some(preferred),
        resolution.tools_of(&target.id()),
        tool_sigs,
        opts.build,
        dep_compiler,
        &norm,
        dep_strip,
        &dep_lto,
    )?;
    let build_id = sig_hash(&record);
    prefix = layout::opt_prefix(&paths.opt, target.build_key(), &target.version, &build_id);
    let workspace = paths
        .root
        .join(layout::dep_workspace(target, &build_id, &paths.opt));
    let work = workspace.join("src");
    let artifacts_abs: Vec<PathBuf> = artifacts.iter().map(|item| prefix.join(item)).collect();
    let entry = DepEntry {
        package: target.build_key().to_owned(),
        version: target.version.clone(),
        prefix: prefix.clone(),
        build_id: build_id.clone(),
        record,
    };
    let ready = opt_entry_ready(&entry, &artifacts_abs);
    let (env, build_rpath_flags) = dep_env(&prefix)?;
    let (commands, labels) = if ready {
        (Vec::new(), Vec::new())
    } else {
        let real_ctx = ctx(
            &paths.tree_display,
            &opts.target.target,
            &paths.root,
            &work,
            &prefix,
            inputs,
            &ctx_deps(dep_builds, requests, Some(preferred)),
            &paths.opt,
        );
        let (commands, labels) = dep_build_commands(
            reg,
            target,
            features,
            &real_ctx,
            linker_usage.as_ref(),
            opts.compiler,
            &build_rpath_flags,
        )?;
        (commands, labels)
    };
    let log = step_log(
        &paths.build_dir,
        &opts.target.target,
        "",
        target,
        Some(layout::short_build_id(&build_id)),
    );
    let cache = layout::downloads_dir(&paths.root);
    let archive = layout::archive_path(&cache, target.cache_key(), &target.url)
        .ok_or_else(|| anyhow::anyhow!("无法从 URL 得到缓存文件名: {}", target.url))?;
    let unpack_display = layout::display_path(&paths.root, &work);
    let source = Source {
        label: layout::label(Kind::Dep).to_owned(),
        name: target.name.clone(),
        version: target.version.clone(),
        url: target.url.clone(),
        sha256: target.sha256.clone(),
        archive,
        unpack: work.clone(),
        unpack_display,
        rebuild_fresh: target.rebuild_fresh(),
    };
    Ok((
        entry.clone(),
        PlannedDep {
            entry,
            ready,
            artifacts,
            target: target.clone(),
            source,
            workspace,
            work,
            log,
            labels,
            commands,
            env: env.into_vars(),
            static_strip: dep_lto.static_strip(),
            strip: dep_strip.clone(),
        },
    ))
}

/// 一个节点日志的位置；工具、依赖和源码节点共用一套命名。
///
/// 把安装后步骤的说明追加到节点构建日志末尾；没有说明时不动日志。
fn append_log_lines(log: &Path, lines: &[String]) -> Result<()> {
    if lines.is_empty() {
        return Ok(());
    }
    use std::io::Write;
    let mut file = fs::OpenOptions::new()
        .create(true)
        .append(true)
        .open(log)
        .with_context(|| format!("写不了构建日志 {}", log.display()))?;
    for line in lines {
        writeln!(file, "{line}")?;
    }
    Ok(())
}

/// 依赖日志额外带 `short8`：`dep-<name>-<version>[-variant]-<short8>.log`。
/// 开了 `--log-batch` 时写进批次目录（`runlog::dir`），否则在 `<build-dir>/logs/`；
/// 文件名规则相同。
fn step_log(
    build_dir: &Path,
    requested_target: &str,
    product_name: &str,
    target: &Target,
    short_id: Option<&str>,
) -> PathBuf {
    let base_name = if target.kind == Kind::Product && requested_target != product_name {
        requested_target
    } else {
        &target.name
    };
    let mut name = if base_name == target.version {
        base_name.to_owned()
    } else {
        format!("{base_name}-{}", target.version)
    };
    if target.kind == Kind::Component && requested_target != product_name {
        name.push_str(&format!("-{requested_target}"));
    }
    let variant = target
        .variant
        .map(|v| format!("-{}", v.as_str()))
        .unwrap_or_default();
    let short = short_id.map(|id| format!("-{id}")).unwrap_or_default();
    let file = format!("{}-{name}{variant}{short}.log", target.kind.as_str());
    match crate::runlog::dir() {
        Some(dir) => dir.join(file),
        None => build_dir.join("logs").join(file),
    }
}

/// 把产物模式（可含一个 `*`）展开成实际文件，相对安装树。
/// 一个都没匹配到就保留模式本身，让“缺少产物”的检查能把它报出来。
/// 构建进度行：依赖槽与实际 Provider 包不同时，把包名放在括号里。
/// 步骤里的依赖键：`名字@变体`，用来定位 opt 条目；不区分变体时后缀为空。
fn dep_key(name: &str, variant: DepVariant) -> String {
    format!(
        "{name}@{}",
        variant.map(|variant| variant.as_str()).unwrap_or_default()
    )
}

fn parse_dep_key(key: &str) -> Option<(String, DepVariant)> {
    let (name, variant) = key.rsplit_once('@')?;
    if variant.is_empty() {
        return Some((name.to_owned(), None));
    }
    Some((name.to_owned(), Some(Variant::parse(variant)?)))
}

fn step_tag(target: &Target) -> String {
    let suffix = target
        .variant
        .map(|v| format!(" ({v})"))
        .unwrap_or_default();
    if target.kind == Kind::Dep && !target.package.is_empty() && target.package != target.name {
        format!(
            "[{}] {} ({}) {}{suffix}",
            layout::label(target.kind),
            target.name,
            target.package,
            target.version
        )
    } else {
        format!(
            "[{}] {} {}{suffix}",
            layout::label(target.kind),
            target.name,
            target.version
        )
    }
}

fn concrete_artifacts(tree: &Path, patterns: &[String]) -> Vec<String> {
    let mut out = Vec::new();
    for pattern in patterns {
        let parts: Vec<&str> = pattern.split('/').collect();
        let mut found = Vec::new();
        walk_glob(tree, &parts, &mut found);
        if found.is_empty() {
            out.push(pattern.clone());
            continue;
        }
        for path in found {
            if let Ok(relative) = path.strip_prefix(tree) {
                out.push(relative.display().to_string());
            }
        }
    }
    out.sort();
    out.dedup();
    out
}

/// 每个组件在这棵树里留下的产物和 ini。删组件、核对 ini 有没有被改都靠它。
fn component_facts(
    reg: &Registry,
    product: &Target,
    sel: &Selection,
    tree: &Path,
    standalone: &BTreeMap<String, Vec<String>>,
) -> Result<Vec<marker::ComponentFacts>> {
    let mut out = Vec::new();
    for name in &product.components {
        let component = reg.component(name)?;
        let mode = sel.mode_of(component);
        let def = reg.product_mode(component, &mode)?;
        let artifacts = match def.strategy_kind()? {
            // fold 组件的产物算在产品产物里；组件显式声明 artifacts 时按组件
            // 声明收集，避免多个组件共用 `modules/*.so` 通配符时互相覆盖记录。
            Strategy::Fold => {
                if component.artifacts.is_empty() {
                    artifacts_expanded(&def.artifacts, component)
                } else {
                    artifacts_expanded(&component.artifacts, component)
                }
            }
            Strategy::Standalone => standalone.get(name).cloned().unwrap_or_else(|| {
                if component.artifacts.is_empty() {
                    artifacts_expanded(&def.artifacts, component)
                } else {
                    artifacts_expanded(&component.artifacts, component)
                }
            }),
        };
        let ini = product
            .profile
            .register
            .get(&mode)
            .and_then(|register| product.profile.register_dir(register))
            .filter(|_| !component.ini.is_empty())
            .map(|dir| format!("{dir}/{}", component.ini))
            .filter(|relative| tree.join(relative).is_file())
            .unwrap_or_default();
        let ini_hash = if ini.is_empty() {
            String::new()
        } else {
            marker::file_digest(&tree.join(&ini))?
        };
        out.push(marker::ComponentFacts {
            name: name.clone(),
            mode,
            ini,
            ini_hash,
            artifacts: concrete_artifacts(tree, &artifacts),
        });
    }
    Ok(out)
}

/// `{dep:名字}` 展开成哪个前缀：静态链接时优先用本次构建的视图。
/// 一个节点可用的 `{dep:名字}` 前缀：取该节点请求的变体，
/// dep 只声明另一种时退回它唯一的能力。
fn ctx_deps(
    deps: &BTreeMap<DepKey, DepEntry>,
    requests: &Requests,
    preferred: DepVariant,
) -> BTreeMap<String, String> {
    deps.iter()
        .filter_map(|((name, variant), entry)| {
            let actual = variant::resolve(requests, name, preferred)?;
            (*variant == actual).then(|| (name.clone(), entry.prefix.display().to_string()))
        })
        .collect()
}

#[allow(clippy::too_many_arguments)]
fn ctx<'a>(
    tree: &'a str,
    target_name: &str,
    root: &Path,
    build: &Path,
    prefix: &Path,
    inputs: &BTreeMap<String, String>,
    deps: &BTreeMap<String, String>,
    opt: &Path,
) -> Ctx<'a> {
    Ctx {
        tree,
        target: target_name.to_owned(),
        build: build.display().to_string(),
        build_root: root.join(layout::build_dir_name()).display().to_string(),
        prefix: prefix.display().to_string(),
        deps: deps.clone(),
        deps_dir: opt.display().to_string(),
        inputs: inputs.clone(),
        package_dir: String::new(),
    }
}

/// fold 的外部组件在产品的 configure 之前先跑自己的 prepare。
///
/// fold 组件不单独建节点，源码目录就是解压目录；prepare 命令用该目录作为
/// `{build}`，`{tree}` / `{prefix}` 仍指向产品。bundled 组件和产品共用源码树，
/// 不在产品构建前改源码。
///
/// 产品 profile 声明了 `bundled_path` 时，外部 fold 组件要放进产品源码树的
/// 对应位置（如 PHP 的 `ext/{name}`），产品的 configure 才能像内置扩展一样发现
/// 它。共享构建留下的 phpize 产物（Makefile / config.status / .lo / .libs）会让
/// 产品 make 误以为目标已是最新，所以先 `make distclean`，再跑 prepare，最后
/// 复制到产品源码树（不在外部组件目录里写产品构建产物）。
#[allow(clippy::too_many_arguments)]
fn folded_prepare_commands(
    reg: &Registry,
    requested_target: &str,
    product: &Target,
    sel: &Selection,
    root: &Path,
    tree: &str,
    prefix: &Path,
    deps: &BTreeMap<String, String>,
    opt: &Path,
) -> Result<Vec<Cmd>> {
    let mut commands = Vec::new();
    let abs_root = if root.is_absolute() {
        root.to_path_buf()
    } else {
        std::env::current_dir()
            .context("取当前目录失败，无法生成 fold 外部组件的源码链接")?
            .join(root)
    };
    for name in &product.components {
        let component = reg.component(name)?;
        let mode = sel.mode_of(component);
        if reg.product_mode(component, &mode)?.strategy_kind()? != Strategy::Fold {
            continue;
        }
        if component.source == "bundled" {
            continue;
        }
        let abs_source = abs_root.join(layout::build_dir_of(
            requested_target,
            product,
            component,
            opt,
        ));
        let source_display = abs_source.display().to_string();
        let into_tree =
            !product.profile.bundled_path.is_empty() || !component.source_path.is_empty();
        if into_tree {
            // external fold 组件可用 source_path 覆盖复制到产品源码树的位置；
            // 没有覆盖时沿用产品 profile 的 bundled_path（如 PHP 的 ext/{name}）。
            let dest = if component.source_path.is_empty() {
                product
                    .profile
                    .bundled_path
                    .replace("{name}", &component.name)
            } else {
                component.source_path.clone()
            };
            let parent = Path::new(&dest)
                .parent()
                .filter(|p| !p.as_os_str().is_empty())
                .map(|p| p.display().to_string());
            // 清掉上一次 shared 构建留下的 phpize 产物，避免产品 make 把目标当成已生成。
            commands.push(Cmd::Shell(format!(
                "cd {} && if [ -f Makefile ] && [ -f config.status ]; then make distclean; fi",
                shell_quote(&source_display)
            )));
            // 产品源码树里的目标位置只在准备完成后复制；已有真实目录时拒绝覆盖。
            let prepare_and_copy = |commands: &mut Vec<Cmd>, prepare: &[String]| -> Result<()> {
                for line in prepare {
                    let ctx = Ctx {
                        tree,
                        target: requested_target.to_owned(),
                        build: source_display.clone(),
                        build_root: root.join(layout::build_dir_name()).display().to_string(),
                        prefix: prefix.display().to_string(),
                        deps: deps.clone(),
                        deps_dir: opt.display().to_string(),
                        inputs: product.inputs.clone(),
                        package_dir: String::new(),
                    };
                    let line = render::expand(line, &ctx, reg)?;
                    commands.push(Cmd::Shell(format!(
                        "cd {} && {}",
                        shell_quote(&source_display),
                        line
                    )));
                }
                let quoted_dest = shell_quote(&dest);
                let mut cmd = String::new();
                if let Some(parent) = &parent {
                    cmd.push_str(&format!("mkdir -p {} && ", shell_quote(parent)));
                }
                cmd.push_str(&format!(
                    "if [ -L {quoted_dest} ]; then rm -f {quoted_dest}; elif [ -f {quoted_dest}/.phprt-fold-external ]; then rm -rf {quoted_dest}; elif [ -e {quoted_dest} ]; then echo {} >&2; exit 1; fi; cp -a {} {quoted_dest} && touch {quoted_dest}/.phprt-fold-external .phprt-fold-external",
                    shell_quote(&format!(
                        "phprt: 产品源码里已有 {dest}，无法放入外部组件 {}",
                        component.name
                    )),
                    shell_quote(&source_display)
                ));
                commands.push(Cmd::Shell(cmd));
                Ok(())
            };
            prepare_and_copy(&mut commands, &component.prepare)?;
        } else if !component.prepare.is_empty() {
            let ctx = Ctx {
                tree,
                target: requested_target.to_owned(),
                build: source_display.clone(),
                build_root: root.join(layout::build_dir_name()).display().to_string(),
                prefix: prefix.display().to_string(),
                deps: deps.clone(),
                deps_dir: opt.display().to_string(),
                inputs: product.inputs.clone(),
                package_dir: String::new(),
            };
            for line in &component.prepare {
                let line = render::expand(line, &ctx, reg)?;
                commands.push(Cmd::Shell(format!(
                    "cd {} && {}",
                    shell_quote(&source_display),
                    line
                )));
            }
        }
    }
    Ok(commands)
}

fn shell_quote(value: &str) -> String {
    render::shell_quote(value)
}

/// standalone 组件的命令序列：先组件自己的 prepare，再 profile mode 的 steps。
/// 顺序即声明顺序，写进构建签名。
fn component_commands(
    target: &Target,
    def: &crate::recipe::ProfileMode,
    flags: &[String],
    node_ctx: &Ctx<'_>,
    reg: &Registry,
) -> Result<Vec<Cmd>> {
    let mut commands = Vec::new();
    for line in &target.prepare {
        commands.push(Cmd::Shell(render::expand(line, node_ctx, reg)?));
    }
    for template in &def.steps {
        let line = template
            .replace("{name}", &target.name)
            .replace("{product}", node_ctx.tree)
            .replace("{flags}", &flags.join(" "))
            .replace("{build}", &node_ctx.build)
            .replace("{prefix}", &node_ctx.prefix);
        commands.push(Cmd::Shell(render::expand(&line, node_ctx, reg)?));
    }
    Ok(commands)
}

/// 把 FlowPlan 拆成 Executor 的命令列表。
fn flow_commands(plan: crate::flow::FlowPlan) -> Vec<Cmd> {
    let mut commands = plan.prepare;
    if let Some(configure) = plan.configure {
        commands.push(configure);
    }
    commands.extend(plan.commands);
    commands
}

/// 非 dep 节点签名变化时，删除旧源码/构建工作目录并重新准备：
/// 有源码包的重新解压，bundled 组件让 Executor 从产品源码重新拷贝，无源码包的建空目录。
fn reset_stale_workdirs(
    steps: &[Step],
    sources: &[Source],
    mut extract: impl FnMut(&Source) -> Result<()>,
) -> Result<()> {
    let dep_label = layout::label(Kind::Dep);
    let by_unpack: BTreeMap<&Path, &Source> = sources
        .iter()
        .filter(|source| source.label != dep_label)
        .map(|source| (source.unpack.as_path(), source))
        .collect();
    for step in steps
        .iter()
        .filter(|step| step.dep.is_none() && step.reuse.is_none())
    {
        let sig_path = step.cwd.join(".phprt-sig");
        let old = match fs::read_to_string(&sig_path) {
            Ok(text) => text,
            Err(err) if err.kind() == std::io::ErrorKind::NotFound => continue,
            Err(err) => {
                return Err(err).with_context(|| format!("读不到 {}", sig_path.display()));
            }
        };
        if old.trim() == sig_hash(&step.sig) {
            continue;
        }
        eprintln!("{} 签名变化，重新准备工作目录", step.tag);
        if let Some(source) = by_unpack.get(step.cwd.as_path()) {
            extract(source).with_context(|| format!("重新解压 {} 失败", source.name))?;
            continue;
        }
        remove_workdir(&step.cwd)?;
        if step.copy_from.is_none() {
            fs::create_dir_all(&step.cwd)
                .with_context(|| format!("建不了构建目录 {}", step.cwd.display()))?;
        }
    }
    Ok(())
}

/// 删掉工作目录；不存在视为成功。
fn remove_workdir(path: &Path) -> Result<()> {
    match fs::symlink_metadata(path) {
        Err(err) if err.kind() == std::io::ErrorKind::NotFound => Ok(()),
        Err(err) => Err(err).with_context(|| format!("读不到 {}", path.display())),
        Ok(meta) if meta.is_dir() => {
            fs::remove_dir_all(path).with_context(|| format!("删不掉 {}", path.display()))
        }
        Ok(_) => fs::remove_file(path).with_context(|| format!("删不掉 {}", path.display())),
    }
}

fn artifacts_expanded(patterns: &[String], target: &Target) -> Vec<String> {
    patterns
        .iter()
        .map(|pattern| pattern.replace("{name}", &target.name))
        .collect()
}

/// 签名输入：除节点身份外的全部构建输入，打包传递避免参数表过长。
struct SigInputs<'a> {
    strategy: Option<Strategy>,
    variant: DepVariant,
    commands: &'a [Cmd],
    env: &'a BTreeMap<String, String>,
    artifacts: &'a [PathBuf],
    copy_from: Option<&'a str>,
    dep_sigs: &'a BTreeMap<DepKey, String>,
    deps: &'a BTreeSet<String>,
    /// 本节点的 PHP 组件依赖名；它们的构建签名也要进本节点签名。
    component_deps: &'a BTreeSet<String>,
    tools: &'a [crate::tools::ResolvedTool],
    tool_sigs: &'a BTreeMap<String, String>,
    build: &'a str,
}

/// 一次构建的完整输入：身份、源码、命令、环境、产物、源码拷贝内容、
/// 依赖闭包里每个 dep 的版本和构建签名。
/// 依赖只按实际闭包计入，不把整个 Registry 的 recipe 塞进签名。
fn signature(reg: &Registry, target: &Target, inputs: &SigInputs<'_>) -> Result<String> {
    let SigInputs {
        strategy,
        variant,
        commands,
        env,
        artifacts,
        copy_from,
        dep_sigs,
        deps,
        component_deps,
        tools,
        tool_sigs,
        build,
    } = inputs;
    let mut out = String::new();
    out.push_str(&format!("id={}\n", target.id()));
    out.push_str(&format!("version={}\n", target.version));
    out.push_str(&format!("url={}\n", target.url));
    out.push_str(&format!("sha256={}\n", target.sha256));
    if !target.package.is_empty() && target.package != target.name {
        out.push_str(&format!("package={}\n", target.package));
    }
    if *build != "host" {
        out.push_str(&format!("build={build}\n"));
    }
    for tool in *tools {
        match tool.provider {
            crate::tools::Provider::Host => {
                out.push_str(&format!(
                    "tool={} {} provider=host\n",
                    tool.name, tool.version
                ));
            }
            crate::tools::Provider::Store => {
                let sig = tool_sigs.get(&tool.id()).map(String::as_str).unwrap_or("");
                out.push_str(&format!(
                    "tool={} provider=store:{} sig={}\n",
                    tool.name, tool.version, sig
                ));
            }
        }
    }
    out.push_str(&format!(
        "strategy={}\n",
        strategy.map(|s| s.as_str()).unwrap_or("")
    ));
    out.push_str(&format!(
        "variant={}\n",
        variant.map(|variant| variant.as_str()).unwrap_or_default()
    ));
    for cmd in *commands {
        match cmd {
            Cmd::Program { program, args } => {
                out.push_str(&format!("program={program}\n"));
                for arg in args {
                    out.push_str(&format!("arg={arg}\n"));
                }
            }
            Cmd::Shell(line) => out.push_str(&format!("shell={line}\n")),
        }
    }
    for (key, value) in *env {
        out.push_str(&format!("env={key}={value}\n"));
    }
    for artifact in *artifacts {
        out.push_str(&format!("artifact={}\n", artifact.display()));
    }
    if let Some(hash) = *copy_from {
        out.push_str(&format!("copy-from={hash}\n"));
    }
    for name in *deps {
        let dep = reg
            .get(&format!("dep:{name}"))
            .with_context(|| format!("签名里找不到依赖 {name}"))?;
        out.push_str(&format!("dep={} {}\n", name, dep.version));
        let sig = dep_sigs
            .get(&(name.clone(), *variant))
            .or_else(|| dep_sigs.get(&(name.clone(), Some(Variant::Shared))))
            .or_else(|| dep_sigs.get(&(name.clone(), Some(Variant::Static))));
        if let Some(sig) = sig {
            out.push_str(&format!("dep-sig={sig}\n"));
        }
    }
    for name in *component_deps {
        let component = reg.component(name)?;
        out.push_str(&format!("component={} {}\n", name, component.version));
        let sig = dep_sigs
            .get(&(name.clone(), None))
            .or_else(|| dep_sigs.get(&(name.clone(), Some(Variant::Shared))))
            .or_else(|| dep_sigs.get(&(name.clone(), Some(Variant::Static))));
        if let Some(sig) = sig {
            out.push_str(&format!("component-sig={sig}\n"));
        }
    }
    Ok(out)
}

/// 工具节点的签名：只算和工具产物有关的输入。
///
/// 不进签名：PATH、PKG_CONFIG_PATH、MAKEFLAGS、
/// CMAKE_BUILD_PARALLEL_LEVEL，以及执行时才追加的宿主 CFLAGS / CPPFLAGS / LDFLAGS。
/// 编译器版本进签名：工具目录跨产品共享，换编译器要重编。
#[allow(clippy::too_many_arguments)]
fn tool_signature(
    target: &Target,
    commands: &[Cmd],
    env: &BTreeMap<String, String>,
    compiler: &crate::toolchain::Facts,
    tools: &[crate::tools::ResolvedTool],
    tool_sigs: &BTreeMap<String, String>,
    build: &str,
    build_environment_strip: &crate::strip::StripConfig,
) -> String {
    let mut out = String::new();
    out.push_str(&format!("id={}\n", target.id()));
    out.push_str(&format!("version={}\n", target.version));
    out.push_str(&format!("url={}\n", target.url));
    out.push_str(&format!("sha256={}\n", target.sha256));
    if build != "host" {
        out.push_str(&format!("build={build}\n"));
    }
    out.push_str("build_environment_");
    out.push_str(&build_environment_strip.identity_text());
    // 预编译包和宿主编译器无关：不看编译器，也没有 configure / make 的环境。
    if !target.prebuilt {
        out.push_str(&format!(
            "compiler={} {} triple={}\n",
            compiler.cc, compiler.gcc, compiler.triple
        ));
    }
    for cmd in commands {
        match cmd {
            Cmd::Program { program, args } => {
                out.push_str(&format!("command={program}\n"));
                for arg in args {
                    out.push_str(&format!("arg={arg}\n"));
                }
            }
            Cmd::Shell(line) => out.push_str(&format!("command={line}\n")),
        }
    }
    // tool feature 引用的 Package 目录文件（如补丁）：按相对 Package 目录的路径记内容，
    // 改补丁就重建；命令里的绝对路径已经换成 `{package_dir}`，换仓库位置不变。
    let package_dir = render::package_dir_of(target);
    for name in &target.selected_features {
        if let Some(feature) = target.features.get(name) {
            for line in &feature.make {
                out.push_str(&package_file_digests(line, &package_dir));
            }
        }
    }
    // 白名单：只放编译相关和 Go 工具链参数；库路径和宿主值不进工具签名。
    for (key, value) in env {
        if ["CFLAGS", "CXXFLAGS", "CPPFLAGS", "LDFLAGS"].contains(&key.as_str())
            || key.starts_with("GO")
        {
            out.push_str(&format!("env={key}={value}\n"));
        }
    }
    for tool in tools {
        match tool.provider {
            crate::tools::Provider::Host => {
                out.push_str(&format!("tool-dep={} {} host\n", tool.name, tool.version));
            }
            crate::tools::Provider::Store => {
                let sig = tool_sigs.get(&tool.id()).map(String::as_str).unwrap_or("");
                out.push_str(&format!(
                    "tool-dep={} {} sig={sig}\n",
                    tool.name, tool.version
                ));
            }
        }
    }
    sig_hash(&out)
}

/// 命令模板里 `{package_dir}/<相对路径>` 引用的文件：记「相对路径 + sha256」。
fn package_file_digests(line: &str, package_dir: &str) -> String {
    use sha2::Digest;
    let mut out = String::new();
    for word in line.split_whitespace() {
        let Some(rel) = word.strip_prefix("{package_dir}/") else {
            continue;
        };
        let rel = rel.trim_end_matches([';', ')', '"', '\'']);
        let digest = fs::read(Path::new(package_dir).join(rel))
            .map(|bytes| {
                sha2::Sha256::digest(&bytes)
                    .iter()
                    .map(|b| format!("{b:02x}"))
                    .collect::<String>()
            })
            .unwrap_or_else(|_| "missing".to_owned());
        out.push_str(&format!("package-file={rel} sha256={digest}\n"));
    }
    out
}

fn append_env(env: &mut BTreeMap<String, String>, key: &str, extra: &str) {
    let extra = extra.trim();
    if extra.is_empty() {
        return;
    }
    let base = env.get(key).cloned().unwrap_or_default();
    let base = base.trim_end();
    let value = if base.is_empty() {
        extra.to_owned()
    } else {
        format!("{base} {extra}")
    };
    env.insert(key.to_owned(), value);
}

/// 把显式选中的编译器族注入构建环境：CC / CXX 与该族 binutils 组的 AR / RANLIB / NM。
/// LTO 的归档工具在之后由 `append_lto_env` 覆盖 AR / RANLIB。
fn append_compiler_env(
    env: &mut BTreeMap<String, String>,
    compiler: Option<&crate::compiler::Selected>,
) {
    let Some(selected) = compiler else {
        return;
    };
    for (key, value) in [
        ("CC", &selected.cc),
        ("CXX", &selected.cxx),
        ("AR", &selected.ar),
        ("RANLIB", &selected.ranlib),
        ("NM", &selected.nm),
    ] {
        if !value.is_empty() {
            env.insert(key.to_owned(), value.clone());
        }
    }
}

/// CMake 的编译器选择通过 `CMAKE_*_COMPILER` 变量传入，不依赖环境里的 CC / CXX。
/// binutils 不传 `CMAKE_AR` 等：它们要求绝对路径，而 CMake 按编译器 ID 自己找同族工具
/// （Clang 优先 `llvm-ar` / `llvm-ranlib` / `llvm-nm`）。
fn apply_compiler_to_plan(
    plan: &mut crate::flow::FlowPlan,
    compiler: Option<&crate::compiler::Selected>,
) {
    let Some(selected) = compiler else {
        return;
    };
    let Some(Cmd::Program { program, args }) = &mut plan.configure else {
        return;
    };
    if program != "cmake" {
        return;
    }
    for (prefix, value) in [
        ("-DCMAKE_C_COMPILER=", &selected.cc),
        ("-DCMAKE_CXX_COMPILER=", &selected.cxx),
    ] {
        if !value.is_empty() && !args.iter().any(|arg| arg.starts_with(prefix)) {
            args.push(format!("{prefix}{value}"));
        }
    }
}

/// 把 LTO 配方注入目标节点的环境：编译参数、链接参数和归档工具。
///
/// `lto = "self"` 时 recipe 自己配置上游 LTO，phprt 不注入任何统一参数或 AR/RANLIB。
fn append_lto_env(env: &mut BTreeMap<String, String>, lto: &crate::lto::Effective) {
    if !lto.enabled || lto.self_managed {
        return;
    }
    let compile = lto.compile_flags().join(" ");
    if !compile.is_empty() {
        append_env(env, "CFLAGS", &compile);
        append_env(env, "CXXFLAGS", &compile);
    }
    let link = lto.link_flags().join(" ");
    if !link.is_empty() {
        append_env(env, "LDFLAGS", &link);
    }
    if let Some(recipe) = &lto.recipe {
        env.insert("AR".to_owned(), recipe.archive_tool.clone());
        if !recipe.ranlib_tool.is_empty() {
            env.insert("RANLIB".to_owned(), recipe.ranlib_tool.clone());
        }
    }
}

/// 静态库要能链进共享库，编译时必须带 `-fPIC`。
///
/// `static` / `static+shared` 的 dep 统一加上，纯静态可执行文件也能正常使用
/// PIC 代码；shared-only 的 dep 继续交给各自的构建系统处理。
fn add_static_pic(env: &mut BTreeMap<String, String>, variant: Variant) {
    if variant != Variant::Static {
        return;
    }
    append_env(env, "CFLAGS", "-fPIC");
    append_env(env, "CXXFLAGS", "-fPIC");
}

/// 注入子进程的工具前缀统一换成绝对路径：子进程的工作目录是解压目录，
/// 按相对 `--root`（默认 `.`）算出的 `./build/tools/...` 在那里找不到。
fn absolute_tool_prefix(prefix: &Path) -> PathBuf {
    if prefix.is_absolute() {
        return prefix.to_path_buf();
    }
    std::path::absolute(prefix).unwrap_or_else(|_| prefix.to_path_buf())
}

/// 工具节点的构建环境：不带产品树、不带库路径；只把自己依赖的 built 工具
/// 的 bin 前置，宿主 PATH 由 `add_host_env` 在执行时兜底。
fn tool_build_env(tools: &[PathBuf]) -> BTreeMap<String, String> {
    let mut env = BTreeMap::new();
    let path: Vec<String> = tools
        .iter()
        .map(|tool| absolute_tool_prefix(tool).join("bin").display().to_string())
        .collect();
    env.insert("PATH".to_owned(), path.join(":"));
    env.insert("CFLAGS".to_owned(), "-O2".to_owned());
    env.insert("CXXFLAGS".to_owned(), "-O2".to_owned());
    env
}

/// copy_from 源码目录的内容指纹：相对路径 + 内容 hash，软链记目标。
/// 目录按路径排序，结果与遍历顺序无关。
fn source_sig(dir: &Path) -> Result<String> {
    let mut entries: BTreeMap<String, String> = BTreeMap::new();
    walk_source(dir, dir, &mut entries)?;
    let mut text = String::new();
    for (rel, digest) in &entries {
        text.push_str(&format!("{rel} {digest}\n"));
    }
    Ok(sig_hash(&text))
}

fn walk_source(base: &Path, dir: &Path, out: &mut BTreeMap<String, String>) -> Result<()> {
    for entry in fs::read_dir(dir)? {
        let entry = entry?;
        let rel = entry.path().strip_prefix(base)?.display().to_string();
        let meta = fs::symlink_metadata(entry.path())?;
        if meta.file_type().is_symlink() {
            out.insert(
                rel,
                format!("link:{}", fs::read_link(entry.path())?.display()),
            );
        } else if meta.is_dir() {
            walk_source(base, &entry.path(), out)?;
        } else {
            out.insert(
                rel,
                sig_hash(&String::from_utf8_lossy(&fs::read(entry.path())?)),
            );
        }
    }
    Ok(())
}

fn sig_hash(text: &str) -> String {
    use sha2::Digest;
    let digest = sha2::Sha256::digest(text.as_bytes());
    digest.iter().map(|b| format!("{b:02x}")).collect()
}

/// 目录名里的 build_id 占位：先用它渲染一次，hash 出来后再换成真值。
const BUILD_ID_PLACEHOLDER: &str = layout::BUILD_ID_PLACEHOLDER;

/// 一个依赖条目：安装前缀和构建身份。
#[derive(Clone)]
struct DepEntry {
    /// 具体包名（`build_key()`），目录名 `<包名>-<版本>-<8 位 build_id>` 用它。
    package: String,
    version: String,
    /// 真实安装前缀：头文件、`.so`、`.a` 都在这里。
    prefix: PathBuf,
    /// `build.json` 内容的 sha256。
    build_id: String,
    /// 规范化的构建记录，原样写进 `build.json`。
    record: String,
}

/// 路径规范化：把随产品 / 机器变化的绝对路径换成占位符。
///
/// 按路径长度从长到短替换，长路径先换，短路径（如项目根）才不会把
/// 长路径（如产品树）先吃掉。
struct Normalizer {
    pairs: Vec<(String, String)>,
}

impl Normalizer {
    fn new(pairs: Vec<(String, String)>) -> Self {
        let mut pairs: Vec<(String, String)> = pairs
            .into_iter()
            .filter(|(from, _)| !from.is_empty())
            .collect();
        pairs.sort_by_key(|pair| std::cmp::Reverse(pair.0.len()));
        Self { pairs }
    }

    fn apply(&self, text: &str) -> String {
        let mut out = text.to_owned();
        for (from, to) in &self.pairs {
            out = out.replace(from.as_str(), to);
        }
        out
    }
}

/// dep 前缀、产品树、源码目录、项目根都换成占位符，build_id 才与物理位置无关。
fn dep_normalizer(
    prefix: &Path,
    deps: &BTreeMap<DepKey, DepEntry>,
    tree: &Path,
    work: &Path,
    root: &Path,
    opt: &Path,
) -> Normalizer {
    let mut pairs = vec![(prefix.display().to_string(), "{prefix}".to_owned())];
    for ((name, variant), entry) in deps {
        let variant = variant.map(|variant| variant.as_str()).unwrap_or_default();
        pairs.push((
            entry.prefix.display().to_string(),
            format!("{{dep:{name}@{variant}}}"),
        ));
    }
    pairs.push((opt.display().to_string(), "{opt}".to_owned()));
    pairs.push((tree.display().to_string(), "{tree}".to_owned()));
    pairs.push((work.display().to_string(), "{build}".to_owned()));
    pairs.push((root.display().to_string(), "{root}".to_owned()));
    Normalizer::new(pairs)
}

/// 渲染 dep 的构建命令；`prefix` 决定 `{prefix}` 展开成什么。
fn dep_build_commands(
    reg: &Registry,
    target: &Target,
    features: &BTreeMap<String, Vec<String>>,
    ctx: &Ctx<'_>,
    usage: Option<&crate::linker::Usage>,
    compiler: Option<&crate::compiler::Selected>,
    build_rpath_flags: &str,
) -> Result<(Vec<Cmd>, Vec<String>)> {
    let extra = render::dep_configure(reg, target, features.get(&target.name), ctx)?;
    let flow = target
        .build
        .as_ref()
        .ok_or_else(|| anyhow::anyhow!("dep:{} 缺少 build", target.name))?;
    let mut plan = match target.variant {
        Some(variant) => crate::flow::explain_variant(flow, variant, &extra, ctx, reg)?.plan,
        // 不区分变体：按 recipe 原样构建，没有变体开关，也没有库形态要清理。
        None => crate::flow::explain(flow, &extra, ctx, reg)?,
    };
    let has_configure = plan.configure.is_some();
    let prepare_count = plan.prepare.len();
    apply_compiler_to_plan(&mut plan, compiler);
    if let Some(usage) = usage {
        crate::linker::apply_to_plan(usage, &mut plan)?;
    }
    if matches!(target.build, Some(crate::flow::BuildFlow::Cmake(_))) {
        append_cmake_linker_flags(&mut plan, build_rpath_flags)?;
    }
    render::append_dep_feature_make(reg, target, features.get(&target.name), ctx, &mut plan)?;
    let mut commands = flow_commands(plan);
    let mut labels = Vec::with_capacity(commands.len() + 1);
    for (index, cmd) in commands.iter().enumerate() {
        if index < prepare_count {
            labels.push("prepare".to_owned());
        } else if index == prepare_count && has_configure {
            labels.push("configure".to_owned());
        } else {
            labels.push(dep_cmd_label(cmd));
        }
    }
    // 一个前缀只保留本变体的库形态。有些上游 Makefile（如 bzip2）无论开关都会
    // 同时装 .a / .so；这里在安装后清掉不属于本变体的那份，保证 -l 选择唯一。
    if let Some(variant) = target.variant {
        commands.push(variant_lib_cleanup(&ctx.prefix, variant));
        labels.push("cleanup".to_owned());
    }
    Ok((commands, labels))
}

/// 依赖命令的步骤标签：按命令内容给语义名，无法区分时取首词。
fn dep_cmd_label(cmd: &Cmd) -> String {
    match cmd {
        Cmd::Program { program, .. } => Path::new(program)
            .file_name()
            .and_then(|name| name.to_str())
            .unwrap_or(program)
            .to_owned(),
        Cmd::Shell(line) => {
            let mut words = line.split_whitespace();
            let first = words.next().unwrap_or("sh");
            match first {
                "make" => {
                    if words.any(|word| word == "install" || word.starts_with("install")) {
                        "install".to_owned()
                    } else {
                        "build".to_owned()
                    }
                }
                // meson compile 调 ninja 编译：和 cmake --build 一样按编译步骤（进编译闸门）。
                "meson" => match words.next() {
                    Some("compile") => "build".to_owned(),
                    Some("install") => "install".to_owned(),
                    _ => "meson".to_owned(),
                },
                "cmake" => {
                    if line.contains("--build") {
                        "build".to_owned()
                    } else if line.contains("--install") {
                        "install".to_owned()
                    } else {
                        "cmake".to_owned()
                    }
                }
                other => other.to_owned(),
            }
        }
    }
}

fn variant_lib_cleanup(prefix: &str, variant: Variant) -> Cmd {
    let lib = render::shell_quote(&format!("{prefix}/lib"));
    let lib64 = render::shell_quote(&format!("{prefix}/lib64"));
    let pattern = match variant {
        Variant::Static => "-name '*.so' -o -name '*.so.*'",
        Variant::Shared => "-name '*.a'",
    };
    Cmd::Shell(format!(
        "find {lib} {lib64} -maxdepth 1 \\( {pattern} \\) -delete 2>/dev/null || true"
    ))
}

/// dep 的构建记录（build.json）：身份 + 工具 + 命令 + 环境 + 产物 + 依赖 build_id。
///
/// 取代原来那条纯文本签名；build_id 就是这份内容的 sha256，复用前提是
/// 重新读到的内容一字不差。
#[allow(clippy::too_many_arguments)]
fn dep_record(
    target: &Target,
    commands: &[Cmd],
    env: &BTreeMap<String, String>,
    artifacts: &[PathBuf],
    deps: &BTreeSet<String>,
    reg: &Registry,
    dep_builds: &BTreeMap<DepKey, DepEntry>,
    preferred: DepVariant,
    tools: &[crate::tools::ResolvedTool],
    tool_sigs: &BTreeMap<String, String>,
    build: &str,
    compiler: Option<&crate::toolchain::Facts>,
    norm: &Normalizer,
    strip: &crate::strip::StripConfig,
    lto: &crate::lto::Effective,
) -> Result<String> {
    let commands: Vec<String> = commands
        .iter()
        .map(|cmd| norm.apply(&cmd.display()))
        .collect();
    let env: BTreeMap<String, String> = env
        .iter()
        .map(|(key, value)| (key.clone(), norm.apply(value)))
        .collect();
    let artifacts: Vec<String> = artifacts
        .iter()
        .map(|path| norm.apply(&path.display().to_string()))
        .collect();

    let mut tool_items = Vec::new();
    for tool in tools {
        let mut item = serde_json::json!({
            "name": tool.name,
            "version": tool.version,
            "provider": tool.provider.as_str(),
        });
        if tool.provider == crate::tools::Provider::Store
            && let Some(sig) = tool_sigs.get(&tool.id())
        {
            item["sig"] = serde_json::Value::String(sig.clone());
        }
        tool_items.push(item);
    }
    tool_items.sort_by_key(|item| {
        (
            item["name"].as_str().unwrap_or_default().to_owned(),
            item["version"].as_str().unwrap_or_default().to_owned(),
        )
    });

    let current = target.variant;
    let variant_label = current.map(|variant| variant.as_str()).unwrap_or_default();
    let mut dep_items = serde_json::Map::new();
    for name in deps.iter().filter(|name| *name != &target.name) {
        let entry = dep_builds
            .get(&(name.clone(), current))
            .or_else(|| dep_builds.get(&(name.clone(), preferred)))
            .or_else(|| {
                dep_builds
                    .get(&(name.clone(), Some(Variant::Shared)))
                    .or_else(|| dep_builds.get(&(name.clone(), Some(Variant::Static))))
            })
            .with_context(|| format!("构建记录里找不到依赖 {name}@{variant_label} 的 build_id"))?;
        let dep = reg
            .get(&format!("dep:{name}"))
            .with_context(|| format!("构建记录里找不到依赖 {name} 的版本"))?;
        dep_items.insert(
            name.clone(),
            serde_json::json!({
                "version": dep.version,
                "build_id": entry.build_id,
            }),
        );
    }

    let strip_json = if strip.enabled {
        serde_json::json!({
            "enabled": true,
            "tool": strip.tool,
            "executable_args": strip.params().executable_args.split_whitespace().collect::<Vec<_>>().join(" "),
            "shared_library_args": strip.params().shared_library_args.split_whitespace().collect::<Vec<_>>().join(" "),
            "static_library_args": strip.params().static_library_args.split_whitespace().collect::<Vec<_>>().join(" "),
        })
    } else {
        serde_json::json!({ "enabled": false })
    };
    let record = serde_json::json!({
        "name": target.name,
        "package": target.build_key(),
        "version": target.version,
        "version_line": target.line,
        "url": target.url,
        "sha256": target.sha256,
        "build": build,
        "variant": variant_label,
        "compiler": compiler
            .map(|facts| format!("{} {} triple={}", facts.cc, facts.gcc, facts.triple))
            .unwrap_or_default(),
        "tools": tool_items,
        "commands": commands,
        "env": env,
        "artifacts": artifacts,
        "deps": dep_items,
        "strip": strip_json,
        "lto": lto.record_json(),
    });
    Ok(serde_json::to_string_pretty(&record)?)
}

/// opt 条目是否可直接复用：记录一致、build_id 自洽、产物齐全。
fn opt_entry_ready(entry: &DepEntry, artifacts: &[PathBuf]) -> bool {
    let Ok(existing) = fs::read_to_string(entry.prefix.join("build.json")) else {
        return false;
    };
    existing == entry.record
        && sig_hash(&existing) == entry.build_id
        && artifacts.iter().all(|path| path_exists(path))
}

/// 短目录名冲突保护：目标目录里已有**另一份完整记录**时不能直接重建覆盖。
///
/// 8 位短名在同一个包的所有构建之间碰撞概率极低；半成品或损坏的 `build.json`
/// 仍按可重建处理，只有合法 JSON 且 sha256 不是本次 `build_id` 才报错。
fn ensure_short_id_free(entry: &DepEntry) -> Result<()> {
    let path = entry.prefix.join("build.json");
    let Ok(existing) = fs::read_to_string(&path) else {
        return Ok(());
    };
    if serde_json::from_str::<serde_json::Value>(&existing).is_err()
        || sig_hash(&existing) == entry.build_id
    {
        return Ok(());
    }
    bail!(
        "opt 目录名冲突：{} 已属于另一个 build_id（8 位短名相同）；\
         手动移走该目录后再重试",
        entry.prefix.display()
    )
}

/// 产物存在性检查；模式里允许一个 `*`。
fn path_exists(path: &Path) -> bool {
    let text = path.to_string_lossy();
    if !text.contains('*') {
        return path.exists();
    }
    let parts: Vec<&str> = text.split('/').collect();
    let mut found = Vec::new();
    if text.starts_with('/') {
        walk_glob(Path::new("/"), &parts[1..], &mut found);
    } else {
        walk_glob(Path::new("."), &parts, &mut found);
    }
    !found.is_empty()
}

/// 本次实际构建的 Tool 前缀：执行 Build Environment Strip，成功后才写 `.phprt-installed`。
/// 调用方持有工具锁；复用的工具不调用。
/// 工具节点按宿主工具链构建，Strip 始终用 GNU 分组，不跟随显式选择的编译器族。
fn finish_tool(prefix: &Path, sig: &str, strip: &crate::strip::StripConfig) -> Result<()> {
    let strip = &strip.with_tool(None);
    let marker_path = prefix.join(".phprt-installed");
    match fs::remove_file(&marker_path) {
        Ok(()) => {}
        Err(err) if err.kind() == std::io::ErrorKind::NotFound => {}
        Err(err) => {
            return Err(err)
                .with_context(|| format!("删除旧工具标记 {} 失败", marker_path.display()));
        }
    }
    crate::strip::run(prefix, strip)?;
    fs::write(&marker_path, format!("{sig}\n"))
        .with_context(|| format!("写不到 {}", marker_path.display()))
}

/// 把一个依赖条目的 build.json 写进它的前缀；内容一致时不重写。
fn write_dep_record(entry: &DepEntry) -> Result<()> {
    let path = entry.prefix.join("build.json");
    let same = fs::read_to_string(&path)
        .map(|existing| existing == entry.record)
        .unwrap_or(false);
    if same {
        return Ok(());
    }
    fs::create_dir_all(&entry.prefix)
        .with_context(|| format!("建不了 {}", entry.prefix.display()))?;
    fs::write(&path, &entry.record).with_context(|| format!("写不到 {}", path.display()))
}

/// 当前正在执行的依赖：持有 dep 锁和内存里的会话。
struct ActiveDep {
    key: DepKey,
    _lock: fs::File,
    session_path: PathBuf,
    session: session::Session,
}

/// 依赖步骤的执行钩子：在 dep 锁内复核 opt、恢复工作区/会话、记录步骤并提交。
/// 扫描安装前缀里的 ELF，删除 RPATH / RUNPATH 中指向不存在目录的绝对路径项。
/// 只对 meson 节点调用（keep_rpath 补丁让 meson install 不改写 rpath）。
fn clean_missing_rpaths(prefix: &Path) -> Result<Vec<String>> {
    fn walk(base: &Path, dir: &Path, out: &mut Vec<String>) -> Result<()> {
        let mut entries = Vec::new();
        for entry in fs::read_dir(dir).with_context(|| format!("读不了 {}", dir.display()))? {
            entries.push(entry?);
        }
        entries.sort_by_key(|entry| entry.file_name());
        for entry in entries {
            let path = entry.path();
            let meta = fs::symlink_metadata(&path)
                .with_context(|| format!("读不了 {}", path.display()))?;
            if meta.file_type().is_symlink() {
                continue;
            }
            if meta.is_dir() {
                walk(base, &path, out)?;
            } else if crate::elf::is_elf(&path) && crate::elf::clean_missing_rpath(&path)? {
                let rel = path.strip_prefix(base).unwrap_or(&path);
                out.push(rel.display().to_string());
            }
        }
        Ok(())
    }
    let mut out = Vec::new();
    walk(prefix, prefix, &mut out)?;
    Ok(out)
}

struct DepHandler<'a> {
    root: &'a Path,
    ui: Mode,
    deps: &'a BTreeMap<DepKey, PlannedDep>,
    /// 正在构建的 dep，按步骤 tag（分层并发时同时有多个）。
    active: std::sync::Mutex<BTreeMap<String, ActiveDep>>,
    strip: &'a crate::strip::StripConfig,
    /// 工具步骤 tag -> 收尾信息。
    tools: &'a BTreeMap<String, ToolFinish>,
    /// 正在构建的工具持有的锁；完成或失败时释放。
    active_tool: std::sync::Mutex<BTreeMap<String, fs::File>>,
}

/// 一个工具前缀的收尾：锁、签名、产物。
///
/// 工具前缀是多个产品、多个项目共用的已发布产物：只在本次实际构建时 Strip 和写
/// `.phprt-installed`，并且在工具锁内做；复用时不改动任何文件（运行中的可执行文件
/// 被改写会报 ETXTBSY）。
struct ToolFinish {
    prefix: PathBuf,
    sig: String,
    artifacts: Vec<PathBuf>,
    lock: PathBuf,
}

impl ToolFinish {
    fn installed(&self) -> bool {
        let marker = fs::read_to_string(self.prefix.join(".phprt-installed")).unwrap_or_default();
        marker.trim() == self.sig
            && !self.artifacts.is_empty()
            && self.artifacts.iter().all(|path| path.exists())
    }
}

impl Handler for DepHandler<'_> {
    fn prepare(&self, step: &Step) -> Result<Action> {
        if let Some(tool) = self.tools.get(&step.tag) {
            let lock = crate::filelock::lock(&tool.lock)?;
            // 等锁期间另一个进程可能已经建好：在锁内复核，建好就复用，不再碰文件。
            if tool.installed() {
                drop(lock);
                return Ok(Action::Reuse("已复用".to_owned()));
            }
            self.active_tool
                .lock()
                .unwrap()
                .insert(step.tag.clone(), lock);
            return Ok(Action::Run { start: 0 });
        }
        let Some(key_text) = &step.dep else {
            return Ok(Action::Run { start: 0 });
        };
        let (name, variant) = parse_dep_key(key_text)
            .ok_or_else(|| anyhow::anyhow!("构建步骤里的依赖键不合法：{key_text}"))?;
        let key = (name, variant);
        let planned = self
            .deps
            .get(&key)
            .with_context(|| format!("构建计划里缺少依赖 {key_text}"))?;
        let entry = &planned.entry;
        let lock_path =
            layout::dep_lock_path(self.root, &entry.package, &entry.version, &entry.build_id);
        let lock = crate::filelock::lock(&lock_path)?;
        let artifacts_abs: Vec<PathBuf> = planned
            .artifacts
            .iter()
            .map(|item| entry.prefix.join(item))
            .collect();
        // 等待 dep 锁期间另一个进程可能已经建好；在锁内复核后再决定复用。
        if opt_entry_ready(entry, &artifacts_abs) {
            drop(lock);
            return Ok(Action::Reuse("已复用".to_owned()));
        }
        if planned.ready {
            bail!(
                "依赖 {} 的 opt 条目在计划后被删除；重新运行刚才的命令会重新下载源码",
                entry.package
            );
        }
        ensure_short_id_free(entry)?;
        // 只清理本 build_id 尚未提交的 opt 前缀残留，不碰源码和构建目录。
        if entry.prefix.exists() {
            fs::remove_dir_all(&entry.prefix)
                .with_context(|| format!("删不掉 {}", entry.prefix.display()))?;
        }
        let session_path = planned.workspace.join(session::FILE_NAME);
        let log_text = planned.log.display().to_string();
        // 声明了 rebuild = "fresh" 的依赖需要构建时整目录重建，不做增量恢复。
        if planned.source.rebuild_fresh && planned.workspace.exists() {
            fs::remove_dir_all(&planned.workspace)
                .with_context(|| format!("删不掉 {}", planned.workspace.display()))?;
        }
        let (session, need_extract, start) = if !planned.workspace.exists() {
            let session = session::Session::initial(
                &entry.build_id,
                &log_text,
                &planned.labels,
                &entry.record,
            )?;
            fs::create_dir_all(&planned.workspace)
                .with_context(|| format!("建不了 {}", planned.workspace.display()))?;
            session::write(&session_path, &session)?;
            (session, true, 0usize)
        } else {
            match session::read(&session_path) {
                Ok(mut session) => {
                    if session.build_id != entry.build_id {
                        bail!(
                            "依赖工作区 {} 的 build-session 属于另一个 build_id（{}），不能复用",
                            planned.workspace.display(),
                            session.build_id
                        );
                    }
                    if !session.steps_match(&planned.labels) {
                        // 会话结构和本次步骤对不上，按损坏处理：重新准备工作区。
                        fs::remove_dir_all(&planned.workspace)
                            .with_context(|| format!("删不掉 {}", planned.workspace.display()))?;
                        let fresh = session::Session::initial(
                            &entry.build_id,
                            &log_text,
                            &planned.labels,
                            &entry.record,
                        )?;
                        fs::create_dir_all(&planned.workspace)
                            .with_context(|| format!("建不了 {}", planned.workspace.display()))?;
                        session::write(&session_path, &fresh)?;
                        (fresh, true, 0usize)
                    } else if session.extract != session::SUCCESS
                        || !source_root_ready(&planned.work)
                    {
                        session.status = session::BUILDING.to_owned();
                        session.phase = "extract".to_owned();
                        session.extract = session::PENDING.to_owned();
                        session.reset_steps();
                        session::write(&session_path, &session)?;
                        (session, true, 0usize)
                    } else {
                        let configure_ok = planned.labels.first().map(String::as_str)
                            == Some("configure")
                            && session
                                .steps
                                .first()
                                .map(|item| item.status.as_str())
                                .is_some_and(|status| {
                                    status == session::SUCCESS || status == session::SKIPPED
                                })
                            && planned.commands.first().is_some_and(|cmd| {
                                configure_state_valid(
                                    &planned.target,
                                    &planned.work,
                                    cmd,
                                    &planned.entry.prefix,
                                )
                            });
                        let start = if configure_ok { 1 } else { 0 };
                        session.status = session::BUILDING.to_owned();
                        session.phase = planned.labels.get(start).cloned().unwrap_or_default();
                        for (index, item) in session.steps.iter_mut().enumerate() {
                            item.status = if index < start {
                                session::SKIPPED.to_owned()
                            } else {
                                session::PENDING.to_owned()
                            };
                        }
                        session::write(&session_path, &session)?;
                        (session, false, start)
                    }
                }
                Err(_) => {
                    // session 缺失或损坏：无法确认工作区状态，删除后重新准备源码。
                    if planned.workspace.exists() {
                        fs::remove_dir_all(&planned.workspace)
                            .with_context(|| format!("删不掉 {}", planned.workspace.display()))?;
                    }
                    let fresh = session::Session::initial(
                        &entry.build_id,
                        &log_text,
                        &planned.labels,
                        &entry.record,
                    )?;
                    fs::create_dir_all(&planned.workspace)
                        .with_context(|| format!("建不了 {}", planned.workspace.display()))?;
                    session::write(&session_path, &fresh)?;
                    (fresh, true, 0usize)
                }
            }
        };
        self.active.lock().unwrap().insert(
            step.tag.clone(),
            ActiveDep {
                key: key.clone(),
                _lock: lock,
                session_path: session_path.clone(),
                session,
            },
        );
        if need_extract {
            let result =
                phprt_extract::extract_with_session(&planned.source, Some(&session_path), self.ui);
            if let Ok(reloaded) = session::read(&session_path)
                && let Some(active) = self.active.lock().unwrap().get_mut(&step.tag)
            {
                active.session = reloaded;
            }
            if let Err(err) = result {
                if let Some(active) = self.active.lock().unwrap().get_mut(&step.tag) {
                    active.session.status = session::FAILED.to_owned();
                    active.session.extract = session::FAILED.to_owned();
                }
                return Err(err);
            }
        }
        Ok(Action::Run { start })
    }

    fn command_start(&self, step: &Step, index: usize, label: &str) -> Result<()> {
        if step.dep.is_none() {
            return Ok(());
        }
        let mut slot = self.active.lock().unwrap();
        let Some(active) = slot.get_mut(&step.tag) else {
            return Ok(());
        };
        if let Some(item) = active.session.steps.get_mut(index) {
            item.status = session::BUILDING.to_owned();
        }
        active.session.phase = label.to_owned();
        active.session.status = session::BUILDING.to_owned();
        session::write(&active.session_path, &active.session)
    }

    fn command_done(&self, step: &Step, index: usize, _label: &str) -> Result<()> {
        if step.dep.is_none() {
            return Ok(());
        }
        let mut slot = self.active.lock().unwrap();
        let Some(active) = slot.get_mut(&step.tag) else {
            return Ok(());
        };
        if let Some(item) = active.session.steps.get_mut(index) {
            item.status = session::SUCCESS.to_owned();
        }
        session::write(&active.session_path, &active.session)
    }

    fn command_failed(&self, step: &Step, index: usize, _label: &str) -> Result<()> {
        if step.dep.is_none() {
            return Ok(());
        }
        let mut slot = self.active.lock().unwrap();
        let Some(active) = slot.get_mut(&step.tag) else {
            return Ok(());
        };
        if let Some(item) = active.session.steps.get_mut(index) {
            item.status = session::FAILED.to_owned();
        }
        active.session.status = session::FAILED.to_owned();
        session::write(&active.session_path, &active.session)
    }

    fn log_header(&self, step: &Step) -> Option<String> {
        step.dep.as_ref()?;
        let slot = self.active.lock().unwrap();
        let build_id = slot
            .get(&step.tag)
            .map(|active| active.session.build_id.as_str())
            .unwrap_or("");
        let now = chrono::Local::now().format("%Y-%m-%d %H:%M:%S");
        Some(format!(
            "===== {now} | {} | build_id={build_id} | status={} =====",
            step.tag,
            session::BUILDING
        ))
    }

    fn complete(&self, step: &Step, reused: bool) -> Result<()> {
        if let Some(tool) = self.tools.get(&step.tag) {
            let lock = self.active_tool.lock().unwrap().remove(&step.tag);
            if !reused {
                finish_tool(&tool.prefix, &tool.sig, self.strip)?;
            }
            drop(lock);
            return Ok(());
        }
        if step.dep.is_none() {
            return Ok(());
        }
        let active = self.active.lock().unwrap().remove(&step.tag);
        let Some(mut active) = active else {
            return Ok(());
        };
        if !reused {
            let planned = self
                .deps
                .get(&active.key)
                .with_context(|| format!("构建计划里缺少依赖 {}", step.tag))?;
            let finish = (|| -> Result<()> {
                let notes = crate::strip::run_with(
                    &planned.entry.prefix,
                    &planned.strip,
                    planned.static_strip,
                )?;
                append_log_lines(&planned.log, &notes)?;
                // meson install 被 keep_rpath 补丁关掉了 rpath 改写，安装后清理指向不存在
                // 绝对目录的 RPATH 项（保留 $ORIGIN 等相对项和存在的路径）。
                if matches!(planned.target.build, Some(crate::flow::BuildFlow::Meson(_))) {
                    let cleaned = clean_missing_rpaths(&planned.entry.prefix)?;
                    if !cleaned.is_empty() {
                        append_log_lines(
                            &planned.log,
                            &[format!(
                                "清理 RPATH 中不存在的绝对路径: {}",
                                cleaned.join(", ")
                            )],
                        )?;
                    }
                }
                write_dep_record(&planned.entry)?;
                Ok(())
            })();
            if let Err(err) = finish {
                active.session.status = session::FAILED.to_owned();
                let _ = session::write(&active.session_path, &active.session);
                return Err(err);
            }
            active.session.status = session::SUCCESS.to_owned();
            session::write(&active.session_path, &active.session)?;
        }
        Ok(())
    }

    fn fail(&self, step: &Step) -> Result<()> {
        self.active_tool.lock().unwrap().remove(&step.tag);
        if step.dep.is_none() {
            return Ok(());
        }
        let active = self.active.lock().unwrap().remove(&step.tag);
        if let Some(mut active) = active {
            active.session.status = session::FAILED.to_owned();
            let _ = session::write(&active.session_path, &active.session);
        }
        Ok(())
    }
}

/// 源码根存在且至少有一个条目。
fn source_root_ready(work: &Path) -> bool {
    let Ok(meta) = fs::symlink_metadata(work) else {
        return false;
    };
    if !meta.is_dir() {
        return false;
    }
    fs::read_dir(work)
        .map(|mut entries| entries.next().is_some())
        .unwrap_or(false)
}

/// 验证 configure 的生成结果是否还在且属于当前安装前缀：autoconf 看 Makefile，
/// CMake 看 CMakeCache.txt。不同项目根共享构建目录时不能复用旧前缀的 configure。
fn configure_state_valid(target: &Target, work: &Path, cmd: &Cmd, prefix: &Path) -> bool {
    let prefix = prefix.display().to_string();
    let mentions_prefix = |path: &Path| {
        fs::read_to_string(path)
            .map(|text| text.contains(&prefix))
            .unwrap_or(false)
    };
    match target.build.as_ref() {
        Some(crate::flow::BuildFlow::Autoconf(_)) => {
            let makefile = work.join("Makefile");
            makefile.is_file() && mentions_prefix(&makefile)
        }
        Some(crate::flow::BuildFlow::Cmake(_)) => {
            let Cmd::Program { program, args } = cmd else {
                return false;
            };
            if Path::new(program)
                .file_name()
                .and_then(|name| name.to_str())
                != Some("cmake")
            {
                return false;
            }
            let mut dir: Option<PathBuf> = None;
            let mut iter = args.iter();
            while let Some(arg) = iter.next() {
                if arg == "-B" {
                    dir = iter.next().map(PathBuf::from);
                } else if let Some(rest) = arg.strip_prefix("-B") {
                    dir = Some(PathBuf::from(rest));
                }
                if dir.is_some() {
                    break;
                }
            }
            dir.is_some_and(|dir| {
                let cache = dir.join("CMakeCache.txt");
                cache.is_file() && mentions_prefix(&cache)
            })
        }
        _ => false,
    }
}

/// 依赖记录文件 `.phprt-deps.json`：记录本树链接的条目，只写不读，不进 state / scheme。
fn write_dep_relations(tree: &Path, deps: &BTreeMap<DepKey, DepEntry>) -> Result<()> {
    let mut out: BTreeMap<&str, serde_json::Map<String, serde_json::Value>> = BTreeMap::new();
    for ((name, variant), entry) in deps {
        out.entry(name.as_str()).or_default().insert(
            variant
                .map(|variant| variant.as_str())
                .unwrap_or_default()
                .to_owned(),
            serde_json::json!({
                "package": entry.package,
                "version": entry.version,
                "build_id": entry.build_id,
            }),
        );
    }
    let path = tree.join(".phprt-deps.json");
    fs::write(&path, serde_json::to_string_pretty(&out)? + "\n")
        .with_context(|| format!("写不到 {}", path.display()))?;
    Ok(())
}

/// 工具节点的工作目录：预编译 / 无源码包的在安装前缀里，其余在共享的工具源码目录。
fn tool_work_dir(root: &Path, target: &Target, prefix: &Path) -> PathBuf {
    if target.prebuilt || target.url.is_empty() {
        prefix.to_path_buf()
    } else {
        root.join(layout::tool_build_dir(target))
    }
}

fn work_dir(
    root: &Path,
    requested_target: &str,
    target: &Target,
    product: &Target,
    strategy: Option<Strategy>,
    mode: Option<&str>,
) -> PathBuf {
    let _ = mode;
    let opt = layout::opt_dir(root);
    match (target.kind, target.source.as_str(), strategy) {
        (Kind::Component, "bundled", Some(Strategy::Standalone)) => root.join(
            layout::component_build_dir(requested_target, product, &target.name),
        ),
        _ => root.join(layout::build_dir_of(
            requested_target,
            product,
            target,
            &opt,
        )),
    }
}

pub(crate) fn link_closure(
    reg: &Registry,
    sel: &Selection,
    features: &BTreeMap<String, Vec<String>>,
    target: &Target,
) -> Result<BTreeSet<String>> {
    let mut out = BTreeSet::new();
    match target.kind {
        Kind::Dep => walk_dep(reg, features, &target.name, &mut out),
        Kind::Tool => {}
        Kind::Component => {
            walk_component_link(reg, sel, features, target, &mut out, &mut BTreeSet::new())?;
        }
        Kind::Product => {
            for need in crate::behavior::effective_needs(target, Some(sel), None) {
                walk_dep(reg, features, need.slot(), &mut out);
            }
            for name in &target.components {
                let component = reg.component(name)?;
                let mode = sel.mode_of(component);
                if reg.product_mode(component, &mode)?.strategy_kind()? != Strategy::Fold {
                    continue;
                }
                walk_component_link(
                    reg,
                    sel,
                    features,
                    component,
                    &mut out,
                    &mut BTreeSet::new(),
                )?;
            }
        }
    }
    Ok(out)
}

/// 组件的 C 依赖闭包。
///
/// 组件自己的 dep needs 总是进入闭包；组件依赖只有以 fold 方式编进同一个
/// link unit 时才把它的 dep needs 一并带进来。standalone / shared 依赖组件
/// 有自己的产物和运行时闭包，父组件只需要加载顺序，不链接它的 C 库。
fn walk_component_link(
    reg: &Registry,
    sel: &Selection,
    features: &BTreeMap<String, Vec<String>>,
    component: &Target,
    out: &mut BTreeSet<String>,
    seen: &mut BTreeSet<String>,
) -> Result<()> {
    if !seen.insert(component.name.clone()) {
        return Ok(());
    }
    for need in crate::behavior::effective_needs(component, Some(sel), None) {
        walk_dep(reg, features, need.slot(), out);
    }
    for name in crate::behavior::effective_component_needs(component, Some(sel), None) {
        let dependency = reg.component(&name)?;
        let mode = sel.mode_of(dependency);
        if reg.product_mode(dependency, &mode)?.strategy_kind()? != Strategy::Fold {
            continue;
        }
        walk_component_link(reg, sel, features, dependency, out, seen)?;
    }
    Ok(())
}

/// 本节点直接依赖的 PHP 组件名：组件自己的组件目标；产品汇总 fold 组件的。
pub(crate) fn component_dependency_names(
    reg: &Registry,
    sel: &Selection,
    target: &Target,
) -> Result<BTreeSet<String>> {
    let mut out = BTreeSet::new();
    match target.kind {
        Kind::Component => {
            out.extend(crate::behavior::effective_component_needs(
                target,
                Some(sel),
                None,
            ));
        }
        Kind::Product => {
            for name in &target.components {
                let component = reg.component(name)?;
                let mode = sel.mode_of(component);
                if reg.product_mode(component, &mode)?.strategy_kind()? == Strategy::Fold {
                    out.extend(crate::behavior::effective_component_needs(
                        component,
                        Some(sel),
                        None,
                    ));
                }
            }
        }
        _ => {}
    }
    Ok(out)
}

fn walk_dep(
    reg: &Registry,
    features: &BTreeMap<String, Vec<String>>,
    name: &str,
    out: &mut BTreeSet<String>,
) {
    // bundled / system 由产品源码或宿主提供，不进构建闭包。
    if reg.dep_source(name) != crate::recipe::DepSource::Managed {
        return;
    }
    if !out.insert(name.to_owned()) {
        return;
    }
    let Some(dep) = reg.get(&format!("dep:{name}")) else {
        return;
    };
    let enabled = features.get(name).map(Vec::as_slice);
    for need in crate::behavior::effective_needs(dep, None, enabled) {
        walk_dep(reg, features, need.slot(), out);
    }
}

/// 把产品输入里的 bin 目录前置到 PATH（排在安装树 bin 和工具 bin 之前）。
fn prepend_input_bins(env: &mut BTreeMap<String, String>, bins: &[String]) {
    if bins.is_empty() {
        return;
    }
    let current = env.get("PATH").cloned().unwrap_or_default();
    let mut path = bins.join(":");
    if !current.is_empty() {
        path.push(':');
        path.push_str(&current);
    }
    env.insert("PATH".to_owned(), path);
}

/// 静态 dep 的 pkg-config 包装脚本目录；没有静态 dep 时返回 None。
///
/// pkg-config 默认查询不带 `--static`，静态 `.a` 的传递依赖（`Requires.private` /
/// `Libs.private`）拿不到。包装脚本按 `.pc` 文件实际所在的前缀判断，只对落在静态
/// dep 前缀里的查询追加 `--static`，其它依赖照旧。
/// 目录在生成构建步骤时就确定；脚本内容要等 opt 前缀（build_id）算完再写。
fn pkgconfig_wrapper_dir(
    root: &Path,
    product: &Target,
    requested_target: &str,
    needed: bool,
) -> Result<Option<PathBuf>> {
    if !needed {
        return Ok(None);
    }
    let dir = root
        .join(layout::product_build_root(
            requested_target,
            &product.series,
        ))
        .join("pkgconfig");
    fs::create_dir_all(&dir).with_context(|| format!("建不了 {}", dir.display()))?;
    Ok(Some(dir))
}

fn write_pkgconfig_wrapper(dir: &Path) -> Result<()> {
    let script = r#"#!/bin/sh
# 由 phprt 生成：static 节点的依赖查询补 pkg-config --static；
# shared 节点保持默认，避免把 Libs.private 里的静态库拉进 .so。
self_dir=$(CDPATH= cd -- "$(dirname -- "$0")" && pwd) || exit 1
new_path=
old_ifs=$IFS
IFS=:
for dir in $PATH; do
    [ "$dir" = "$self_dir" ] && continue
    new_path=${new_path:+$new_path:}$dir
done
IFS=$old_ifs
PATH=$new_path
export PATH

if [ "${PHPRT_PKG_STATIC:-}" = 1 ]; then
    exec pkg-config --static "$@"
fi
exec pkg-config "$@"
"#;
    let path = dir.join("pkg-config");
    fs::write(&path, script).with_context(|| format!("写不到 {}", path.display()))?;
    fs::set_permissions(&path, fs::Permissions::from_mode(0o755))
        .with_context(|| format!("改不了 {} 的权限", path.display()))?;
    Ok(())
}

/// 让产品构建环境优先使用包装脚本：PATH 前置 + 显式 `PKG_CONFIG`。
fn prepend_pkgconfig(env: &mut BTreeMap<String, String>, dir: &Path) {
    let dir = dir.display().to_string();
    let path = env.get("PATH").cloned().unwrap_or_default();
    let value = if path.is_empty() {
        dir.clone()
    } else {
        format!("{dir}:{path}")
    };
    env.insert("PATH".to_owned(), value);
    env.insert("PKG_CONFIG".to_owned(), format!("{dir}/pkg-config"));
}

/// 前缀列表 → 构建期 rpath 目录：每个前缀先 `lib` 后 `lib64`，按首次出现去重。
fn build_rpath_dirs(prefixes: &[PathBuf]) -> Vec<String> {
    let mut out: Vec<String> = Vec::new();
    for prefix in prefixes {
        for dir in [prefix.join("lib"), prefix.join("lib64")] {
            let dir = dir.display().to_string();
            if !out.contains(&dir) {
                out.push(dir);
            }
        }
    }
    out
}

/// 把产品依赖闭包的库目录并入组件的构建期 rpath。
///
/// 只影响链接期写进产物的 rpath，不把依赖的 `-I` / `-L` 混进组件自己的编译参数。
fn append_runtime_rpath(env: &mut BuildEnv, prefixes: &[PathBuf]) {
    for dir in build_rpath_dirs(prefixes) {
        if !env.rpath_dirs.contains(&dir) {
            env.rpath_dirs.push(dir);
        }
    }
    env.refresh_ldflags();
}

/// 一个节点的构建环境变量，加上生成 `LDFLAGS` 里构建期 `-rpath` 的目录列表。
///
/// rpath 目录列表不进环境变量：组件节点可以在 `build_env` 之后继续追加产品依赖闭包，
/// 再整体重新生成 `LDFLAGS` 的构建期 rpath 段（见 `append_runtime_rpath`）。
struct BuildEnv {
    vars: BTreeMap<String, String>,
    /// `LDFLAGS` 里构建期 rpath 之前的部分（`-L` 列表）。
    ld_base: String,
    rpath_dirs: Vec<String>,
}

impl BuildEnv {
    fn new(vars: BTreeMap<String, String>, ld_base: String, rpath_dirs: Vec<String>) -> Self {
        let mut env = Self {
            vars,
            ld_base,
            rpath_dirs,
        };
        env.refresh_ldflags();
        env
    }

    /// 工具节点的环境不需要构建期 rpath。
    fn from_vars(vars: BTreeMap<String, String>) -> Self {
        Self {
            vars,
            ld_base: String::new(),
            rpath_dirs: Vec::new(),
        }
    }

    fn into_vars(self) -> BTreeMap<String, String> {
        self.vars
    }

    /// 把一个前缀的 `lib` / `lib64` 放到构建期 rpath 最前面（已有的同名目录移到前面）。
    fn prepend_rpath_prefix(&mut self, prefix: &Path) {
        let own = build_rpath_dirs(&[prefix.to_path_buf()]);
        self.rpath_dirs.retain(|dir| !own.contains(dir));
        let mut dirs = own;
        dirs.append(&mut self.rpath_dirs);
        self.rpath_dirs = dirs;
        self.refresh_ldflags();
    }

    fn refresh_ldflags(&mut self) {
        let flags = rpath_link_flags(&self.rpath_dirs);
        let value = match (self.ld_base.is_empty(), flags.is_empty()) {
            (true, true) => String::new(),
            (true, false) => flags,
            (false, true) => self.ld_base.clone(),
            (false, false) => format!("{} {flags}", self.ld_base),
        };
        self.vars.insert("LDFLAGS".to_owned(), value);
    }
}

impl std::ops::Deref for BuildEnv {
    type Target = BTreeMap<String, String>;

    fn deref(&self) -> &Self::Target {
        &self.vars
    }
}

impl std::ops::DerefMut for BuildEnv {
    fn deref_mut(&mut self) -> &mut Self::Target {
        &mut self.vars
    }
}

fn build_env(tree: &str, deps: &[PathBuf], tools: &[PathBuf]) -> BuildEnv {
    let mut vars = BTreeMap::new();
    let mut cpp = String::new();
    let mut ld = String::new();
    let mut pc: Vec<String> = Vec::new();
    for dep in deps {
        cpp.push_str(&format!("-I{}/include ", dep.display()));
        ld.push_str(&format!("-L{}/lib ", dep.display()));
        pc.push(format!("{}/lib/pkgconfig", dep.display()));
        pc.push(format!("{}/share/pkgconfig", dep.display()));
    }
    let mut path: Vec<String> = vec![format!("{tree}/bin")];
    for tool in tools {
        path.push(absolute_tool_prefix(tool).join("bin").display().to_string());
    }

    vars.insert("CPPFLAGS".to_owned(), cpp.trim_end().to_owned());
    let ld_base = ld.trim_end().to_owned();
    vars.insert("LDFLAGS".to_owned(), ld_base.clone());
    vars.insert("PKG_CONFIG_PATH".to_owned(), pc.join(":"));
    vars.insert("PATH".to_owned(), path.join(":"));
    vars.insert("CFLAGS".to_owned(), "-O2".to_owned());
    vars.insert("CXXFLAGS".to_owned(), "-O2".to_owned());
    BuildEnv::new(vars, ld_base, build_rpath_dirs(deps))
}

/// 宿主环境里会被接进构建环境的部分。执行时才追加，
/// 签名只算上面 `build_env` 的确定性结果：换 shell、上 CI 不该导致全量重编。
#[derive(Default)]
struct HostEnv {
    path: Option<String>,
    cppflags: Option<String>,
    ldflags: Option<String>,
    cflags: Option<String>,
    cxxflags: Option<String>,
}

impl HostEnv {
    fn from_process() -> Self {
        fn get(key: &str) -> Option<String> {
            std::env::var(key).ok().filter(|value| !value.is_empty())
        }
        Self {
            path: std::env::var_os("PATH")
                .map(|value| value.to_string_lossy().into_owned())
                .filter(|value| !value.is_empty()),
            cppflags: get("CPPFLAGS"),
            ldflags: get("LDFLAGS"),
            cflags: get("CFLAGS"),
            cxxflags: get("CXXFLAGS"),
        }
    }
    /// 宿主 LDFLAGS；只用于执行期冲突检查。
    fn ldflags(&self) -> Option<&str> {
        self.ldflags.as_deref()
    }
}

/// 把宿主的值接到工具生成的值后面，等价于 shell 里的 `VAR=base $VAR`。
/// CFLAGS / CXXFLAGS 反过来前置：档位参数必须最后生效，不能被宿主顶掉。
/// 这里的值只用于执行，不进构建签名。
fn add_host_env(env: &mut BTreeMap<String, String>, host: &HostEnv, parallel: usize) {
    fn append(env: &mut BTreeMap<String, String>, key: &str, extra: &Option<String>) {
        let Some(extra) = extra else {
            return;
        };
        let base = env.get(key).cloned().unwrap_or_default();
        let base = base.trim_end();
        let value = if base.is_empty() {
            extra.clone()
        } else {
            format!("{base} {extra}")
        };
        env.insert(key.to_owned(), value);
    }

    fn prepend(env: &mut BTreeMap<String, String>, key: &str, extra: &Option<String>) {
        let Some(extra) = extra else {
            return;
        };
        let base = env.get(key).cloned().unwrap_or_default();
        let base = base.trim_end();
        let value = if base.is_empty() {
            extra.clone()
        } else {
            format!("{extra} {base}")
        };
        env.insert(key.to_owned(), value);
    }

    append(env, "CPPFLAGS", &host.cppflags);
    append(env, "LDFLAGS", &host.ldflags);
    prepend(env, "CFLAGS", &host.cflags);
    prepend(env, "CXXFLAGS", &host.cxxflags);
    // 并行度跟着机器和配置走：只影响这次执行，不进签名。
    // make 认 MAKEFLAGS；cmake 认 CMAKE_BUILD_PARALLEL_LEVEL（recipe 里不要再写 --parallel）。
    env.insert("MAKEFLAGS".to_owned(), format!("-j{parallel}"));
    env.insert(
        "CMAKE_BUILD_PARALLEL_LEVEL".to_owned(),
        parallel.to_string(),
    );
    if let Some(path) = &host.path {
        let base = env.get("PATH").cloned().unwrap_or_default();
        let value = if base.is_empty() {
            path.clone()
        } else {
            format!("{base}:{path}")
        };
        env.insert("PATH".to_owned(), value);
    }
}

/// sccache 包装：只在执行期把 `CC` / `CXX` 换成 `sccache gcc` / `sccache g++`。
///
/// 这是宿主本机的加速开关（`PHPRT_SCCACHE=1`），和签名、编译器探测都无关：
/// 注入发生在 `signature()` / `tool_signature()` 之后，探测始终读 profile 或进程
/// 环境里的真实编译器名。容器构建不生效：实例里的环境是整体替换的，镜像里也没有
/// sccache。
struct Sccache {
    cc: String,
    cxx: Option<String>,
}

impl Sccache {
    const TOGGLE: &'static str = "PHPRT_SCCACHE";

    fn from_process(product: Option<&Target>) -> Result<Option<Self>> {
        if std::env::var(Self::TOGGLE).as_deref() != Ok("1") {
            return Ok(None);
        }
        if crate::buildenv::in_container() {
            return Ok(None);
        }
        if !crate::tools::on_path("sccache") {
            bail!("{} 设为 1，但 PATH 里找不到 sccache", Self::TOGGLE);
        }
        let cxx = crate::toolchain::cxx_name(product);
        Ok(Some(Self {
            cc: crate::toolchain::cc_name(product),
            // C++ 编译器本来就不存在时不硬塞 CXX，避免 configure 因找不到它报错。
            cxx: crate::tools::on_path(&cxx).then_some(cxx),
        }))
    }

    /// 每个节点都接上 CC / CXX。dep / tool 节点本来没有这两个变量，补上后
    /// configure / cmake 会显式用 `gcc` / `g++`，和原来默认找到的一致。
    fn apply(&self, env: &mut BTreeMap<String, String>) {
        wrap_sccache(env, "CC", &self.cc);
        if let Some(cxx) = &self.cxx {
            wrap_sccache(env, "CXX", cxx);
        }
    }

    /// cmake 节点用 launcher，不把 sccache 塞进 CC / CXX。
    ///
    /// CMake 会把 `CC="sccache gcc"` 拆成“编译器 sccache + 参数 gcc”，普通的
    /// C / C++ 编译还能过，但 bundled 子项目自己的 configure 和 ASM 规则会拿
    /// 到未拆开的 `sccache`，执行 `sccache -D...` 失败。launcher 只作用于 cmake
    /// 生成的编译命令，子项目 configure 仍能看到真实的 gcc。
    fn apply_launcher(&self, commands: &mut [Cmd]) {
        let Some(Cmd::Program { program, args }) = commands.first_mut() else {
            return;
        };
        if program != "cmake" {
            return;
        }
        args.push("-DCMAKE_C_COMPILER_LAUNCHER=sccache".to_owned());
        args.push("-DCMAKE_CXX_COMPILER_LAUNCHER=sccache".to_owned());
    }
}

fn wrap_sccache(env: &mut BTreeMap<String, String>, key: &str, fallback: &str) {
    let current = env
        .get(key)
        .map(|value| value.trim())
        .filter(|value| !value.is_empty());
    let name = current.unwrap_or(fallback);
    if is_sccache(name) {
        return;
    }
    env.insert(key.to_owned(), format!("sccache {name}"));
}

/// 已经包过 sccache（例如用户 profile 里写了）就不再套一层。
fn is_sccache(value: &str) -> bool {
    let program = value.split_whitespace().next().unwrap_or_default();
    Path::new(program)
        .file_name()
        .is_some_and(|name| name == "sccache")
}

/// 产品 profile 声明的环境变量；引用了不在本次构建里的工具时跳过。
/// 同一个变量只注入 `tools` 里包含对应工具 dep 的节点，
/// 例如 PHP profile 的 `{tool:autoconf}` 不会进 nginx 或 dep 节点。
fn profile_env(
    product: &Target,
    node: &Target,
    ctx: &Ctx<'_>,
    tools: &[crate::tools::ResolvedTool],
    gocache: crate::config::GoCache,
) -> Result<BTreeMap<String, String>> {
    let mut out = BTreeMap::new();
    // profile.tools 也是这个节点的工具要求，`{tool:NAME}` 要认它们。
    let allowed: Vec<&crate::recipe::ToolSpec> = product
        .profile
        .tools
        .iter()
        .chain(node.tools.iter())
        .collect();
    for (key, value) in &product.profile.env {
        let Some(expanded) = expand_tool(value, ctx, tools, &allowed, gocache)? else {
            continue;
        };
        out.insert(key.clone(), expanded);
    }
    Ok(out)
}

/// 工具自己的构建环境；只在构建这个工具节点时使用。
fn tool_env(
    target: &Target,
    ctx: &Ctx<'_>,
    tools: &[crate::tools::ResolvedTool],
    gocache: crate::config::GoCache,
) -> Result<BTreeMap<String, String>> {
    let mut out = BTreeMap::new();
    let allowed: Vec<&crate::recipe::ToolSpec> = target.tools.iter().collect();
    for (key, value) in &target.env {
        let Some(expanded) = expand_tool(value, ctx, tools, &allowed, gocache)? else {
            continue;
        };
        out.insert(key.clone(), expanded);
    }
    Ok(out)
}

fn component_env(
    reg: &Registry,
    component: &Target,
    ctx: &Ctx<'_>,
) -> Result<BTreeMap<String, String>> {
    let mut out = BTreeMap::new();
    for (key, value) in &component.env {
        out.insert(key.clone(), render::expand(value, ctx, reg)?);
    }
    Ok(out)
}

fn expand_tool(
    template: &str,
    ctx: &Ctx<'_>,
    tools: &[crate::tools::ResolvedTool],
    node_tools: &[&crate::recipe::ToolSpec],
    gocache: crate::config::GoCache,
) -> Result<Option<String>> {
    let mut value = template
        .replace("{tree}", ctx.tree)
        .replace("{build_root}", &ctx.build_root);
    while let Some(start) = value.find("{input:") {
        let after = &value[start + 7..];
        let Some(end) = after.find('}') else {
            break;
        };
        let name = &after[..end];
        let path = ctx.inputs.get(name).ok_or_else(|| {
            anyhow::anyhow!("占位符 {{input:{name}}} 没有对应输入；检查 recipe 的 profile.inputs")
        })?;
        let end_index = start + 7 + end + 1;
        value.replace_range(start..end_index, path);
    }
    // Go 的三个缓存目录（GOCACHE / GOMODCACHE / GOPATH）的开关：`local` 放
    // `<build>/goruntime/`，`system` 整项跳过用构建环境的，`auto` 跟着实际解析到的 Go 走。
    if value.contains("{go_cache}") {
        if !node_tools.iter().any(|tool| tool.name == "go") {
            return Ok(None);
        }
        let Some(go) = tools.iter().find(|tool| tool.name == "go") else {
            return Ok(None);
        };
        let use_system = match gocache {
            crate::config::GoCache::System => true,
            crate::config::GoCache::Local => false,
            crate::config::GoCache::Auto => go.provider == crate::tools::Provider::Host,
        };
        if use_system {
            return Ok(None);
        }
        let dir = format!("{}/goruntime", ctx.build_root);
        value = value.replace("{go_cache}", &dir);
    }
    while let Some(start) = value.find("{tool:") {
        let after = &value[start + 6..];
        let Some(end) = after.find('}') else {
            break;
        };
        let name = &after[..end];
        if !node_tools.iter().any(|tool| tool.name == name) {
            return Ok(None);
        }
        // 宿主提供时跳过这个 env 项，让宿主 PATH 自己找到命令；
        // 只有 built 工具才展开成安装前缀。
        let Some(tool) = tools
            .iter()
            .find(|tool| tool.name == name && tool.prefix.is_some())
        else {
            return Ok(None);
        };
        let prefix = absolute_tool_prefix(tool.prefix.as_ref().expect("刚检查过"))
            .display()
            .to_string();
        value.replace_range(start..start + 6 + end + 1, &prefix);
    }
    Ok(Some(value))
}

/// 一个入口节点的产物模式（相对安装树，可含 `*`）和它自己的共享闭包 opt 目录。
#[derive(Debug, Clone, Default)]
struct EntrySpec {
    patterns: Vec<String>,
    /// shared-opt 的链接期 rpath 目录；产品自管的依赖已经排除。
    rpath_dirs: Vec<String>,
    /// shared-opt 下追加在 rpath 末尾的 --runtime-lib 闭包 opt lib 目录（只有产品入口有）；
    /// 不算声明闭包，不参与“未声明依赖”对照。
    runtime_lib_dirs: Vec<String>,
    /// 组件 recipe 的 `runtime_ignore`：这些 SONAME 允许出现在产物的 `DT_NEEDED`
    /// 里但不出现在本节点声明闭包中（宿主进程负责加载），运行时审计跳过告警。
    runtime_ignore: BTreeSet<String>,
}

#[allow(clippy::too_many_arguments)]
fn deploy_libs(
    reg: &Registry,
    sel: &Selection,
    features: &BTreeMap<String, Vec<String>>,
    product: &Target,
    order: &[&Target],
    requests: &Requests,
    tree: &Path,
    deps: &BTreeMap<DepKey, DepEntry>,
    patchelf: Option<&Path>,
    layout: DependencyLayout,
    self_managed: &BTreeSet<String>,
    entries: &[EntrySpec],
    opt: &Path,
) -> Result<()> {
    let lib_dir = &product.profile.runtime.lib_dir;
    let flat = if lib_dir.is_empty() {
        None
    } else {
        Some(tree.join(lib_dir))
    };

    // 共享闭包：产品 + standalone 组件，只收 shared 变体，排除产品自管的依赖。
    let runtime = runtime_deps(reg, sel, features, order)?;
    deploy_runtime_data(reg, requests, tree, deps, &runtime, self_managed)?;
    let mut runtime_deps: Vec<RuntimeDep> = Vec::new();
    for name in &runtime {
        if self_managed.contains(name) {
            continue;
        }
        let Some(actual) = variant::resolve(requests, name, Some(Variant::Shared)) else {
            continue;
        };
        if actual != Some(Variant::Shared) {
            continue;
        }
        let Some(entry) = deps.get(&(name.clone(), actual)) else {
            continue;
        };
        let target = reg
            .get(&format!("dep:{name}"))
            .ok_or_else(|| anyhow::anyhow!("运行时依赖 {name} 不在 registry 里"))?;
        let artifacts = target
            .build
            .as_ref()
            .map(|flow| flow.artifacts_for("shared"))
            .unwrap_or_default();
        runtime_deps.push(RuntimeDep {
            slot: name.clone(),
            prefix: entry.prefix.clone(),
            artifacts,
        });
    }

    // 产品自管的依赖前缀：只用来识别产品私有目录里的同名文件，避免误 patch。
    let mut self_managed_prefixes: Vec<(String, PathBuf)> = Vec::new();
    for name in &runtime {
        if !self_managed.contains(name) {
            continue;
        }
        let actual = variant::resolve(requests, name, Some(Variant::Shared));
        if let Some(entry) = actual.and_then(|actual| deps.get(&(name.clone(), actual))) {
            self_managed_prefixes.push((name.clone(), entry.prefix.clone()));
        }
    }

    match layout {
        DependencyLayout::ProductLocal => {
            if let Some(flat) = &flat {
                if flat.is_dir() {
                    fs::remove_dir_all(flat)
                        .with_context(|| format!("清不了 {}", flat.display()))?;
                }
                fs::create_dir_all(flat).with_context(|| format!("建不了 {}", flat.display()))?;
                let mut seen: BTreeMap<String, String> = BTreeMap::new();
                for dep in &runtime_deps {
                    for from in dep_files(dep)? {
                        let name = from
                            .file_name()
                            .map(|n| n.to_string_lossy().into_owned())
                            .unwrap_or_default();
                        if name.is_empty() {
                            continue;
                        }
                        if let Some(previous) = seen.insert(name.clone(), dep.slot.clone()) {
                            bail!("运行时库重名: {name}（{previous} 和 {}）", dep.slot);
                        }
                        let to = flat.join(&name);
                        let meta = fs::symlink_metadata(&from)?;
                        if meta.file_type().is_symlink() {
                            let link = fs::read_link(&from)?;
                            std::os::unix::fs::symlink(link, &to)
                                .with_context(|| format!("建不了软链 {}", to.display()))?;
                        } else {
                            fs::copy(&from, &to).with_context(|| {
                                format!("复制不了 {} -> {}", from.display(), to.display())
                            })?;
                        }
                    }
                }
                // 同目录的库互相解析：复制进来的真实文件写 `$ORIGIN`。
                for entry in fs::read_dir(flat)? {
                    let entry = entry?;
                    let path = entry.path();
                    if fs::symlink_metadata(&path)?.file_type().is_symlink() {
                        continue;
                    }
                    patchelf_rpath(&path, "$ORIGIN", patchelf)?;
                }
            }
        }
        DependencyLayout::SharedOpt => {
            // shared-opt 的语义是“依赖活着的 opt 存储”：清掉旧副本，避免两套库二义。
            if let Some(flat) = &flat
                && flat.is_dir()
            {
                fs::remove_dir_all(flat).with_context(|| format!("清不了 {}", flat.display()))?;
            }
        }
    }

    patch_artifacts(
        product,
        tree,
        entries,
        layout,
        &self_managed_prefixes,
        patchelf,
    )?;
    // --runtime-lib 闭包里的库由产品进程 dlopen，不是入口产物；审计时单独对它们
    // 跑 ldd，确认各自的 DT_NEEDED 在当前布局下能解析。
    let mut runtime_lib_slots = BTreeSet::new();
    for target in order
        .iter()
        .filter(|t| matches!(t.kind, Kind::Product | Kind::Component))
    {
        runtime_lib_slots.extend(runtime_lib_closure(reg, features, target));
    }
    let mut runtime_lib_files: Vec<PathBuf> = Vec::new();
    for dep in runtime_deps
        .iter()
        .filter(|dep| runtime_lib_slots.contains(&dep.slot))
    {
        for from in dep_files(dep)? {
            if from.is_symlink() || !elf::is_elf(&from) {
                continue;
            }
            let path = match (layout, &flat) {
                (DependencyLayout::ProductLocal, Some(flat)) => match from.file_name() {
                    Some(name) => flat.join(name),
                    None => continue,
                },
                _ => from,
            };
            if !runtime_lib_files.contains(&path) {
                runtime_lib_files.push(path);
            }
        }
    }
    audit_runtime(
        product,
        order,
        tree,
        entries,
        layout,
        &runtime_deps,
        deps,
        self_managed,
        opt,
        &runtime_lib_files,
    )
}

/// 安装阶段把 runtime 闭包里 dep 声明的运行时数据目录复制到产品树，并维护
/// `.phprt-files.json` 清单（下次安装 / 删组件时清理旧目录）。不区分变体的 dep
/// 也参与；static 变体跳过；`self_managed` 的槽不复制。
fn deploy_runtime_data(
    reg: &Registry,
    requests: &Requests,
    tree: &Path,
    deps: &BTreeMap<DepKey, DepEntry>,
    runtime: &BTreeSet<String>,
    self_managed: &BTreeSet<String>,
) -> Result<()> {
    let manifest = tree.join(".phprt-files.json");
    let mut wanted: BTreeSet<String> = BTreeSet::new();
    let mut sources: Vec<(String, String, PathBuf)> = Vec::new();
    for name in runtime {
        if self_managed.contains(name) {
            continue;
        }
        let target = reg
            .get(&format!("dep:{name}"))
            .with_context(|| format!("运行时数据 {name} 不在 registry 里"))?;
        if target.runtime_dirs.is_empty() {
            continue;
        }
        let actual: DepVariant = match variant::resolve(requests, name, Some(Variant::Shared)) {
            Some(actual) => actual,
            None => continue,
        };
        if actual == Some(Variant::Static) {
            continue;
        }
        let entry = deps.get(&(name.clone(), actual)).with_context(|| {
            format!(
                "运行时数据 {name}@{} 缺少构建条目",
                actual.map(|v| v.as_str()).unwrap_or("")
            )
        })?;
        for rel in &target.runtime_dirs {
            crate::recipe::check_relative(rel, &format!("dep:{name} 的 runtime_dirs"))?;
            let source = entry.prefix.join(rel);
            let meta = fs::symlink_metadata(&source).with_context(|| {
                format!(
                    "dep:{name} 声明的运行时目录 {rel} 不存在: {}",
                    source.display()
                )
            })?;
            if !meta.is_dir() {
                bail!(
                    "dep:{name} 声明的运行时路径 {rel} 不是目录: {}",
                    source.display()
                );
            }
            wanted.insert(rel.clone());
            sources.push((rel.clone(), name.clone(), source));
        }
    }

    // 旧清单里的目录和本次要写的目录都先清掉，避免残留旧文件；两个清单里的
    // 相对路径都要重新校验，防止手改后的清单指向树外。
    let mut old: Vec<String> = Vec::new();
    if manifest.is_file() {
        let text = fs::read_to_string(&manifest)
            .with_context(|| format!("读不了 {}", manifest.display()))?;
        if !text.trim().is_empty() {
            old = serde_json::from_str(&text)
                .with_context(|| format!("{} 不是目录列表 JSON", manifest.display()))?;
        }
    }
    let mut remove: BTreeSet<String> = wanted.clone();
    for dir in &old {
        crate::recipe::check_relative(dir, "安装树清单 .phprt-files.json")?;
        remove.insert(dir.clone());
    }
    let mut remove: Vec<String> = remove.into_iter().collect();
    remove.sort_by_key(|dir| std::cmp::Reverse(Path::new(dir).components().count()));
    for dir in &remove {
        let dest = tree.join(dir);
        match fs::symlink_metadata(&dest) {
            Ok(meta) if meta.is_dir() => fs::remove_dir_all(&dest)
                .with_context(|| format!("清不了旧运行时目录 {}", dest.display()))?,
            Ok(_) => fs::remove_file(&dest)
                .with_context(|| format!("清不了旧运行时文件 {}", dest.display()))?,
            Err(err) if err.kind() == std::io::ErrorKind::NotFound => {}
            Err(err) => {
                return Err(err).with_context(|| format!("读不了 {}", dest.display()));
            }
        }
    }

    let mut seen: BTreeMap<PathBuf, (String, RuntimeItem)> = BTreeMap::new();
    for (dir, name, source) in &sources {
        let mut items = BTreeMap::new();
        collect_runtime_tree(source, source, &mut items)?;
        for (rel, item) in items {
            let dest_rel = Path::new(dir).join(&rel);
            let dest = tree.join(&dest_rel);
            if let Some((previous, old_item)) = seen.get(&dest_rel) {
                if !runtime_item_same(old_item, &item)? {
                    bail!(
                        "运行时目录冲突: dep:{previous} 和 dep:{name} 都提供 {} 但内容不同",
                        dest_rel.display()
                    );
                }
                continue;
            }
            match &item {
                RuntimeItem::Dir => {
                    fs::create_dir_all(&dest)
                        .with_context(|| format!("建不了 {}", dest.display()))?;
                    let mode = fs::metadata(source.join(&rel))?.permissions();
                    fs::set_permissions(&dest, mode)
                        .with_context(|| format!("改不了权限 {}", dest.display()))?;
                }
                RuntimeItem::File(src) => {
                    if let Some(parent) = dest.parent() {
                        fs::create_dir_all(parent)
                            .with_context(|| format!("建不了 {}", parent.display()))?;
                    }
                    fs::copy(src, &dest).with_context(|| {
                        format!("复制不了 {} -> {}", src.display(), dest.display())
                    })?;
                }
                RuntimeItem::Link(link) => {
                    if let Some(parent) = dest.parent() {
                        fs::create_dir_all(parent)
                            .with_context(|| format!("建不了 {}", parent.display()))?;
                    }
                    std::os::unix::fs::symlink(link, &dest)
                        .with_context(|| format!("建不了软链 {}", dest.display()))?;
                }
            }
            seen.insert(dest_rel, ((name.clone()), item));
        }
    }

    let wanted: Vec<String> = wanted.into_iter().collect();
    if wanted.is_empty() {
        if manifest.is_file() {
            fs::remove_file(&manifest).with_context(|| format!("删不了 {}", manifest.display()))?;
        }
    } else {
        let text = serde_json::to_string_pretty(&wanted)?;
        fs::write(&manifest, format!("{text}\n"))
            .with_context(|| format!("写不了 {}", manifest.display()))?;
    }
    Ok(())
}

#[derive(Debug)]
enum RuntimeItem {
    Dir,
    File(PathBuf),
    Link(PathBuf),
}

fn runtime_item_same(a: &RuntimeItem, b: &RuntimeItem) -> Result<bool> {
    match (a, b) {
        (RuntimeItem::Dir, RuntimeItem::Dir) => Ok(true),
        (RuntimeItem::Link(a), RuntimeItem::Link(b)) => Ok(a == b),
        (RuntimeItem::File(a), RuntimeItem::File(b)) => {
            let a = fs::read(a).with_context(|| format!("读不了 {}", a.display()))?;
            let b = fs::read(b).with_context(|| format!("读不了 {}", b.display()))?;
            Ok(a == b)
        }
        _ => Ok(false),
    }
}

fn collect_runtime_tree(
    base: &Path,
    dir: &Path,
    out: &mut BTreeMap<PathBuf, RuntimeItem>,
) -> Result<()> {
    let mut entries = Vec::new();
    for entry in fs::read_dir(dir).with_context(|| format!("读不了运行时目录 {}", dir.display()))?
    {
        entries.push(entry?);
    }
    entries.sort_by_key(|entry| entry.file_name());
    for entry in entries {
        let path = entry.path();
        let rel = path
            .strip_prefix(base)
            .with_context(|| format!("运行时路径不在目录内: {}", path.display()))?
            .to_path_buf();
        let meta =
            fs::symlink_metadata(&path).with_context(|| format!("读不了 {}", path.display()))?;
        if meta.file_type().is_symlink() {
            out.insert(
                rel,
                RuntimeItem::Link(
                    fs::read_link(&path)
                        .with_context(|| format!("读不了软链 {}", path.display()))?,
                ),
            );
        } else if meta.is_dir() {
            out.insert(rel, RuntimeItem::Dir);
            collect_runtime_tree(base, &path, out)?;
        } else {
            out.insert(rel, RuntimeItem::File(path));
        }
    }
    Ok(())
}

#[derive(Debug, Clone)]
struct RuntimeDep {
    slot: String,
    prefix: PathBuf,
    /// `shared` 形态声明的产物（相对前缀）；空表示按目录回退。
    artifacts: Vec<String>,
}

/// 一个依赖要复制的文件：优先声明产物，沿软链补齐真实文件；缺失时回退整目录扫描。
///
/// 真实文件旁边通常还有指向它的 SONAME 软链（如 `libpcre2-8.so.0`），它们不一定
/// 出现在产物声明里，也不是声明软链的目标链；`DT_NEEDED` 用的可能正是它们，
/// 所以要把同目录指回这些真实文件的软链一并纳入。
fn dep_files(dep: &RuntimeDep) -> Result<Vec<PathBuf>> {
    if !dep.artifacts.is_empty() {
        let mut out = Vec::new();
        let mut seen = BTreeSet::new();
        let mut complete = true;
        for pattern in &dep.artifacts {
            let paths = glob_paths(&dep.prefix, pattern);
            if paths.is_empty() {
                complete = false;
                break;
            }
            for path in paths {
                collect_chain(&path, &mut out, &mut seen)?;
            }
        }
        if complete && !out.is_empty() {
            add_soname_aliases(dep, &mut out, &mut seen)?;
            return Ok(out);
        }
    }
    let mut out = Vec::new();
    let mut seen = BTreeSet::new();
    for dir in [dep.prefix.join("lib"), dep.prefix.join("lib64")] {
        let Ok(entries) = fs::read_dir(&dir) else {
            continue;
        };
        for entry in entries {
            let entry = entry?;
            let name = entry.file_name();
            if !name.to_string_lossy().contains(".so") {
                continue;
            }
            collect_chain(&entry.path(), &mut out, &mut seen)?;
        }
    }
    Ok(out)
}

/// 把同目录里指向已收集真实文件的软链补进来（SONAME / dev 别名）。
fn add_soname_aliases(
    dep: &RuntimeDep,
    out: &mut Vec<PathBuf>,
    seen: &mut BTreeSet<PathBuf>,
) -> Result<()> {
    let reals: BTreeSet<PathBuf> = out
        .iter()
        .filter(|path| {
            fs::symlink_metadata(path)
                .map(|meta| !meta.file_type().is_symlink())
                .unwrap_or(false)
        })
        .filter_map(|path| fs::canonicalize(path).ok())
        .collect();
    if reals.is_empty() {
        return Ok(());
    }
    for dir in [dep.prefix.join("lib"), dep.prefix.join("lib64")] {
        let Ok(entries) = fs::read_dir(&dir) else {
            continue;
        };
        for entry in entries {
            let entry = entry?;
            let path = entry.path();
            if fs::symlink_metadata(&path)?.file_type().is_symlink()
                && let Ok(target) = fs::canonicalize(&path)
                && reals.contains(&target)
                && seen.insert(path.clone())
            {
                out.push(path);
            }
        }
    }
    Ok(())
}

/// 把一个库文件连同它的软链链一起收进来；真实文件是链尾。
fn collect_chain(path: &Path, out: &mut Vec<PathBuf>, seen: &mut BTreeSet<PathBuf>) -> Result<()> {
    if !seen.insert(path.to_path_buf()) {
        return Ok(());
    }
    let meta = fs::symlink_metadata(path)?;
    out.push(path.to_path_buf());
    if meta.file_type().is_symlink() {
        let link = fs::read_link(path)?;
        let target = if link.is_absolute() {
            link
        } else {
            path.parent().unwrap_or(Path::new("")).join(link)
        };
        if target.exists() {
            collect_chain(&target, out, seen)?;
        }
    }
    Ok(())
}

/// 写入口产物的 rpath：product-local 用 `$ORIGIN/<相对 lib_dir>`，shared-opt 保留
/// 链接期 opt 路径；产品 profile 的额外路径始终排在前面。
fn patch_artifacts(
    product: &Target,
    tree: &Path,
    entries: &[EntrySpec],
    layout: DependencyLayout,
    self_managed_prefixes: &[(String, PathBuf)],
    patchelf: Option<&Path>,
) -> Result<()> {
    let lib_dir = &product.profile.runtime.lib_dir;
    let flat = if lib_dir.is_empty() {
        None
    } else {
        Some(tree.join(lib_dir))
    };
    let self_managed_files = self_managed_files(self_managed_prefixes)?;
    // 额外 rpath：profile 里的相对 glob -> 模板值。
    let mut extras: Vec<(String, String)> = Vec::new();
    for (pattern, value) in &product.profile.runtime.rpath {
        extras.push((pattern.clone(), expand_input_placeholders(value, product)?));
    }

    let mut patched: BTreeSet<PathBuf> = BTreeSet::new();
    for spec in entries {
        for pattern in &spec.patterns {
            for path in glob_paths(tree, pattern) {
                if path.is_symlink() || !is_elf(&path) {
                    continue;
                }
                let rel = relative_to(tree, &path);
                let mut list: Vec<String> = extras
                    .iter()
                    .filter(|(glob, _)| glob_match_path(glob, &rel))
                    .map(|(_, value)| value.clone())
                    .collect();
                // 布局自动生成的产品树 rpath（`$ORIGIN/<到 lib_dir>`）。
                let lib_rpath = flat
                    .as_ref()
                    .and_then(|flat| path.parent().map(|dir| origin_to(dir, flat)));
                let base = match layout {
                    DependencyLayout::ProductLocal => lib_rpath.clone().into_iter().collect(),
                    DependencyLayout::SharedOpt => {
                        let info = elf::read(&path).unwrap_or_default();
                        let mut existing = if !info.rpath.is_empty() {
                            info.rpath
                        } else {
                            info.runpath
                        };
                        // 切换布局后旧产物可能还带着 product-local 的 lib_dir rpath；
                        // 它不是 shared-opt 的运行时路径，先剔掉。
                        if let Some(generated) = &lib_rpath {
                            existing.retain(|item| item != generated);
                        }
                        if let Some(flat) = &flat {
                            let abs = flat.to_string_lossy();
                            let prefix = format!("{abs}/");
                            existing
                                .retain(|item| item != abs.as_ref() && !item.starts_with(&prefix));
                        }
                        // 闭包里的 opt 目录是 shared-opt 的权威 rpath；build 期自己写的
                        // 路径（如 swoole 的 `--with-openssl-dir`）只作补充，不能覆盖它。
                        let mut base = spec.rpath_dirs.clone();
                        for item in existing {
                            if !base.contains(&item) {
                                base.push(item);
                            }
                        }
                        for item in &spec.runtime_lib_dirs {
                            if !base.contains(item) {
                                base.push(item.clone());
                            }
                        }
                        base
                    }
                };
                list.extend(base);
                let value = dedupe_rpath(list);
                if value.is_empty() {
                    // shared-opt 不再指向产品树：静态产物或没有共享闭包时，清掉旧
                    // product-local 留下的 `$ORIGIN/.../lib/phprt`，避免指向已删除目录。
                    if layout == DependencyLayout::SharedOpt {
                        let info = elf::read(&path).unwrap_or_default();
                        if !info.rpath.is_empty() || !info.runpath.is_empty() {
                            patchelf_remove_rpath(&path, patchelf)?;
                        }
                    }
                    continue;
                }
                patchelf_rpath(&path, &value, patchelf)?;
                patched.insert(path);
            }
        }
    }

    // profile 里还有不属于入口产物的路径（如产品的 lib/private）；只按 glob 自己的
    // 值补，产品自管的库不碰。
    for (pattern, value) in &extras {
        for path in glob_paths(tree, pattern) {
            if path.is_symlink() || !is_elf(&path) || patched.contains(&path) {
                continue;
            }
            if self_managed_files.contains(&basename(&path)) {
                continue;
            }
            let mut list = vec![value.clone()];
            if layout == DependencyLayout::SharedOpt {
                let info = elf::read(&path).unwrap_or_default();
                if !info.rpath.is_empty() {
                    list.extend(info.rpath);
                } else if !info.runpath.is_empty() {
                    list.extend(info.runpath);
                }
            }
            let value = dedupe_rpath(list);
            if value.is_empty() {
                continue;
            }
            patchelf_rpath(&path, &value, patchelf)?;
        }
    }
    Ok(())
}

/// 安装后的运行时审计：双源对照（声明闭包 vs 实际 `DT_NEEDED`）和加载验证。
///
/// 这是默认开启的开发期诊断，不是可选模式；读 ELF 只用于发现漂移，不驱动复制。
#[allow(clippy::too_many_arguments)]
fn audit_runtime(
    product: &Target,
    order: &[&Target],
    tree: &Path,
    entries: &[EntrySpec],
    layout: DependencyLayout,
    runtime_deps: &[RuntimeDep],
    deps: &BTreeMap<DepKey, DepEntry>,
    self_managed: &BTreeSet<String>,
    opt: &Path,
    runtime_lib_files: &[PathBuf],
) -> Result<()> {
    // product-local 不允许安装树残留指向本次构建 opt 的绝对 rpath：构建期 rpath
    // 只应在链接期存在，入口产物由 patch_artifacts 改写成 $ORIGIN 相对路径。
    // 范围是整个安装树（含 lib/private、lib/plugin 这类产品自管目录），不只入口。
    if layout == DependencyLayout::ProductLocal {
        let mut errors: Vec<String> = Vec::new();
        let mut files: Vec<PathBuf> = Vec::new();
        collect_elf_files(tree, &mut files)?;
        let opt_root = opt.display().to_string();
        let opt_root = opt_root.trim_end_matches('/');
        let opt_prefix = format!("{opt_root}/");
        for path in &files {
            let Some(info) = elf::read(path) else {
                continue;
            };
            for item in info.rpath.iter().chain(info.runpath.iter()) {
                if item == opt_root || item.starts_with(&opt_prefix) {
                    errors.push(format!(
                        "{} 残留指向 opt 的 rpath {item}",
                        display(tree, path)
                    ));
                }
            }
        }
        if !errors.is_empty() {
            let layout = layout.as_str();
            bail!(
                "运行时审计失败（dependency_layout = {layout}）：\n  {}",
                errors.join("\n  ")
            );
        }
    }
    let mut artifacts: Vec<PathBuf> = Vec::new();
    for spec in entries {
        for pattern in &spec.patterns {
            for path in glob_paths(tree, pattern) {
                if !path.is_symlink() && elf::is_elf(&path) {
                    artifacts.push(path);
                }
            }
        }
    }
    if artifacts.is_empty() && runtime_lib_files.is_empty() {
        return Ok(());
    }
    // 没有共享闭包（纯静态）时没有可审计的运行时依赖。
    if runtime_deps.is_empty() && product.profile.runtime.lib_dir.is_empty() {
        return Ok(());
    }

    // SONAME -> (依赖槽, 前缀)：覆盖本次构建的所有 dep 条目。
    let mut providers: BTreeMap<String, (String, PathBuf)> = BTreeMap::new();
    for ((name, _variant), entry) in deps {
        for dir in [entry.prefix.join("lib"), entry.prefix.join("lib64")] {
            let Ok(items) = fs::read_dir(&dir) else {
                continue;
            };
            for item in items {
                let item = item?;
                let path = item.path();
                if !path.to_string_lossy().contains(".so") || !elf::is_elf(&path) {
                    continue;
                }
                let soname = elf::read(&path)
                    .and_then(|info| info.soname)
                    .unwrap_or_else(|| basename(&path));
                providers
                    .entry(soname)
                    .or_insert_with(|| (name.clone(), entry.prefix.clone()));
            }
        }
    }

    let mut errors: Vec<String> = Vec::new();
    for path in &artifacts {
        let Some(info) = elf::read(path) else {
            continue;
        };

        // 共享闭包里的每个实际库都要有声明；不在声明闭包里却由某个 dep 提供，
        // 说明 recipe 漏写了 needs。反过来“声明了 shared 但没链”不告警：
        // PHP 扩展这类消费方会声明依赖、运行时用宿主进程里的库（如 swoole），
        // 本来就不会出现在自己的 DT_NEEDED 里。
        let declared = spec_prefixes(entries, tree, path);
        for needed in &info.needed {
            let Some((slot, prefix)) = providers.get(needed) else {
                continue; // 系统库，不参与对照
            };
            if self_managed.contains(slot) {
                continue;
            }
            if declared.contains(&prefix.join("lib")) {
                continue;
            }
            if spec_allows_undeclared(entries, tree, path, needed) {
                continue;
            }
            eprintln!(
                "警告: {} 需要 {needed}（由 dep:{slot} 提供），但该节点的声明闭包没有它；\
                 检查 recipe 的 needs",
                display(tree, path)
            );
        }

        // 只有该节点真的有共享闭包时才要求 RPATH；静态入口（如 --static 的 php）
        // 没有非系统 NEEDED，不该被要求指向 opt。
        if layout == DependencyLayout::SharedOpt && info.rpath.is_empty() && !declared.is_empty() {
            errors.push(format!(
                "{} 没有 DT_RPATH；shared-opt 需要入口产物指向 opt 前缀",
                display(tree, path)
            ));
        }
    }

    // 加载验证：清空 LD_LIBRARY_PATH 后逐个入口产物跑 ldd，并核对 dep 提供的库
    // 是否解析到预期目录（product-local 是 lib/phprt，shared-opt 是 dep 前缀）。
    // --runtime-lib 的库一并检查：它们由产品进程 dlopen，各自的 DT_NEEDED 也必须能
    // 只靠自己的 RPATH 解析，和入口产物同样清空 LD_LIBRARY_PATH。
    let checks = artifacts.iter().chain(runtime_lib_files.iter());
    for path in checks {
        let Some(resolved) = ldd_resolution(path)? else {
            continue;
        };
        for (name, target) in &resolved {
            if target == "not found" {
                errors.push(format!("{} 解析不到 {name}", display(tree, path)));
            }
        }
        if layout == DependencyLayout::ProductLocal && product.profile.runtime.lib_dir.is_empty() {
            continue;
        }
        // 不只入口的直接 NEEDED：ldd 已经解析出整条传递链，dep 提供的 SONAME
        // 只要出现在链上就必须落在预期目录。这样能抓到“复制漏了某个库、
        // 静默落到系统目录”的情况（例如 libwebp 依赖 libsharpyuv）。
        for (name, target) in &resolved {
            let Some((slot, prefix)) = providers.get(name) else {
                continue;
            };
            if self_managed.contains(slot) {
                continue;
            }
            let expected = match layout {
                DependencyLayout::ProductLocal => tree.join(&product.profile.runtime.lib_dir),
                DependencyLayout::SharedOpt => prefix.join("lib"),
            };
            // ldd 输出里 `$ORIGIN/../lib/...` 的写法不归一化，比较前统一真实路径。
            let actual = fs::canonicalize(target).unwrap_or_else(|_| PathBuf::from(target));
            let expected_canon = fs::canonicalize(&expected).unwrap_or(expected.clone());
            if target != "not found" && !actual.starts_with(&expected_canon) {
                errors.push(format!(
                    "{} 的 {name} 解析到 {target}，不在预期目录 {}（由 dep:{slot} 提供）",
                    display(tree, path),
                    expected.display()
                ));
            }
        }
    }
    if !errors.is_empty() {
        let layout = layout.as_str();
        bail!(
            "运行时审计失败（dependency_layout = {layout}）：\n  {}",
            errors.join("\n  ")
        );
    }
    let _ = order;
    Ok(())
}

fn spec_allows_undeclared(entries: &[EntrySpec], tree: &Path, path: &Path, needed: &str) -> bool {
    let rel = relative_to(tree, path);
    entries.iter().any(|spec| {
        spec.runtime_ignore.contains(needed)
            && spec
                .patterns
                .iter()
                .any(|pattern| glob_match_path(pattern, &rel))
    })
}

fn spec_prefixes(entries: &[EntrySpec], tree: &Path, path: &Path) -> BTreeSet<PathBuf> {
    let rel = relative_to(tree, path);
    let mut out = BTreeSet::new();
    for spec in entries {
        if spec
            .patterns
            .iter()
            .any(|pattern| glob_match_path(pattern, &rel))
        {
            for dir in &spec.rpath_dirs {
                out.insert(PathBuf::from(dir));
            }
        }
    }
    out
}

fn display(tree: &Path, path: &Path) -> String {
    relative_to(tree, path)
}

/// 递归收集目录下所有非符号链接的 ELF 文件（不跟随目录软链接）。
pub(crate) fn collect_elf_files(dir: &Path, out: &mut Vec<PathBuf>) -> Result<()> {
    let entries = match fs::read_dir(dir) {
        Ok(entries) => entries,
        Err(_) => return Ok(()),
    };
    for entry in entries {
        let entry = entry?;
        let path = entry.path();
        let meta = fs::symlink_metadata(&path)?;
        if meta.file_type().is_symlink() {
            continue;
        }
        if meta.is_dir() {
            collect_elf_files(&path, out)?;
        } else if meta.is_file() && elf::is_elf(&path) {
            out.push(path);
        }
    }
    Ok(())
}

/// 清空 `LD_LIBRARY_PATH` 跑 ldd；返回 None 表示没有 ldd 或不是动态可执行文件。
/// 清空 `LD_LIBRARY_PATH` 跑 ldd，返回 SONAME -> 解析路径（`not found` 原样保留）。
/// None 表示没有 ldd 或不是动态可执行文件。
pub(crate) fn ldd_resolution(path: &Path) -> Result<Option<BTreeMap<String, String>>> {
    let output = Command::new("ldd")
        .arg(path)
        .env("LD_LIBRARY_PATH", "")
        .output();
    let Ok(output) = output else {
        return Ok(None);
    };
    let text = format!(
        "{}\n{}",
        String::from_utf8_lossy(&output.stdout),
        String::from_utf8_lossy(&output.stderr)
    );
    if text.contains("not a dynamic executable")
        || text.contains("不是动态可执行文件")
        || text.contains("not a dynamic object")
    {
        return Ok(None);
    }
    let mut resolved = BTreeMap::new();
    for line in text.lines() {
        let Some((name, rest)) = line.split_once("=>") else {
            continue;
        };
        let name = name.trim().to_owned();
        if name.is_empty() {
            continue;
        }
        let rest = rest.trim();
        let target = match rest.find(" (0x") {
            Some(index) => rest[..index].trim().to_owned(),
            None => rest.to_owned(),
        };
        resolved.insert(name, target);
    }
    if !output.status.success() && resolved.is_empty() {
        return Ok(Some(BTreeMap::from([(
            "ldd".to_owned(),
            format!("退出码 {}", output.status),
        )])));
    }
    Ok(Some(resolved))
}

fn basename(path: &Path) -> String {
    path.file_name()
        .map(|name| name.to_string_lossy().into_owned())
        .unwrap_or_default()
}

/// 产品自管的依赖实际提供了哪些文件名（用来避免 patch 产品私有目录里的同名库）。
fn self_managed_files(prefixes: &[(String, PathBuf)]) -> Result<BTreeSet<String>> {
    let mut out = BTreeSet::new();
    for (_, prefix) in prefixes {
        for dir in [prefix.join("lib"), prefix.join("lib64")] {
            let Ok(entries) = fs::read_dir(&dir) else {
                continue;
            };
            for entry in entries {
                let entry = entry?;
                let name = entry.file_name();
                if name.to_string_lossy().contains(".so") {
                    out.insert(name.to_string_lossy().into_owned());
                }
            }
        }
    }
    Ok(out)
}

fn dedupe_rpath(items: Vec<String>) -> String {
    let mut seen = BTreeSet::new();
    items
        .into_iter()
        .flat_map(|item| {
            item.split(':')
                .filter(|part| !part.is_empty())
                .map(str::to_owned)
                .collect::<Vec<_>>()
        })
        .filter(|item| seen.insert(item.clone()))
        .collect::<Vec<_>>()
        .join(":")
}

/// 相对安装树的路径，统一用 `/`，用于和 profile 里的 glob 匹配。
fn relative_to(root: &Path, path: &Path) -> String {
    path.strip_prefix(root)
        .map(|p| p.to_string_lossy().into_owned())
        .unwrap_or_else(|_| path.to_string_lossy().into_owned())
}

/// profile 里的 glob 是整条相对路径（可含 `*`），逐段匹配。
fn glob_match_path(pattern: &str, path: &str) -> bool {
    let pattern: Vec<&str> = pattern.split('/').filter(|p| !p.is_empty()).collect();
    let path: Vec<&str> = path.split('/').filter(|p| !p.is_empty()).collect();
    pattern.len() == path.len()
        && pattern
            .iter()
            .zip(path.iter())
            .all(|(p, n)| glob_match(p, n))
}

/// 从 `dir` 到 `target` 的相对路径，写成 `$ORIGIN` 后面的部分。
fn origin_to(dir: &Path, target: &Path) -> String {
    let dir_parts: Vec<String> = dir
        .components()
        .map(|c| c.as_os_str().to_string_lossy().into_owned())
        .collect();
    let mut target_parts: Vec<String> = target
        .components()
        .map(|c| c.as_os_str().to_string_lossy().into_owned())
        .collect();
    let mut common = 0;
    while common < dir_parts.len()
        && common < target_parts.len()
        && dir_parts[common] == target_parts[common]
    {
        common += 1;
    }
    let mut out: Vec<String> = Vec::new();
    for _ in common..dir_parts.len() {
        out.push("..".to_owned());
    }
    out.extend(target_parts.drain(common..));
    let rel = out.join("/");
    if rel.is_empty() {
        "$ORIGIN".to_owned()
    } else {
        format!("$ORIGIN/{rel}")
    }
}

/// `-Wl,--disable-new-dtags -Wl,-rpath,<a>:<b>`；空列表返回空串。
fn rpath_link_flags(dirs: &[String]) -> String {
    if dirs.is_empty() {
        return String::new();
    }
    // 拆成两个参数：meson 只把 `-Wl,-rpath` 开头的参数认作用户 rpath
    // （mesonbuild/build.py `_rpath_regex`），合写会被当成构建期 rpath、安装时删掉。
    format!("-Wl,--disable-new-dtags -Wl,-rpath,{}", dirs.join(":"))
}

/// 往 CMake 的三个 linker flags 变量追加参数；已有值保留。
fn append_cmake_linker_flags(plan: &mut crate::flow::FlowPlan, flags: &str) -> Result<()> {
    if flags.is_empty() {
        return Ok(());
    }
    let Some(phprt_build::Cmd::Program { args, .. }) = &mut plan.configure else {
        return Ok(());
    };
    for variable in [
        "CMAKE_EXE_LINKER_FLAGS",
        "CMAKE_SHARED_LINKER_FLAGS",
        "CMAKE_MODULE_LINKER_FLAGS",
    ] {
        let key = format!("-D{variable}=");
        match args.iter_mut().find(|arg| arg.starts_with(&key)) {
            Some(arg) => {
                arg.push(' ');
                arg.push_str(flags);
            }
            None => args.push(format!("{key}{flags}")),
        }
    }
    Ok(())
}

/// rpath 模板里的 `{input:NAME}`：产品输入值原样替换。
fn expand_input_placeholders(value: &str, product: &Target) -> Result<String> {
    let mut out = value.to_owned();
    while let Some(start) = out.find("{input:") {
        let after = &out[start + 7..];
        let Some(end) = after.find('}') else {
            break;
        };
        let name = &after[..end];
        let path = product.inputs.get(name).ok_or_else(|| {
            anyhow::anyhow!("占位符 {{input:{name}}} 没有对应输入；检查 recipe 的 profile.inputs")
        })?;
        let end_index = start + 7 + end + 1;
        out.replace_range(start..end_index, path);
    }
    Ok(out)
}

/// 产品运行时依赖：只沿 `needs` / 已启用 feature 的 `needs` 求闭包，
/// `tools` 这类构建期依赖不进入运行时库收集。
fn runtime_deps(
    reg: &Registry,
    sel: &Selection,
    features: &BTreeMap<String, Vec<String>>,
    order: &[&Target],
) -> Result<BTreeSet<String>> {
    let mut out = BTreeSet::new();
    for target in order
        .iter()
        .filter(|t| !matches!(t.kind, Kind::Dep | Kind::Tool))
    {
        out.extend(link_closure(reg, sel, features, target)?);
        out.extend(runtime_lib_closure(reg, features, target));
    }
    Ok(out)
}

/// 版本解析指纹用的节点：去掉只属于 `--runtime-lib` 闭包的依赖。运行时库不编进产品，
/// 加 / 删它们按构建输入变化增量重建，不当作「解析出的版本不同」。
pub fn resolution_nodes<'a>(
    reg: &Registry,
    sel: &Selection,
    features: &BTreeMap<String, Vec<String>>,
    order: &[&'a Target],
) -> Result<Vec<&'a Target>> {
    let Some(product) = order.iter().find(|t| t.kind == Kind::Product) else {
        return Ok(order.to_vec());
    };
    let runtime = runtime_lib_closure(reg, features, product);
    if runtime.is_empty() {
        return Ok(order.to_vec());
    }
    let linked = product_link_slots(reg, sel, features, order)?;
    Ok(order
        .iter()
        .copied()
        .filter(|t| t.kind != Kind::Dep || !runtime.contains(&t.name) || linked.contains(&t.name))
        .collect())
}

/// 产品自己链接用到的依赖槽：产品 + standalone 组件的链接闭包，不含运行时库。
pub(crate) fn product_link_slots(
    reg: &Registry,
    sel: &Selection,
    features: &BTreeMap<String, Vec<String>>,
    order: &[&Target],
) -> Result<BTreeSet<String>> {
    let mut out = BTreeSet::new();
    for target in order
        .iter()
        .filter(|t| matches!(t.kind, Kind::Product | Kind::Component))
    {
        if target.kind == Kind::Component {
            let mode = sel.mode_of(target);
            if reg.product_mode(target, &mode)?.strategy_kind()? != Strategy::Standalone {
                continue;
            }
        }
        out.extend(link_closure(reg, sel, features, target)?);
    }
    Ok(out)
}

/// 产品 `--runtime-lib` 的依赖闭包（沿 dep 的 needs 展开）；不参与编译和链接。
pub(crate) fn runtime_lib_closure(
    reg: &Registry,
    features: &BTreeMap<String, Vec<String>>,
    target: &Target,
) -> BTreeSet<String> {
    let mut out = BTreeSet::new();
    for need in target.runtime_lib_needs() {
        walk_dep(reg, features, need.slot(), &mut out);
    }
    out
}

/// 本次 `--runtime-lib` 闭包的 shared opt lib 目录（产品自管的除外）。
fn runtime_lib_dirs(
    reg: &Registry,
    features: &BTreeMap<String, Vec<String>>,
    order: &[&Target],
    requests: &Requests,
    dep_builds: &BTreeMap<DepKey, DepEntry>,
    self_managed: &BTreeSet<String>,
) -> Vec<String> {
    let mut slots = BTreeSet::new();
    for target in order
        .iter()
        .filter(|t| matches!(t.kind, Kind::Product | Kind::Component))
    {
        slots.extend(runtime_lib_closure(reg, features, target));
    }
    let mut out = Vec::new();
    for name in &slots {
        if self_managed.contains(name) {
            continue;
        }
        let Some(actual) = variant::resolve(requests, name, Some(Variant::Shared)) else {
            continue;
        };
        if actual != Some(Variant::Shared) {
            continue;
        }
        if let Some(entry) = dep_builds.get(&(name.clone(), actual)) {
            let dir = entry.prefix.join("lib").display().to_string();
            if !out.contains(&dir) {
                out.push(dir);
            }
        }
    }
    out
}

/// 在安装树里展开 `bin/*`、`lib/php/extensions/*/*.so` 这类相对 glob。
fn glob_paths(root: &Path, pattern: &str) -> Vec<PathBuf> {
    let parts: Vec<&str> = pattern.split('/').filter(|p| !p.is_empty()).collect();
    let mut out = Vec::new();
    walk_glob(root, &parts, &mut out);
    out
}

fn walk_glob(dir: &Path, parts: &[&str], out: &mut Vec<PathBuf>) {
    if parts.is_empty() {
        if dir.exists() {
            out.push(dir.to_path_buf());
        }
        return;
    }
    let (first, rest) = (parts[0], &parts[1..]);
    if first.contains('*') {
        let Ok(entries) = fs::read_dir(dir) else {
            return;
        };
        for entry in entries.flatten() {
            let name = entry.file_name();
            let name = name.to_string_lossy();
            if glob_match(first, &name) {
                walk_glob(&entry.path(), rest, out);
            }
        }
        return;
    }
    let next = dir.join(first);
    if !next.exists() {
        return;
    }
    walk_glob(&next, rest, out);
}

/// 支持多个 `*` 的简单通配：按 `*` 分段，依次在名字里找子串。
fn glob_match(pattern: &str, name: &str) -> bool {
    let parts: Vec<&str> = pattern.split('*').collect();
    if parts.len() == 1 {
        return pattern == name;
    }
    let first = parts[0];
    if !name.starts_with(first) {
        return false;
    }
    let mut rest = &name[first.len()..];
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

fn patchelf_rpath(path: &Path, rpath: &str, patchelf: Option<&Path>) -> Result<()> {
    let program = patchelf.unwrap_or_else(|| Path::new("patchelf"));
    let status = Command::new(program)
        .arg("--set-rpath")
        .arg(rpath)
        .arg("--force-rpath")
        .arg(path)
        .status()
        .with_context(|| format!("跑不起来 {}（{}）", program.display(), path.display()))?;
    if !status.success() {
        bail!("patchelf 设置 rpath 失败: {}", path.display());
    }
    Ok(())
}

fn patchelf_remove_rpath(path: &Path, patchelf: Option<&Path>) -> Result<()> {
    let program = patchelf.unwrap_or_else(|| Path::new("patchelf"));
    let status = Command::new(program)
        .arg("--remove-rpath")
        .arg(path)
        .status()
        .with_context(|| format!("跑不起来 {}（{}）", program.display(), path.display()))?;
    if !status.success() {
        bail!("patchelf 移除 rpath 失败: {}", path.display());
    }
    Ok(())
}

fn is_elf(path: &Path) -> bool {
    let Ok(bytes) = fs::read(path) else {
        return false;
    };
    bytes.starts_with(b"\x7fELF")
}

fn verify(reg: &Registry, product: &Target, tree: &Path) -> Result<()> {
    let domain = crate::domain::for_product(product)?;
    let sections = domain.sections();
    if sections.is_empty() {
        verify_one(
            reg,
            product,
            tree,
            &product.profile.verify,
            &product.profile.verify_modules,
        )?;
    } else {
        for section in sections {
            let Some(entries) = domain.entries(section) else {
                continue;
            };
            let selected = product.selected_sections.get(section);
            for (name, target) in entries {
                if selected.is_some_and(|selection| selection.contains_key(name)) {
                    verify_one(reg, product, tree, &target.verify, &target.verify_modules)?;
                }
            }
        }
    }
    verify_feature_commands(product, tree)
}

/// 产品 feature 的安装后验证：每条元素是一个完整 shell 命令。
fn verify_feature_commands(product: &Target, tree: &Path) -> Result<()> {
    for template in &crate::behavior::product_feature_verify(product) {
        let command = template.replace("{tree}", &tree.display().to_string());
        let output = Command::new("sh")
            .arg("-c")
            .arg(&command)
            .output()
            .with_context(|| format!("跑不起来 {command}"))?;
        if !output.status.success() {
            bail!(
                "{} 失败:\n{}",
                command,
                String::from_utf8_lossy(&output.stderr)
            );
        }
    }
    Ok(())
}

fn verify_one(
    reg: &Registry,
    product: &Target,
    tree: &Path,
    verify: &[String],
    verify_modules: &str,
) -> Result<()> {
    if verify.is_empty() {
        return Ok(());
    }
    let mut argv = Vec::new();
    for arg in verify {
        argv.push(arg.replace("{tree}", &tree.display().to_string()));
    }
    let program = argv.remove(0);
    let output = Command::new(&program)
        .args(&argv)
        .output()
        .with_context(|| format!("跑不起来 {}", program))?;
    if !output.status.success() {
        bail!(
            "{} {} 失败:\n{}",
            program,
            argv.join(" "),
            String::from_utf8_lossy(&output.stderr)
        );
    }

    if verify_modules.is_empty() {
        return Ok(());
    }
    let command = verify_modules.replace("{tree}", &tree.display().to_string());
    let output = Command::new("sh")
        .arg("-c")
        .arg(&command)
        .output()
        .with_context(|| format!("跑不起来 {command}"))?;
    if !output.status.success() {
        bail!(
            "{} 失败:\n{}",
            command,
            String::from_utf8_lossy(&output.stderr)
        );
    }
    let loaded = String::from_utf8_lossy(&output.stdout).to_lowercase();
    let mut missing = Vec::new();
    for name in &product.components {
        let component = reg.component(name)?;
        if component.modules.is_empty() {
            continue;
        }
        for module in &component.modules {
            if !loaded
                .lines()
                .any(|line| line.trim().eq_ignore_ascii_case(module))
            {
                missing.push(format!("{} ({})", module, name));
            }
        }
    }
    if !missing.is_empty() {
        bail!(
            "{} 启动后缺少组件模块:\n  {}\n{}",
            product.name,
            missing.join("\n  "),
            String::from_utf8_lossy(&output.stderr)
        );
    }
    Ok(())
}

fn write_entry(root: &Path, product: &Target, target_name: &str, target: &str) -> Result<()> {
    let domain = crate::domain::for_product(product)?;
    let sections = domain.sections();
    let (entry, entry_template) = if sections.is_empty() {
        (
            product.profile.entry.clone(),
            product.profile.entry_template.clone(),
        )
    } else {
        let mut found = Vec::new();
        let entries: Vec<_> = sections
            .iter()
            .filter_map(|section| domain.entries(section))
            .flatten()
            .collect();
        for (name, build_target) in entries {
            let selected = product
                .selected_sections
                .values()
                .any(|selection| selection.contains_key(name));
            if selected && !build_target.entry.is_empty() {
                found.push((
                    build_target.entry.clone(),
                    build_target.entry_template.clone(),
                ));
            }
        }
        match found.as_slice() {
            [] => return Ok(()),
            [one] => one.clone(),
            many => {
                let names: Vec<&str> = many.iter().map(|(entry, _)| entry.as_str()).collect();
                bail!(
                    "{}@{} 同时选中了多个声明 entry 的 sapi（{}）；入口只能有一个",
                    product.name,
                    product.series,
                    names.join(", ")
                );
            }
        }
    };
    if entry.is_empty() || crate::layout::is_global() {
        return Ok(());
    }
    let entry = if product.entry_override.is_empty() {
        entry
    } else {
        product.entry_override.clone()
    };
    let package_dir = Path::new(&product.recipe)
        .parent()
        .ok_or_else(|| anyhow::anyhow!("产品 {} 的 Recipe 没有目录", product.name))?;
    let template_path = package_dir.join(&entry_template);
    let template = fs::read_to_string(&template_path)
        .with_context(|| format!("读不到入口模板 {}", template_path.display()))?;
    let name = entry.replace("{series}", &product.series);
    let content = template
        .replace("@@TREE@@", &format!("{}-{}", target_name, product.version))
        .replace("@@TARGET@@", target);
    write_script(&root.join(&name), &content)?;

    if let Some(base) = name.strip_suffix(&format!("-{}", product.series))
        && !base.is_empty()
        && only_series(root, product)
    {
        write_script(&root.join(base), &content)?;
    }
    Ok(())
}

fn write_script(path: &Path, content: &str) -> Result<()> {
    fs::write(path, content).with_context(|| format!("写不了 {}", path.display()))?;
    let mut perms = fs::metadata(path)?.permissions();
    perms.set_mode(0o755);
    fs::set_permissions(path, perms)?;
    Ok(())
}

/// 项目里是否只有当前产品的这一个系列（用来决定要不要写不带系列的入口别名）。
fn only_series(root: &Path, product: &Target) -> bool {
    let Ok(entries) = fs::read_dir(crate::layout::internal_dir(root)) else {
        return true;
    };
    for entry in entries.flatten() {
        let name = entry.file_name();
        let name = name.to_string_lossy();
        let Some(rest) = name.strip_prefix(&format!("{}-", product.name)) else {
            continue;
        };
        if rest != product.series && entry.path().join("state.json").is_file() {
            return false;
        }
    }
    true
}

#[cfg(test)]
mod tests {
    use super::*;

    fn test_strip() -> &'static crate::strip::StripConfig {
        static STRIP: std::sync::OnceLock<crate::strip::StripConfig> = std::sync::OnceLock::new();
        STRIP.get_or_init(crate::strip::StripConfig::default)
    }

    fn enabled_test_strip() -> crate::strip::StripConfig {
        crate::strip::StripConfig {
            enabled: true,
            ..Default::default()
        }
    }

    fn reset_step(tag: &str, cwd: PathBuf, sig: &str, copy_from: Option<PathBuf>) -> Step {
        Step {
            tag: tag.to_owned(),
            dep: None,
            cwd,
            copy_from,
            commands: Vec::new(),
            labels: Vec::new(),
            env: BTreeMap::new(),
            artifacts: Vec::new(),
            sig: sig.to_owned(),
            log: PathBuf::from("/tmp/unused.log"),
            reuse: None,
            after: Vec::new(),
            exclusive: false,
            jobserver: phprt_build::JobserverUse::default(),
        }
    }

    #[test]
    fn stale_non_dep_workdir_is_removed_and_reprepared() {
        let root = std::env::temp_dir().join(format!("phprt-reset-workdir-{}", std::process::id()));
        let _ = fs::remove_dir_all(&root);
        fs::create_dir_all(&root).unwrap();

        // 有源码包：签名变化时调用重新解压；签名一致时不动。
        let source_work = root.join("source-work");
        fs::create_dir_all(&source_work).unwrap();
        fs::write(source_work.join(".phprt-sig"), "old\n").unwrap();
        fs::write(source_work.join("OLD"), b"x").unwrap();
        let fresh_work = root.join("fresh-work");
        fs::create_dir_all(&fresh_work).unwrap();
        fs::write(
            fresh_work.join(".phprt-sig"),
            format!("{}\n", sig_hash("same")),
        )
        .unwrap();
        fs::write(fresh_work.join("KEEP"), b"keep").unwrap();
        let source = Source {
            label: "product".into(),
            name: "demo".into(),
            version: "1".into(),
            url: "https://example.com/demo-1.tar.gz".into(),
            sha256: String::new(),
            archive: root.join("demo.tar.gz"),
            unpack: source_work.clone(),
            unpack_display: "source-work".into(),
            rebuild_fresh: false,
        };

        // 无源码包：删掉旧目录后建空目录。
        let empty_work = root.join("empty-work");
        fs::create_dir_all(&empty_work).unwrap();
        fs::write(empty_work.join(".phprt-sig"), "old\n").unwrap();
        fs::write(empty_work.join("OLD"), b"x").unwrap();

        // bundled 组件：删掉旧目录后留给执行器从 copy_from 复制。
        let bundled_work = root.join("bundled-work");
        fs::create_dir_all(&bundled_work).unwrap();
        fs::write(bundled_work.join(".phprt-sig"), "old\n").unwrap();
        fs::write(bundled_work.join("OLD"), b"x").unwrap();
        let product_source = root.join("product-source");
        fs::create_dir_all(&product_source).unwrap();

        let steps = vec![
            reset_step("[product] demo 1", source_work.clone(), "new", None),
            reset_step("[product] fresh 1", fresh_work.clone(), "same", None),
            reset_step("[product] empty 1", empty_work.clone(), "new", None),
            reset_step(
                "[component] bundled 1",
                bundled_work.clone(),
                "new",
                Some(product_source),
            ),
        ];
        let mut extracted = Vec::new();
        reset_stale_workdirs(&steps, &[source], |source| {
            extracted.push(source.name.clone());
            fs::remove_dir_all(&source.unpack).unwrap();
            fs::create_dir_all(&source.unpack).unwrap();
            fs::write(source.unpack.join("FRESH"), b"fresh").unwrap();
            Ok(())
        })
        .unwrap();

        assert_eq!(extracted, ["demo"]);
        assert!(!source_work.join("OLD").exists());
        assert!(source_work.join("FRESH").exists());
        assert!(fresh_work.join("KEEP").exists());
        assert!(!empty_work.join("OLD").exists());
        assert!(empty_work.is_dir());
        assert!(!bundled_work.exists(), "bundled 组件应等执行器重新拷贝");

        let _ = fs::remove_dir_all(&root);
    }

    use crate::recipe::{Profile, ProfileMode};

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

    fn autoconf_flow(configure: &[&str]) -> Option<crate::flow::BuildFlow> {
        Some(crate::flow::BuildFlow::Autoconf(
            crate::flow::AutoconfFlow {
                script: "./configure".into(),
                configure: configure.iter().map(|s| s.to_string()).collect(),
                make: vec!["make".into(), "make install".into()],
                shared: Some(crate::flow::BuildType::default()),
                static_: Some(crate::flow::BuildType::default()),
            },
        ))
    }

    fn dep(name: &str, needs: &[&str]) -> Target {
        Target {
            prebuilt: false,
            kind: Kind::Dep,
            name: name.into(),
            version: "1".into(),
            url: format!("https://example.com/{name}.tar.gz"),
            needs: needs
                .iter()
                .map(|s| crate::recipe::Need::from(*s))
                .collect(),
            build: autoconf_flow(&["--prefix={prefix}"]),
            ..blank()
        }
    }

    #[test]
    fn feature_verify_commands_run_after_install() {
        let tree = Path::new("/tmp");
        let mut product = blank();
        product.feature_verify = vec!["test -d {tree}".to_owned()];
        verify_feature_commands(&product, tree).unwrap();

        product.feature_verify = vec!["test -e {tree}/phprt-no-such-file".to_owned()];
        let err = verify_feature_commands(&product, tree)
            .unwrap_err()
            .to_string();
        assert!(err.contains("test -e /tmp/phprt-no-such-file"), "{err}");
    }

    #[test]
    fn meson_compile_is_a_build_step() {
        let label = |line: &str| dep_cmd_label(&Cmd::Shell(line.into()));
        assert_eq!(label("meson compile -C /b/meson-build"), "build");
        assert_eq!(
            label("meson install -C /b/meson-build --no-rebuild"),
            "install"
        );
        assert_eq!(label("meson setup x"), "meson");
        assert_eq!(label("cmake --build /b"), "build");
    }

    #[test]
    fn step_tag_shows_the_provider_package() {
        let mut target = dep("jpeg", &[]);
        target.package = "libjpeg-turbo".into();
        target.version = "3.1.4.1".into();
        assert_eq!(step_tag(&target), "[deps] jpeg (libjpeg-turbo) 3.1.4.1");

        let mut zlib = dep("zlib", &[]);
        zlib.package = "zlib-ng-compat".into();
        zlib.version = "2.3.3".into();
        assert_eq!(step_tag(&zlib), "[deps] zlib (zlib-ng-compat) 2.3.3");

        let plain = dep("openssl", &[]);
        assert_eq!(step_tag(&plain), "[deps] openssl 1");
    }

    #[test]
    fn schedule_steps_follows_dep_feature_needs() {
        let magick = dep("imagemagick", &[]);
        let mut vips = dep("libvips", &[]);
        vips.features.insert(
            "magick".into(),
            crate::recipe::Feature {
                needs: vec![crate::recipe::Need::from("imagemagick")],
                ..Default::default()
            },
        );
        let targets = [&magick, &vips];
        let new_steps = || -> Vec<Step> {
            (0..2)
                .map(|i| reset_step(&format!("s{i}"), PathBuf::from("/nonexistent"), "", None))
                .collect()
        };
        let mut steps = new_steps();
        schedule_steps(None, &BTreeMap::new(), &targets, &mut steps);
        assert!(steps[1].after.is_empty(), "没选 magick 不等 imagemagick");
        let features = BTreeMap::from([("libvips".to_owned(), vec!["magick".to_owned()])]);
        let mut steps = new_steps();
        schedule_steps(None, &features, &targets, &mut steps);
        assert_eq!(steps[1].after, [0], "选了 magick 要等 imagemagick");
    }

    #[test]
    fn schedule_steps_links_tools_deps_product_and_components() {
        let spec = |name: &str| crate::recipe::ToolSpec {
            name: name.to_owned(),
            min: String::new(),
            max: String::new(),
            probe: vec!["version".into()],
            feature_checks: Vec::new(),
            features: Vec::new(),
        };
        let go = Target {
            kind: Kind::Tool,
            name: "go".into(),
            ..blank()
        };
        let xcaddy = Target {
            kind: Kind::Tool,
            name: "xcaddy".into(),
            tools: vec![spec("go")],
            ..blank()
        };
        let zlib = dep("zlib", &[]);
        let curl = dep("libcurl", &["zlib"]);
        let product = Target {
            kind: Kind::Product,
            name: "php".into(),
            ..blank()
        };
        let ext = external("redis", &[], &[]);
        let targets = [&go, &xcaddy, &zlib, &curl, &product, &ext];
        let mut steps: Vec<Step> = (0..targets.len())
            .map(|i| reset_step(&format!("s{i}"), PathBuf::from("/nonexistent"), "", None))
            .collect();
        schedule_steps(None, &BTreeMap::new(), &targets, &mut steps);
        let after: Vec<Vec<usize>> = steps.iter().map(|s| s.after.clone()).collect();
        assert_eq!(after[0], Vec::<usize>::new(), "go 没有前置");
        assert_eq!(after[1], [0], "xcaddy 等 go");
        assert_eq!(after[2], Vec::<usize>::new());
        assert_eq!(after[3], [2], "libcurl 等 zlib");
        assert_eq!(after[4], [0, 1, 2, 3], "产品等所有工具和 dep");
        assert_eq!(after[5], [0, 1, 4], "扩展等工具和产品");
        assert!(steps[4].exclusive);
        assert!(!steps.iter().enumerate().any(|(i, s)| i != 4 && s.exclusive));
    }

    fn bundled(name: &str, needs: &[&str], tools: &[&str]) -> Target {
        Target {
            prebuilt: false,
            kind: Kind::Component,
            name: name.into(),
            product: "php".into(),
            source: "bundled".into(),
            modes: vec!["static".into(), "shared".into()],
            default_mode: "static".into(),
            needs: needs
                .iter()
                .map(|s| crate::recipe::Need::from(*s))
                .collect(),
            tools: tools
                .iter()
                .map(|s| crate::recipe::ToolSpec {
                    name: (*s).to_owned(),
                    min: String::new(),
                    max: String::new(),
                    probe: vec!["--version".into()],
                    feature_checks: Vec::new(),
                    features: Vec::new(),
                })
                .collect(),
            modules: vec![name.into()],
            ini: format!("20-{name}.ini"),
            ..blank()
        }
    }

    fn external(name: &str, needs: &[&str], tools: &[&str]) -> Target {
        Target {
            prebuilt: false,
            kind: Kind::Component,
            name: name.into(),
            product: "php".into(),
            source: "external".into(),
            modes: vec!["shared".into()],
            default_mode: "shared".into(),
            version: "1.0".into(),
            url: format!("https://pecl.php.net/get/{name}-1.0.tgz"),
            needs: needs
                .iter()
                .map(|s| crate::recipe::Need::from(*s))
                .collect(),
            tools: tools
                .iter()
                .map(|s| crate::recipe::ToolSpec {
                    name: (*s).to_owned(),
                    min: String::new(),
                    max: String::new(),
                    probe: vec!["--version".into()],
                    feature_checks: Vec::new(),
                    features: Vec::new(),
                })
                .collect(),
            modules: vec![name.into()],
            ini: format!("20-{name}.ini"),
            ..blank()
        }
    }

    fn profile() -> Profile {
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
        profile.defaults.insert("external".into(), "shared".into());
        profile
    }

    fn product(components: &[&str]) -> Target {
        Target {
            prebuilt: false,
            kind: Kind::Product,
            name: "php".into(),
            version: "8.5.12".into(),
            url: "https://example.com/php.tar.gz".into(),
            series: "8.5".into(),
            bundled: vec!["curl".into()],
            components: components.iter().map(|s| s.to_string()).collect(),
            profile: profile(),
            domain: Some(serde_json::json!({"sapi": {}})),
            build: autoconf_flow(&["--prefix={tree}"]),
            ..blank()
        }
    }

    fn fixture() -> Registry {
        Registry::from_targets(vec![
            dep("openssl", &[]),
            dep("libcurl", &["openssl"]),
            dep("pcre2", &[]),
            dep("autoconf", &[]),
            bundled("curl", &["libcurl"], &[]),
            external("swoole", &["pcre2"], &["autoconf"]),
            product(&["curl", "swoole"]),
        ])
        .unwrap()
    }

    #[test]
    fn build_env_has_no_ld_library_path() {
        let env = build_env("/tree", &[], &[]);
        assert!(!env.contains_key("LD_LIBRARY_PATH"));
        assert!(!env.contains_key("PHP_AUTOCONF"));
        assert!(!env.contains_key("PHP_AUTOHEADER"));
        assert_eq!(env["LDFLAGS"], "");
    }

    #[test]
    fn component_runtime_rpath_append_without_duplicates() {
        let mut env = build_env("/tree", &[PathBuf::from("/deps/libffi")], &[]);
        append_runtime_rpath(&mut env, &[PathBuf::from("/deps/libffi")]);
        append_runtime_rpath(&mut env, &[PathBuf::from("/deps/bzip2")]);
        let ldflags = &env["LDFLAGS"];
        assert_eq!(ldflags.matches("-rpath").count(), 1, "{ldflags}");
        assert_eq!(
            ldflags,
            "-L/deps/libffi/lib -Wl,--disable-new-dtags -Wl,-rpath,\
             /deps/libffi/lib:/deps/libffi/lib64:/deps/bzip2/lib:/deps/bzip2/lib64"
        );
    }

    #[test]
    fn build_env_rpath_follows_link_dirs() {
        let deps = vec![PathBuf::from("/deps/zlib"), PathBuf::from("/deps/openssl")];
        let env = build_env("/tree", &deps, &[]);
        assert_eq!(
            env["LDFLAGS"],
            "-L/deps/zlib/lib -L/deps/openssl/lib \
             -Wl,--disable-new-dtags -Wl,-rpath,\
             /deps/zlib/lib:/deps/zlib/lib64:/deps/openssl/lib:/deps/openssl/lib64"
        );
    }

    #[test]
    fn cmake_linker_flags_keep_recipe_value() {
        let flags = "-Wl,--disable-new-dtags,-rpath,/deps/zlib/lib";
        let mut plan = crate::flow::FlowPlan {
            prepare: Vec::new(),
            configure: Some(Cmd::Program {
                program: "cmake".to_owned(),
                args: vec!["-DCMAKE_EXE_LINKER_FLAGS=-L/x".to_owned()],
            }),
            commands: Vec::new(),
        };
        append_cmake_linker_flags(&mut plan, flags).unwrap();
        let Some(Cmd::Program { args, .. }) = &plan.configure else {
            panic!("expected cmake configure");
        };
        assert_eq!(
            args,
            &[
                format!("-DCMAKE_EXE_LINKER_FLAGS=-L/x {flags}"),
                format!("-DCMAKE_SHARED_LINKER_FLAGS={flags}"),
                format!("-DCMAKE_MODULE_LINKER_FLAGS={flags}"),
            ]
        );
    }

    #[test]
    fn tool_prefixes_are_absolute_in_build_env() {
        // `--root` 默认是 `.`，解析出的工具前缀是相对的；子进程在解压目录里跑，
        // PATH 里必须是绝对路径，否则 phpize 找不到 autoconf。
        let tools = vec![PathBuf::from("./build/tools/autoconf-2.72")];
        let env = build_env("/tree", &[], &tools);
        let entries: Vec<&str> = env["PATH"].split(':').collect();
        assert_eq!(entries[0], "/tree/bin");
        let autoconf = &entries[1];
        assert!(Path::new(autoconf).is_absolute(), "{autoconf}");
        assert!(
            autoconf.ends_with("build/tools/autoconf-2.72/bin"),
            "{autoconf}"
        );
        assert!(!autoconf.contains("/./"), "{autoconf}");

        let env = tool_build_env(&tools);
        let entry = env["PATH"].split(':').next().unwrap();
        assert!(Path::new(entry).is_absolute(), "{entry}");
        assert!(entry.ends_with("build/tools/autoconf-2.72/bin"), "{entry}");
    }

    #[test]
    fn signature_env_has_no_host_values() {
        let env = build_env("/tree", &[], &[]);
        assert_eq!(env["PATH"], "/tree/bin");
        assert_eq!(env["CFLAGS"], "-O2");
        assert_eq!(env["CXXFLAGS"], "-O2");
        assert_eq!(env["CPPFLAGS"], "");
        assert_eq!(env["LDFLAGS"], "");
        // 并行度是机器属性，不进签名：换机器、改 parallel 都不触发重编。
        assert!(!env.contains_key("MAKEFLAGS"));
        assert!(!env.contains_key("CMAKE_BUILD_PARALLEL_LEVEL"));
    }

    #[test]
    fn static_deps_compile_with_pic() {
        let mut env = build_env("/tree", &[], &[]);
        add_static_pic(&mut env, Variant::Static);
        assert_eq!(env["CFLAGS"], "-O2 -fPIC");
        assert_eq!(env["CXXFLAGS"], "-O2 -fPIC");

        let mut env = build_env("/tree", &[], &[]);
        add_static_pic(&mut env, Variant::Shared);
        assert_eq!(env["CFLAGS"], "-O2");
        assert_eq!(env["CXXFLAGS"], "-O2");
    }

    #[test]
    fn host_env_is_added_for_execution_only() {
        let mut env = build_env("/tree", &[], &[]);
        let host = HostEnv {
            path: Some("/host/bin".into()),
            cflags: Some("-march=native".into()),
            cxxflags: Some("-fPIC".into()),
            cppflags: Some("-DHOST".into()),
            ldflags: Some("-L/host/lib".into()),
        };
        add_host_env(&mut env, &host, 4);
        assert_eq!(env["MAKEFLAGS"], "-j4");
        assert_eq!(env["CMAKE_BUILD_PARALLEL_LEVEL"], "4");
        assert_eq!(env["CFLAGS"], "-march=native -O2");
        assert_eq!(env["CXXFLAGS"], "-fPIC -O2");
        assert_eq!(env["CPPFLAGS"], "-DHOST");
        assert_eq!(env["LDFLAGS"], "-L/host/lib");
        assert_eq!(env["PATH"], "/tree/bin:/host/bin");

        let deps = vec![PathBuf::from("/deps/zlib")];
        let mut env = build_env("/tree", &deps, &[]);
        add_host_env(&mut env, &host, 4);
        assert_eq!(env["CPPFLAGS"], "-I/deps/zlib/include -DHOST");
    }

    #[test]
    fn sccache_wraps_cc_and_cxx_only_for_execution() {
        let mut env = build_env("/tree", &[], &[]);
        let before = env.clone();
        Sccache {
            cc: "gcc".to_owned(),
            cxx: Some("g++".to_owned()),
        }
        .apply(&mut env);
        assert_eq!(env["CC"], "sccache gcc");
        assert_eq!(env["CXX"], "sccache g++");
        for (key, value) in before.iter() {
            if key == "CC" || key == "CXX" {
                continue;
            }
            assert_eq!(env.get(key), Some(value), "{key} 只应在执行时追加");
        }
        assert_eq!(env.len(), before.len() + 2);
    }

    #[test]
    fn sccache_uses_launcher_for_cmake_instead_of_cc_env() {
        let mut commands = vec![Cmd::Program {
            program: "cmake".to_owned(),
            args: vec!["-S".to_owned(), "/src".to_owned()],
        }];
        Sccache {
            cc: "gcc".to_owned(),
            cxx: Some("g++".to_owned()),
        }
        .apply_launcher(&mut commands);
        let Cmd::Program { args, .. } = &commands[0] else {
            panic!("expected cmake program");
        };
        assert!(args.contains(&"-DCMAKE_C_COMPILER_LAUNCHER=sccache".to_owned()));
        assert!(args.contains(&"-DCMAKE_CXX_COMPILER_LAUNCHER=sccache".to_owned()));
    }

    #[test]
    fn sccache_keeps_existing_values_and_skips_rewrap() {
        let mut env = BTreeMap::new();
        env.insert("CC".to_owned(), "clang".to_owned());
        Sccache {
            cc: "gcc".to_owned(),
            cxx: None,
        }
        .apply(&mut env);
        assert_eq!(env["CC"], "sccache clang");
        assert!(!env.contains_key("CXX"));

        for wrapped in ["sccache gcc", "/usr/bin/sccache clang"] {
            let mut env = BTreeMap::new();
            env.insert("CC".to_owned(), wrapped.to_owned());
            Sccache {
                cc: "gcc".to_owned(),
                cxx: None,
            }
            .apply(&mut env);
            assert_eq!(env["CC"], wrapped);
        }
    }

    #[test]
    fn clean_missing_rpaths_removes_nonexistent_entries_in_tree() {
        let root = std::env::temp_dir().join(format!("phprt-clean-rpath-{}", std::process::id()));
        let _ = fs::remove_dir_all(&root);
        let libdir = root.join("lib");
        fs::create_dir_all(&libdir).unwrap();
        let src = root.join("demo.c");
        fs::write(&src, "int demo(void){return 0;}\n").unwrap();
        let lib = libdir.join("libdemo.so.1.0");
        let status = std::process::Command::new("cc")
            .args([
                "-shared",
                "-fPIC",
                "-Wl,--disable-new-dtags",
                "-Wl,-rpath,$ORIGIN/../lib:/nonexistent/phprt/x:/usr/lib",
                "-o",
            ])
            .arg(&lib)
            .arg(&src)
            .status()
            .unwrap();
        assert!(status.success());
        let changed = clean_missing_rpaths(&root).unwrap();
        assert_eq!(changed, ["lib/libdemo.so.1.0"]);
        assert_eq!(
            crate::elf::read(&lib).unwrap().rpath,
            ["$ORIGIN/../lib", "/usr/lib"]
        );
        assert!(clean_missing_rpaths(&root).unwrap().is_empty());
        let _ = fs::remove_dir_all(&root);
    }

    #[test]
    fn deploy_runtime_data_copies_merges_and_cleans() {
        let root = std::env::temp_dir().join(format!("phprt-runtime-data-{}", std::process::id()));
        let _ = fs::remove_dir_all(&root);
        let tree = root.join("tree");
        fs::create_dir_all(&tree).unwrap();
        let core = root.join("core");
        let cache = root.join("cache");
        fs::create_dir_all(core.join("share/lua/5.1/resty/core")).unwrap();
        fs::create_dir_all(cache.join("share/lua/5.1/resty/lrucache")).unwrap();
        fs::write(core.join("share/lua/5.1/resty/core.lua"), "core").unwrap();
        fs::write(core.join("share/lua/5.1/resty/core/a.lua"), "a").unwrap();
        fs::write(cache.join("share/lua/5.1/resty/lrucache.lua"), "lru").unwrap();

        let script = || {
            Some(crate::flow::BuildFlow::Script(crate::flow::ScriptFlow {
                configure: vec![],
                make: vec!["true".into()],
                shared: None,
                static_: None,
            }))
        };
        let mut a = dep("core", &[]);
        a.name = "lua-resty-core".into();
        a.build = script();
        a.runtime_dirs = vec!["share/lua/5.1".into()];
        let mut b = dep("cache", &[]);
        b.name = "lua-resty-lrucache".into();
        b.build = script();
        b.runtime_dirs = vec!["share/lua/5.1".into()];
        let reg = Registry::from_targets(vec![a, b]).unwrap();

        let requests: Requests = BTreeMap::from([
            (
                "lua-resty-core".to_owned(),
                BTreeMap::from([(None, "test".to_owned())]),
            ),
            (
                "lua-resty-lrucache".to_owned(),
                BTreeMap::from([(None, "test".to_owned())]),
            ),
        ]);
        let entry = |prefix: PathBuf| DepEntry {
            package: String::new(),
            version: "1".into(),
            prefix,
            build_id: "id".into(),
            record: String::new(),
        };
        let deps: BTreeMap<DepKey, DepEntry> = BTreeMap::from([
            (("lua-resty-core".to_owned(), None), entry(core.clone())),
            (
                ("lua-resty-lrucache".to_owned(), None),
                entry(cache.clone()),
            ),
        ]);
        let runtime: BTreeSet<String> = ["lua-resty-core", "lua-resty-lrucache"]
            .iter()
            .map(|name| (*name).to_owned())
            .collect();
        let empty = BTreeSet::new();
        deploy_runtime_data(&reg, &requests, &tree, &deps, &runtime, &empty).unwrap();

        let lua = tree.join("share/lua/5.1");
        assert_eq!(
            fs::read_to_string(lua.join("resty/core.lua")).unwrap(),
            "core"
        );
        assert_eq!(
            fs::read_to_string(lua.join("resty/core/a.lua")).unwrap(),
            "a"
        );
        assert_eq!(
            fs::read_to_string(lua.join("resty/lrucache.lua")).unwrap(),
            "lru"
        );
        let manifest = tree.join(".phprt-files.json");
        let dirs: Vec<String> =
            serde_json::from_str(&fs::read_to_string(&manifest).unwrap()).unwrap();
        assert_eq!(dirs, ["share/lua/5.1"]);

        // 再装一次只留下当前闭包：旧目录里的文件先清掉，不残留 lrucache。
        let only_core: BTreeSet<String> =
            ["lua-resty-core"].iter().map(|s| (*s).to_owned()).collect();
        deploy_runtime_data(&reg, &requests, &tree, &deps, &only_core, &empty).unwrap();
        assert!(lua.join("resty/core.lua").is_file());
        assert!(!lua.join("resty/lrucache.lua").exists());

        // 闭包里没有声明 runtime_dirs 的依赖：目录和清单都清掉。
        deploy_runtime_data(&reg, &requests, &tree, &deps, &BTreeSet::new(), &empty).unwrap();
        assert!(!tree.join("share/lua/5.1").exists());
        assert!(!manifest.exists());
        let _ = fs::remove_dir_all(&root);
    }

    #[test]
    fn deploy_runtime_data_reports_conflicting_files_with_both_packages() {
        let root =
            std::env::temp_dir().join(format!("phprt-runtime-conflict-{}", std::process::id()));
        let _ = fs::remove_dir_all(&root);
        let tree = root.join("tree");
        fs::create_dir_all(&tree).unwrap();
        let a_dir = root.join("a");
        let b_dir = root.join("b");
        for (dir, content) in [(&a_dir, "one"), (&b_dir, "two")] {
            fs::create_dir_all(dir.join("share/lua/5.1")).unwrap();
            fs::write(dir.join("share/lua/5.1/resty.lua"), content).unwrap();
        }
        let script = || {
            Some(crate::flow::BuildFlow::Script(crate::flow::ScriptFlow {
                configure: vec![],
                make: vec!["true".into()],
                shared: None,
                static_: None,
            }))
        };
        let mut a = dep("a", &[]);
        a.build = script();
        a.runtime_dirs = vec!["share/lua/5.1".into()];
        let mut b = dep("b", &[]);
        b.build = script();
        b.runtime_dirs = vec!["share/lua/5.1".into()];
        let name = |t: &mut Target, n: &str| {
            t.name = n.to_owned();
        };
        name(&mut a, "lua-a");
        name(&mut b, "lua-b");
        let reg = Registry::from_targets(vec![a, b]).unwrap();
        let requests: Requests = BTreeMap::from([
            ("lua-a".to_owned(), BTreeMap::from([(None, "t".to_owned())])),
            ("lua-b".to_owned(), BTreeMap::from([(None, "t".to_owned())])),
        ]);
        let entry = |prefix: PathBuf| DepEntry {
            package: String::new(),
            version: "1".into(),
            prefix,
            build_id: "id".into(),
            record: String::new(),
        };
        let deps: BTreeMap<DepKey, DepEntry> = BTreeMap::from([
            (("lua-a".to_owned(), None), entry(a_dir)),
            (("lua-b".to_owned(), None), entry(b_dir)),
        ]);
        let runtime: BTreeSet<String> =
            ["lua-a", "lua-b"].iter().map(|s| (*s).to_owned()).collect();
        let err = deploy_runtime_data(&reg, &requests, &tree, &deps, &runtime, &BTreeSet::new())
            .unwrap_err()
            .to_string();
        assert!(err.contains("lua-a"), "{err}");
        assert!(err.contains("lua-b"), "{err}");
        let _ = fs::remove_dir_all(&root);
    }

    #[test]
    fn runtime_deps_follow_needs_but_not_tools() {
        let reg = fixture();
        let sel = Selection::default();
        let features = BTreeMap::new();
        let order: Vec<&Target> = [
            "dep:openssl",
            "dep:libcurl",
            "dep:pcre2",
            "dep:autoconf",
            "component:swoole",
            "product:php@8.5.12",
        ]
        .iter()
        .map(|id| reg.get(id).unwrap())
        .collect();

        let runtime = runtime_deps(&reg, &sel, &features, &order).unwrap();
        let expected: BTreeSet<String> = ["libcurl", "openssl", "pcre2"]
            .iter()
            .map(|name| (*name).to_owned())
            .collect();
        assert_eq!(runtime, expected);
        assert!(order.iter().any(|target| target.name == "autoconf"));
        assert!(!runtime.contains("autoconf"));
    }

    #[test]
    fn runtime_deps_include_enabled_feature_needs_and_transitive_deps() {
        let mut curl = external("curl", &[], &[]);
        curl.features.insert(
            "ssl".into(),
            crate::recipe::Feature {
                needs: vec!["libssl".into()],
                ..Default::default()
            },
        );
        let mut prod = product(&["curl"]);
        prod.bundled.clear();
        let reg = Registry::from_targets(vec![
            dep("libssl", &["libcrypto"]),
            dep("libcrypto", &[]),
            curl,
            prod,
        ])
        .unwrap();

        let features = BTreeMap::new();
        let order: Vec<&Target> = [
            "dep:libssl",
            "dep:libcrypto",
            "component:curl",
            "product:php@8.5.12",
        ]
        .iter()
        .map(|id| reg.get(id).unwrap())
        .collect();

        let mut enabled = Selection::default();
        let spec = crate::recipe::ComponentSpec {
            features: Some(["ssl".to_owned()].into_iter().collect()),
            ..Default::default()
        };
        enabled.per_component.insert("curl".into(), spec);

        let runtime = runtime_deps(&reg, &enabled, &features, &order).unwrap();
        let expected: BTreeSet<String> = ["libcrypto", "libssl"]
            .iter()
            .map(|name| (*name).to_owned())
            .collect();
        assert_eq!(runtime, expected);

        // 没有选中 feature 时，feature 的 needs 不进运行时闭包。
        let runtime = runtime_deps(&reg, &Selection::default(), &features, &order).unwrap();
        assert!(runtime.is_empty(), "{runtime:?}");
    }

    #[test]
    fn dep_used_as_tool_and_need_is_deployed() {
        let mut prod = product(&["swoole", "build-helper"]);
        prod.bundled.clear();
        let reg = Registry::from_targets(vec![
            dep("autoconf", &[]),
            dep("pcre2", &[]),
            external("swoole", &["pcre2"], &["autoconf"]),
            external("build-helper", &["autoconf"], &[]),
            prod,
        ])
        .unwrap();
        let sel = Selection::default();
        let features = BTreeMap::new();
        let order: Vec<&Target> = [
            "dep:autoconf",
            "dep:pcre2",
            "component:swoole",
            "component:build-helper",
            "product:php@8.5.12",
        ]
        .iter()
        .map(|id| reg.get(id).unwrap())
        .collect();

        let runtime = runtime_deps(&reg, &sel, &features, &order).unwrap();
        assert!(runtime.contains("autoconf"), "{runtime:?}");
        assert!(runtime.contains("pcre2"), "{runtime:?}");
    }

    #[test]
    fn deploy_libs_copies_runtime_deps_but_not_build_tools() {
        let root = std::env::temp_dir().join(format!("phprt-deploy-libs-{}", std::process::id()));
        let _ = fs::remove_dir_all(&root);
        let tree = root.join("tree");
        let opt = root.join("opt");
        let demo_prefix = opt.join("demo-1/demo-id");
        let runtime_lib = demo_prefix.join("lib");
        fs::create_dir_all(&runtime_lib).unwrap();

        let source = root.join("demo.c");
        fs::write(&source, "int demo(void) { return 0; }\n").unwrap();
        let real = runtime_lib.join("libdemo.so.1.0");
        let status = Command::new("cc")
            .args(["-shared", "-fPIC", "-Wl,-soname,libdemo.so.1", "-o"])
            .arg(&real)
            .arg(&source)
            .status()
            .unwrap();
        assert!(status.success());
        std::os::unix::fs::symlink("libdemo.so.1.0", runtime_lib.join("libdemo.so.1")).unwrap();
        std::os::unix::fs::symlink("libdemo.so.1", runtime_lib.join("libdemo.so")).unwrap();

        let tool_lib = opt.join("toolonly-1/tool-id/lib");
        fs::create_dir_all(&tool_lib).unwrap();
        fs::write(tool_lib.join("libtoolonly.so"), b"build tool\n").unwrap();

        // 宿主 patchelf 版本不满足时，tools 解析会回落到 build/tools 里自建的版本。
        // 这里用一个假的 built patchelf，测试不依赖宿主机装没装 patchelf。
        let built_patchelf = root.join("build/tools/patchelf-0.18/bin/patchelf");
        fs::create_dir_all(built_patchelf.parent().unwrap()).unwrap();
        fs::write(
            &built_patchelf,
            "#!/bin/sh\nprintf '%s\\n' \"$@\" > \"$0.args\"\n",
        )
        .unwrap();
        {
            use std::os::unix::fs::PermissionsExt;
            fs::set_permissions(&built_patchelf, fs::Permissions::from_mode(0o755)).unwrap();
        }

        let mut prod = product(&["sample"]);
        prod.profile.runtime.lib_dir = "lib/phprt".into();
        prod.bundled.clear();
        let reg = Registry::from_targets(vec![
            dep("demo", &[]),
            dep("toolonly", &[]),
            external("sample", &["demo"], &["toolonly"]),
            prod,
        ])
        .unwrap();
        let order: Vec<&Target> = [
            "dep:demo",
            "dep:toolonly",
            "component:sample",
            "product:php@8.5.12",
        ]
        .iter()
        .map(|id| reg.get(id).unwrap())
        .collect();

        let mut requests = Requests::new();
        for name in ["demo", "toolonly"] {
            requests
                .entry(name.to_owned())
                .or_default()
                .insert(Some(Variant::Shared), "测试".to_owned());
        }
        let deps: BTreeMap<DepKey, DepEntry> = [
            (
                ("demo".to_owned(), Some(Variant::Shared)),
                DepEntry {
                    package: "demo".to_owned(),
                    version: "1".to_owned(),
                    prefix: demo_prefix.clone(),
                    build_id: "demo-id".to_owned(),
                    record: String::new(),
                },
            ),
            (
                ("toolonly".to_owned(), Some(Variant::Shared)),
                DepEntry {
                    package: "toolonly".to_owned(),
                    version: "1".to_owned(),
                    prefix: opt.join("toolonly-1/tool-id"),
                    build_id: "tool-id".to_owned(),
                    record: String::new(),
                },
            ),
        ]
        .into_iter()
        .collect();

        deploy_libs(
            &reg,
            &Selection::default(),
            &BTreeMap::new(),
            reg.get("product:php@8.5.12").unwrap(),
            &order,
            &requests,
            &tree,
            &deps,
            Some(&built_patchelf),
            DependencyLayout::ProductLocal,
            &BTreeSet::new(),
            &[],
            &opt,
        )
        .unwrap();

        let flat = tree.join("lib/phprt");
        assert!(flat.join("libdemo.so.1.0").is_file());
        assert_eq!(
            fs::read_link(flat.join("libdemo.so")).unwrap(),
            Path::new("libdemo.so.1")
        );
        assert_eq!(
            fs::read_link(flat.join("libdemo.so.1")).unwrap(),
            Path::new("libdemo.so.1.0")
        );
        assert!(!flat.join("libtoolonly.so").exists());

        // 确认实际调用的是解析到的 built patchelf，而不是 PATH 里的同名命令。
        let args = fs::read_to_string(built_patchelf.with_extension("args")).unwrap();
        assert_eq!(
            args.lines().collect::<Vec<_>>(),
            [
                "--set-rpath",
                "$ORIGIN",
                "--force-rpath",
                flat.join("libdemo.so.1.0").to_str().unwrap(),
            ]
        );

        // 产品自管依赖从复制里排除，只留下空目录。
        deploy_libs(
            &reg,
            &Selection::default(),
            &BTreeMap::new(),
            reg.get("product:php@8.5.12").unwrap(),
            &order,
            &requests,
            &tree,
            &deps,
            Some(&built_patchelf),
            DependencyLayout::ProductLocal,
            &BTreeSet::from(["demo".to_owned()]),
            &[],
            &opt,
        )
        .unwrap();
        assert!(flat.is_dir());
        assert!(!flat.join("libdemo.so.1.0").exists());

        // shared-opt 不复制，并删掉旧的 lib/phprt。
        deploy_libs(
            &reg,
            &Selection::default(),
            &BTreeMap::new(),
            reg.get("product:php@8.5.12").unwrap(),
            &order,
            &requests,
            &tree,
            &deps,
            Some(&built_patchelf),
            DependencyLayout::SharedOpt,
            &BTreeSet::new(),
            &[],
            &opt,
        )
        .unwrap();
        assert!(!flat.exists());

        fs::remove_dir_all(&root).unwrap();
    }

    /// 复现 libwebp → libsharpyuv：入口 NEEDED libdemo，libdemo NEEDED libleaf。
    /// libleaf 没被复制时审计必须报错；复制后必须通过。
    #[test]
    fn audit_catches_transitive_library_missing_from_copy() {
        let root = std::env::temp_dir().join(format!("phprt-audit-chain-{}", std::process::id()));
        let _ = fs::remove_dir_all(&root);
        let tree = root.join("tree");
        let demo_prefix = root.join("opt/demo-1/demo-id");
        let demo_lib = demo_prefix.join("lib");
        fs::create_dir_all(&demo_lib).unwrap();
        fs::create_dir_all(tree.join("bin")).unwrap();
        fs::create_dir_all(tree.join("lib/phprt")).unwrap();

        let leaf_src = root.join("leaf.c");
        fs::write(&leaf_src, "int leaf(void){return 0;}\n").unwrap();
        let leaf = demo_lib.join("libleaf.so.0.1.2");
        let status = std::process::Command::new("cc")
            .args(["-shared", "-fPIC", "-Wl,-soname,libleaf.so.0", "-o"])
            .arg(&leaf)
            .arg(&leaf_src)
            .status()
            .unwrap();
        assert!(status.success());
        std::os::unix::fs::symlink("libleaf.so.0.1.2", demo_lib.join("libleaf.so.0")).unwrap();
        std::os::unix::fs::symlink("libleaf.so.0", demo_lib.join("libleaf.so")).unwrap();

        let demo_src = root.join("demo.c");
        fs::write(
            &demo_src,
            "extern int leaf(void); int demo(void){return leaf();}\n",
        )
        .unwrap();
        let demo = demo_lib.join("libdemo.so.1.0");
        let status = std::process::Command::new("cc")
            .args(["-shared", "-fPIC", "-Wl,-soname,libdemo.so.1", "-o"])
            .arg(&demo)
            .arg(&demo_src)
            .arg(&leaf)
            .status()
            .unwrap();
        assert!(status.success());
        std::os::unix::fs::symlink("libdemo.so.1.0", demo_lib.join("libdemo.so.1")).unwrap();
        std::os::unix::fs::symlink("libdemo.so.1", demo_lib.join("libdemo.so")).unwrap();

        let app_src = root.join("app.c");
        fs::write(
            &app_src,
            "extern int demo(void); int main(void){return demo();}\n",
        )
        .unwrap();
        let app = tree.join("bin/app");
        let status = std::process::Command::new("cc")
            .args([
                "-o",
                app.to_str().unwrap(),
                app_src.to_str().unwrap(),
                &format!("-L{}", demo_lib.display()),
                "-ldemo",
                "-Wl,--disable-new-dtags,-rpath,$ORIGIN/../lib/phprt:$ORIGIN/../lib",
                &format!("-Wl,-rpath-link,{}", demo_lib.display()),
            ])
            .status()
            .unwrap();
        assert!(status.success());

        // 只复制 libdemo，libleaf 落到 tree/lib（ldd 能找到，但不在预期目录）：
        // 审计必须报“不在预期目录”，不能因为 ldd 没报 not found 就放过。
        let flat = tree.join("lib/phprt");
        fs::copy(&demo, flat.join("libdemo.so.1.0")).unwrap();
        std::os::unix::fs::symlink("libdemo.so.1.0", flat.join("libdemo.so.1")).unwrap();
        std::os::unix::fs::symlink("libdemo.so.1", flat.join("libdemo.so")).unwrap();
        let elsewhere = tree.join("lib");
        fs::copy(&leaf, elsewhere.join("libleaf.so.0.1.2")).unwrap();
        std::os::unix::fs::symlink("libleaf.so.0.1.2", elsewhere.join("libleaf.so.0")).unwrap();
        std::os::unix::fs::symlink("libleaf.so.0", elsewhere.join("libleaf.so")).unwrap();

        let product = {
            let mut product = product(&[]);
            product.profile.runtime.lib_dir = "lib/phprt".into();
            product
        };
        let deps: BTreeMap<DepKey, DepEntry> = BTreeMap::from([(
            ("demo".to_owned(), Some(Variant::Shared)),
            DepEntry {
                package: "demo".to_owned(),
                version: "1".to_owned(),
                prefix: demo_prefix.clone(),
                build_id: "demo-id".to_owned(),
                record: String::new(),
            },
        )]);
        let runtime_deps = vec![RuntimeDep {
            slot: "demo".to_owned(),
            prefix: demo_prefix.clone(),
            artifacts: vec!["lib/libdemo.so".to_owned()],
        }];
        let entries = vec![EntrySpec {
            runtime_lib_dirs: Vec::new(),
            patterns: vec!["bin/app".to_owned()],
            rpath_dirs: vec![demo_prefix.join("lib").display().to_string()],
            runtime_ignore: BTreeSet::new(),
        }];
        let error = audit_runtime(
            &product,
            &[],
            &tree,
            &entries,
            DependencyLayout::ProductLocal,
            &runtime_deps,
            &deps,
            &BTreeSet::new(),
            &root.join("opt"),
            &[],
        )
        .unwrap_err()
        .to_string();
        assert!(error.contains("libleaf"), "{error}");

        // 补上 libleaf 后必须通过。
        fs::copy(&leaf, flat.join("libleaf.so.0.1.2")).unwrap();
        std::os::unix::fs::symlink("libleaf.so.0.1.2", flat.join("libleaf.so.0")).unwrap();
        std::os::unix::fs::symlink("libleaf.so.0", flat.join("libleaf.so")).unwrap();
        audit_runtime(
            &product,
            &[],
            &tree,
            &entries,
            DependencyLayout::ProductLocal,
            &runtime_deps,
            &deps,
            &BTreeSet::new(),
            &root.join("opt"),
            &[],
        )
        .unwrap();
        fs::remove_dir_all(&root).unwrap();
    }

    #[test]
    fn product_local_audit_rejects_opt_rpath() {
        let root =
            std::env::temp_dir().join(format!("phprt-audit-opt-rpath-{}", std::process::id()));
        let _ = fs::remove_dir_all(&root);
        let tree = root.join("tree");
        let opt = root.join("opt");
        let plugin_dir = tree.join("lib/plugin");
        fs::create_dir_all(&plugin_dir).unwrap();
        let source = root.join("plugin.c");
        fs::write(&source, "int plugin(void){return 0;}\n").unwrap();
        let elf = plugin_dir.join("demo.so");
        let opt_lib = opt.join("demo-1/demo-id/lib");
        let status = Command::new("cc")
            .args(["-shared", "-fPIC", "-Wl,--disable-new-dtags"])
            .arg(format!("-Wl,-rpath,{}", opt_lib.display()))
            .arg("-o")
            .arg(&elf)
            .arg(&source)
            .status();
        let Ok(status) = status else {
            return;
        };
        if !status.success() {
            let _ = fs::remove_dir_all(&root);
            return;
        }

        let product = {
            let mut product = product(&[]);
            product.profile.runtime.lib_dir = "lib/phprt".into();
            product
        };
        let error = audit_runtime(
            &product,
            &[],
            &tree,
            &[],
            DependencyLayout::ProductLocal,
            &[],
            &BTreeMap::new(),
            &BTreeSet::new(),
            &opt,
            &[],
        )
        .unwrap_err()
        .to_string();
        assert!(error.contains("lib/plugin/demo.so"), "{error}");
        assert!(error.contains(&opt_lib.display().to_string()), "{error}");

        // shared-opt 的入口 rpath 本来就指向 opt，不做这项检查。
        audit_runtime(
            &product,
            &[],
            &tree,
            &[],
            DependencyLayout::SharedOpt,
            &[],
            &BTreeMap::new(),
            &BTreeSet::new(),
            &opt,
            &[],
        )
        .unwrap();
        let _ = fs::remove_dir_all(&root);
    }

    #[test]
    fn runtime_ignore_skips_only_matching_entry_and_soname() {
        let root =
            std::env::temp_dir().join(format!("phprt-runtime-ignore-{}", std::process::id()));
        let _ = fs::remove_dir_all(&root);
        let tree = root.join("tree");
        let ext_dir = tree.join("lib/php/extensions");
        fs::create_dir_all(&ext_dir).unwrap();
        let swoole = ext_dir.join("swoole.so");
        fs::write(&swoole, b"x").unwrap();
        let other = ext_dir.join("other.so");
        fs::write(&other, b"x").unwrap();
        let entries = vec![EntrySpec {
            runtime_lib_dirs: Vec::new(),
            patterns: vec!["lib/php/extensions/swoole.so".to_owned()],
            rpath_dirs: Vec::new(),
            runtime_ignore: BTreeSet::from([
                "libbrotlienc.so.1".to_owned(),
                "libbrotlidec.so.1".to_owned(),
            ]),
        }];
        assert!(spec_allows_undeclared(
            &entries,
            &tree,
            &swoole,
            "libbrotlienc.so.1"
        ));
        assert!(!spec_allows_undeclared(
            &entries,
            &tree,
            &swoole,
            "libz.so.1"
        ));
        assert!(!spec_allows_undeclared(
            &entries,
            &tree,
            &other,
            "libbrotlienc.so.1"
        ));
        let _ = fs::remove_dir_all(&root);
    }

    #[test]
    fn profile_env_tool_vars_follow_node_tools() {
        let mut product = product(&[]);
        product
            .profile
            .env
            .insert("PHP_AUTOCONF".into(), "{tool:autoconf}/bin/autoconf".into());
        let ctx = Ctx {
            tree: "/tree",
            target: String::new(),
            build: "/build".into(),
            build_root: "/build".into(),
            inputs: Default::default(),
            prefix: "/tree".into(),
            deps: Default::default(),
            deps_dir: "/opt".into(),
            package_dir: String::new(),
        };
        let mut node = external("swoole", &[], &["autoconf"]);
        let built = vec![crate::tools::ResolvedTool {
            name: "autoconf".into(),
            version: "1".into(),
            provider: crate::tools::Provider::Store,
            prefix: Some("/build/tools/autoconf-1".into()),
            features: Vec::new(),
        }];
        let env =
            profile_env(&product, &node, &ctx, &built, crate::config::GoCache::Local).unwrap();
        assert_eq!(
            env.get("PHP_AUTOCONF").map(String::as_str),
            Some("/build/tools/autoconf-1/bin/autoconf")
        );

        node.tools.clear();
        let env =
            profile_env(&product, &node, &ctx, &built, crate::config::GoCache::Local).unwrap();
        assert!(!env.contains_key("PHP_AUTOCONF"));
    }

    #[test]
    fn go_cache_follows_policy_and_provider() {
        use crate::config::GoCache;
        use crate::tools::{Provider, ResolvedTool};

        let mut product = product(&[]);
        product
            .profile
            .env
            .insert("GOCACHE".into(), "{go_cache}/gocache".into());
        let ctx = Ctx {
            tree: "/tree",
            target: String::new(),
            build: "/build".into(),
            build_root: "/build".into(),
            inputs: Default::default(),
            prefix: "/tree".into(),
            deps: Default::default(),
            deps_dir: "/opt".into(),
            package_dir: String::new(),
        };
        let mut node = external("frankenphp", &[], &["go"]);
        let built = vec![ResolvedTool {
            name: "go".into(),
            version: "1.27.4".into(),
            provider: Provider::Store,
            prefix: Some("/build/tools/go-1.27.4".into()),
            features: Vec::new(),
        }];
        let host = vec![ResolvedTool {
            name: "go".into(),
            version: "1.27.4".into(),
            provider: Provider::Host,
            prefix: None,
            features: Vec::new(),
        }];

        // local：不管用的是哪个 Go，都放构建目录。
        for tools in [&built, &host] {
            let env = profile_env(&product, &node, &ctx, tools, GoCache::Local).unwrap();
            assert_eq!(
                env.get("GOCACHE").map(String::as_str),
                Some("/build/goruntime/gocache")
            );
        }

        // system：整项跳过，用构建环境自己的缓存。
        for tools in [&built, &host] {
            let env = profile_env(&product, &node, &ctx, tools, GoCache::System).unwrap();
            assert!(!env.contains_key("GOCACHE"));
        }

        // auto：跟着实际解析到的 Go。
        let env = profile_env(&product, &node, &ctx, &host, GoCache::Auto).unwrap();
        assert!(!env.contains_key("GOCACHE"));
        let env = profile_env(&product, &node, &ctx, &built, GoCache::Auto).unwrap();
        assert_eq!(
            env.get("GOCACHE").map(String::as_str),
            Some("/build/goruntime/gocache")
        );

        // 节点没有 go 时不展开。
        node.tools.clear();
        let env = profile_env(&product, &node, &ctx, &built, GoCache::Local).unwrap();
        assert!(!env.contains_key("GOCACHE"));
    }

    fn component_def(steps: &[&str]) -> crate::recipe::ProfileMode {
        crate::recipe::ProfileMode {
            strategy: "standalone".into(),
            steps: steps.iter().map(|s| s.to_string()).collect(),
            ..Default::default()
        }
    }

    fn node_ctx() -> Ctx<'static> {
        Ctx {
            tree: "/tree",
            target: String::new(),
            build: "/build".into(),
            build_root: "/build".into(),
            inputs: Default::default(),
            prefix: "/tree".into(),
            deps: [
                ("libssl".to_owned(), "/opt/libssl-1".to_owned()),
                ("brotli".to_owned(), "/opt/brotli-1".to_owned()),
            ]
            .into_iter()
            .collect(),
            deps_dir: "/opt".into(),
            package_dir: String::new(),
        }
    }

    fn sig_of(
        reg: &Registry,
        target: &Target,
        commands: &[Cmd],
        copy_from: Option<&str>,
        dep_sigs: &BTreeMap<DepKey, String>,
        deps: &BTreeSet<String>,
    ) -> String {
        sig_of_with_build(reg, target, commands, copy_from, dep_sigs, deps, "host")
    }

    #[test]
    fn dep_record_ignores_project_and_product_paths() {
        let reg = Registry::from_targets(vec![dep("zstd", &[]), product(&[])]).unwrap();
        let target =
            crate::variant::target_for_variant(reg.get("dep:zstd").unwrap(), Some(Variant::Shared))
                .unwrap();
        let build = |root: &str, series: &str| {
            let tree = format!("{root}/.phprt/php-{series}");
            let work = format!("{root}/build/build-php@{series}/zstd/zstd-1");
            let opt = format!("{root}/.phprt/opt");
            let provisional = format!("{opt}/zstd-1/{BUILD_ID_PLACEHOLDER}");
            let commands = vec![Cmd::Shell(format!(
                "./configure --prefix={provisional} && make -C {work} install"
            ))];
            let mut env = build_env(&tree, &[], &[]);
            env.prepend_rpath_prefix(Path::new(&provisional));
            let artifacts = vec![Path::new(&format!("{provisional}/lib/libzstd.a")).to_path_buf()];
            let norm = dep_normalizer(
                Path::new(&provisional),
                &BTreeMap::new(),
                Path::new(&tree),
                Path::new(&work),
                Path::new(root),
                Path::new(&opt),
            );
            let facts = crate::toolchain::Facts {
                cc: "gcc".into(),
                gcc: "gcc 15.3.1".into(),
                cxx: String::new(),
                gxx: String::new(),
                triple: "x86_64-linux".into(),
                arch: "x86_64".into(),
            };
            dep_record(
                &target,
                &commands,
                &env,
                &artifacts,
                &BTreeSet::new(),
                &reg,
                &BTreeMap::new(),
                Some(Variant::Shared),
                &[],
                &BTreeMap::new(),
                "host",
                Some(&facts),
                &norm,
                test_strip(),
                &crate::lto::Effective::default(),
            )
            .unwrap()
        };

        // 同一个项目里不同产品的构建目录、安装树不同，build_id 必须相同。
        let php85 = build("/proj", "8.5.13");
        let php86 = build("/proj", "8.6.0");
        assert_eq!(php85, php86);
        // 换项目根也一样：build_id 不依赖物理位置。
        assert_eq!(php85, build("/elsewhere/proj", "8.5.13"));
        // 自己前缀的构建期 rpath 在最前面，规范成 `{prefix}`，不留占位或物理路径。
        assert!(
            php85.contains("-Wl,-rpath,{prefix}/lib:{prefix}/lib64"),
            "{php85}"
        );
        assert!(!php85.contains(BUILD_ID_PLACEHOLDER), "{php85}");
    }

    #[test]
    fn dep_record_tracks_the_compiler() {
        let reg = Registry::from_targets(vec![dep("zstd", &[]), product(&[])]).unwrap();
        let target =
            crate::variant::target_for_variant(reg.get("dep:zstd").unwrap(), Some(Variant::Shared))
                .unwrap();
        let record = |gcc: &str| {
            let norm = Normalizer::new(Vec::new());
            let facts = crate::toolchain::Facts {
                cc: "gcc".into(),
                gcc: gcc.to_owned(),
                cxx: String::new(),
                gxx: String::new(),
                triple: "x86_64-linux".into(),
                arch: "x86_64".into(),
            };
            dep_record(
                &target,
                &[],
                &BTreeMap::new(),
                &[],
                &BTreeSet::new(),
                &reg,
                &BTreeMap::new(),
                Some(Variant::Shared),
                &[],
                &BTreeMap::new(),
                "host",
                Some(&facts),
                &norm,
                test_strip(),
                &crate::lto::Effective::default(),
            )
            .unwrap()
        };
        assert_ne!(record("gcc 15.3.1"), record("gcc 14.2.0"));
    }

    #[test]
    fn dep_feature_make_runs_after_flow_before_cleanup_and_changes_build_id() {
        let mut libcurl = dep("libcurl", &[]);
        libcurl.variant = Some(Variant::Shared);
        libcurl.features.insert(
            "bin".into(),
            crate::recipe::Feature {
                make: vec![
                    "make -C src install-binPROGRAMS".into(),
                    "make install-binSCRIPTS".into(),
                ],
                ..Default::default()
            },
        );
        let target = crate::variant::target_for_variant(&libcurl, Some(Variant::Shared)).unwrap();
        let reg = Registry::from_targets(vec![libcurl, product(&[])]).unwrap();
        let ctx = node_ctx();
        let build = |enabled: Vec<String>| {
            let features = BTreeMap::from([("libcurl".to_owned(), enabled)]);
            let (commands, labels) =
                dep_build_commands(&reg, &target, &features, &ctx, None, None, "").unwrap();
            let lines: Vec<String> = commands.iter().map(Cmd::display).collect();
            let record = dep_record(
                &target,
                &commands,
                &BTreeMap::new(),
                &[],
                &BTreeSet::new(),
                &reg,
                &BTreeMap::new(),
                Some(Variant::Shared),
                &[],
                &BTreeMap::new(),
                "host",
                None,
                &Normalizer::new(Vec::new()),
                test_strip(),
                &crate::lto::Effective::default(),
            )
            .unwrap();
            (lines, labels, record)
        };

        let (plain, plain_labels, plain_record) = build(vec![]);
        let (with_bin, bin_labels, bin_record) = build(vec!["bin".into()]);
        let cleanup = variant_lib_cleanup(&ctx.prefix, Variant::Shared).display();
        assert_eq!(
            plain,
            [
                "./configure --prefix=/tree".to_owned(),
                "make".to_owned(),
                "make install".to_owned(),
                cleanup.clone(),
            ]
        );
        assert_eq!(
            with_bin,
            [
                "./configure --prefix=/tree".to_owned(),
                "make".to_owned(),
                "make install".to_owned(),
                "make -C src install-binPROGRAMS".to_owned(),
                "make install-binSCRIPTS".to_owned(),
                cleanup,
            ]
        );
        assert_eq!(plain_labels.last().unwrap(), "cleanup");
        assert_eq!(bin_labels.last().unwrap(), "cleanup");
        assert_eq!(bin_labels.len(), with_bin.len());
        assert_ne!(plain_record, bin_record);
    }

    #[test]
    fn variantless_dep_record_leaves_variant_empty() {
        let reg = Registry::from_targets(vec![dep("zstd", &[]), product(&[])]).unwrap();
        let target =
            crate::variant::target_for_variant(reg.get("dep:zstd").unwrap(), None).unwrap();
        let record = dep_record(
            &target,
            &[],
            &BTreeMap::new(),
            &[],
            &BTreeSet::new(),
            &reg,
            &BTreeMap::new(),
            None,
            &[],
            &BTreeMap::new(),
            "host",
            None,
            &Normalizer::new(Vec::new()),
            test_strip(),
            &crate::lto::Effective::default(),
        )
        .unwrap();
        let value: serde_json::Value = serde_json::from_str(&record).unwrap();
        assert_eq!(value["variant"], "");
    }

    #[test]
    fn plan_marks_complete_entries_ready_and_is_stable() {
        let root = std::env::temp_dir().join(format!("phprt-plan-{}", std::process::id()));
        let _ = fs::remove_dir_all(&root);
        fs::create_dir_all(&root).unwrap();

        let mut zstd = dep("zstd", &[]);
        zstd.artifacts = vec!["lib/libzstd.a".into()];
        let mut prod = product(&[]);
        prod.needs = vec!["zstd".into()];
        let reg = Registry::from_targets(vec![zstd, prod]).unwrap();
        let target = reg.get("dep:zstd").unwrap();
        let tools = crate::tools::Resolution::default();
        let scheme = crate::marker::Scheme {
            digest: String::new(),
            command: String::new(),
        };
        let identity = crate::bundle::InstallTarget {
            target: "php".to_owned(),
            product: "php".to_owned(),
            series: "8.5".to_owned(),
            tag: "default".to_owned(),
            package_name: "php".to_owned(),
        };
        let opts = Options {
            root: &root,
            target: &identity,
            ui: Mode::Plain,
            parallel: 1,
            nodes: None,
            scheme: &scheme,
            tools: &tools,
            toolchain: None,
            compiler: None,
            linker: None,
            backup: false,
            // 用 oci 环境键，跳过宿主编译器探测；签名仍会算出来。
            build: "oci:test",
            goproxy: None,
            gocache: crate::config::GoCache::Local,
            goruntime: crate::config::GoRuntime::Auto,
            static_link: false,
            dependency_layout: crate::config::DependencyLayout::ProductLocal,
            dep_variants: &BTreeMap::new(),
            build_environment_strip: crate::strip::StripConfig::default(),
            product_strip: crate::strip::StripConfig::default(),
            product_lto: crate::lto::Effective::default(),
            build_environment_lto: crate::lto::Effective::default(),
            ccwrap: crate::ccwrap::Defaults::default(),
            ccwrap_audit: false,
            jobserver: crate::jobserver::Rules::default(),
            root_dep: None,
        };
        let sel = Selection::default();
        let features = BTreeMap::new();
        let order = [target];

        let first = plan(&reg, &order, &sel, &features, &opts).unwrap();
        assert!(!first.is_ready("zstd", Some(Variant::Shared)));
        let entry = &first.deps[&("zstd".to_owned(), Some(Variant::Shared))].entry;
        let prefix = entry.prefix.clone();
        let build_id = entry.build_id.clone();
        let record = entry.record.clone();

        // 只有 build.json 不算完整：产物还要在。
        fs::create_dir_all(prefix.join("lib")).unwrap();
        fs::write(prefix.join("build.json"), &record).unwrap();
        let missing = plan(&reg, &order, &sel, &features, &opts).unwrap();
        assert!(!missing.is_ready("zstd", Some(Variant::Shared)));

        fs::write(prefix.join("lib/libzstd.a"), b"").unwrap();
        let second = plan(&reg, &order, &sel, &features, &opts).unwrap();
        assert!(second.is_ready("zstd", Some(Variant::Shared)));
        assert_eq!(
            second.deps[&("zstd".to_owned(), Some(Variant::Shared))]
                .entry
                .build_id,
            build_id
        );
        assert_eq!(
            second.deps[&("zstd".to_owned(), Some(Variant::Shared))]
                .entry
                .record,
            record
        );
        assert_eq!(
            second.deps[&("zstd".to_owned(), Some(Variant::Shared))]
                .entry
                .prefix,
            prefix
        );

        // 产物被删掉就回到“不可复用”，不会假命中。
        fs::remove_file(prefix.join("lib/libzstd.a")).unwrap();
        let third = plan(&reg, &order, &sel, &features, &opts).unwrap();
        assert!(!third.is_ready("zstd", Some(Variant::Shared)));

        fs::remove_dir_all(&root).unwrap();
    }

    #[test]
    fn short_id_collision_is_rejected_only_for_a_complete_other_record() {
        let root = std::env::temp_dir().join(format!("phprt-short-id-{}", std::process::id()));
        let _ = fs::remove_dir_all(&root);
        fs::create_dir_all(&root).unwrap();

        let entry = DepEntry {
            package: "foo".into(),
            version: "1".into(),
            prefix: root.clone(),
            build_id: "deadbeef".into(),
            record: "{\"name\":\"foo\"}".into(),
        };

        // 合法 JSON，但内容不是本次 build_id：属于另一个条目，不能覆盖。
        fs::write(root.join("build.json"), "{\"name\":\"other\"}").unwrap();
        let err = ensure_short_id_free(&entry).unwrap_err().to_string();
        assert!(err.contains("opt 目录名冲突"), "{err}");

        // 损坏的 build.json 视为半成品，允许重建。
        fs::write(root.join("build.json"), "not json").unwrap();
        ensure_short_id_free(&entry).unwrap();

        // 内容就是本次记录：放行。
        let record = "{\"name\":\"foo\"}";
        fs::write(root.join("build.json"), record).unwrap();
        let entry = DepEntry {
            build_id: sig_hash(record),
            record: record.into(),
            ..entry
        };
        ensure_short_id_free(&entry).unwrap();

        fs::remove_dir_all(&root).unwrap();
    }

    fn demo_dep() -> Target {
        let mut demo = dep("demo", &[]);
        demo.version = "1.2.3".into();
        demo.artifacts = vec!["lib/libdemo.so".into()];
        demo.build = Some(crate::flow::BuildFlow::Autoconf(
            crate::flow::AutoconfFlow {
                script: "./configure".into(),
                configure: vec!["--prefix={prefix}".into()],
                make: vec!["./make.sh".into(), "./install.sh".into()],
                shared: Some(crate::flow::BuildType::default()),
                static_: None,
            },
        ));
        demo
    }

    fn demo_plan(
        root: &Path,
        target: Target,
    ) -> (Registry, crate::marker::Scheme, crate::tools::Resolution) {
        let mut prod = product(&[]);
        prod.needs = vec!["demo".into()];
        let reg = Registry::from_targets(vec![target, prod]).unwrap();
        let scheme = crate::marker::Scheme {
            digest: String::new(),
            command: String::new(),
        };
        let tools = crate::tools::Resolution::default();
        let _ = root;
        (reg, scheme, tools)
    }

    fn demo_options<'a>(
        root: &'a Path,
        scheme: &'a crate::marker::Scheme,
        tools: &'a crate::tools::Resolution,
    ) -> Options<'a> {
        static IDENTITY: std::sync::OnceLock<crate::bundle::InstallTarget> =
            std::sync::OnceLock::new();
        let identity = IDENTITY.get_or_init(|| crate::bundle::InstallTarget {
            target: "php".to_owned(),
            product: "php".to_owned(),
            series: "8.5".to_owned(),
            tag: "default".to_owned(),
            package_name: "php".to_owned(),
        });
        Options {
            root,
            target: identity,
            ui: Mode::Plain,
            parallel: 1,
            nodes: None,
            scheme,
            tools,
            toolchain: None,
            compiler: None,
            linker: None,
            backup: false,
            build: "oci:test",
            goproxy: None,
            gocache: crate::config::GoCache::Local,
            goruntime: crate::config::GoRuntime::Auto,
            static_link: false,
            dependency_layout: crate::config::DependencyLayout::ProductLocal,
            dep_variants: {
                static EMPTY: std::sync::OnceLock<BTreeMap<String, String>> =
                    std::sync::OnceLock::new();
                EMPTY.get_or_init(BTreeMap::new)
            },
            build_environment_strip: crate::strip::StripConfig::default(),
            product_strip: crate::strip::StripConfig::default(),
            product_lto: crate::lto::Effective::default(),
            build_environment_lto: crate::lto::Effective::default(),
            ccwrap: crate::ccwrap::Defaults::default(),
            ccwrap_audit: false,
            jobserver: crate::jobserver::Rules::default(),
            root_dep: None,
        }
    }

    fn write_test_script(path: &Path, body: &str) {
        use std::os::unix::fs::PermissionsExt;
        fs::write(path, body).unwrap();
        let mut perms = fs::metadata(path).unwrap().permissions();
        perms.set_mode(0o755);
        fs::set_permissions(path, perms).unwrap();
    }

    fn demo_step(planned: &PlannedDep) -> Step {
        Step {
            tag: step_tag(&planned.target),
            dep: Some(dep_key("demo", Some(Variant::Shared))),
            cwd: planned.work.clone(),
            copy_from: None,
            commands: planned.commands.clone(),
            labels: planned.labels.clone(),
            env: BTreeMap::new(),
            artifacts: planned
                .artifacts
                .iter()
                .map(|item| planned.entry.prefix.join(item))
                .collect(),
            sig: String::new(),
            log: planned.log.clone(),
            reuse: None,
            after: Vec::new(),
            exclusive: false,
            jobserver: phprt_build::JobserverUse::default(),
        }
    }

    fn write_scripts(work: &Path, make_body: &str) {
        write_test_script(
            &work.join("configure"),
            "#!/bin/sh\necho configure >> calls.log\nprefix=\"\"\nfor arg in \"$@\"; do\n  case \"$arg\" in --prefix=*) prefix=\"${arg#--prefix=}\";; esac\ndone\necho \"$prefix\" > prefix.txt\necho \"prefix = $prefix\" > Makefile\n",
        );
        write_test_script(
            &work.join("make.sh"),
            &format!("#!/bin/sh\necho build >> calls.log\n{make_body}\n"),
        );
        write_test_script(
            &work.join("install.sh"),
            "#!/bin/sh\necho install >> calls.log\nprefix=$(cat prefix.txt)\nmkdir -p \"$prefix/lib\"\necho demo > \"$prefix/lib/libdemo.so\"\n",
        );
    }

    #[test]
    fn configure_state_must_match_current_prefix() {
        let root = std::env::temp_dir().join(format!("phprt-config-prefix-{}", std::process::id()));
        let _ = fs::remove_dir_all(&root);
        fs::create_dir_all(&root).unwrap();
        let target = demo_dep();
        let cmd = Cmd::Shell("./configure --prefix=/new/prefix".into());
        let current = Path::new("/new/prefix");
        fs::write(root.join("Makefile"), "prefix = /old/prefix\n").unwrap();
        assert!(
            !configure_state_valid(&target, &root, &cmd, current),
            "旧前缀的 Makefile 不能让 configure 被跳过"
        );
        fs::write(root.join("Makefile"), "prefix = /new/prefix\n").unwrap();
        assert!(configure_state_valid(&target, &root, &cmd, current));
        let _ = fs::remove_dir_all(&root);
    }

    #[test]
    fn dep_failure_keeps_workspace_and_retry_resumes_without_configure() {
        let root = std::env::temp_dir().join(format!("phprt-session-retry-{}", std::process::id()));
        let _ = fs::remove_dir_all(&root);
        fs::create_dir_all(&root).unwrap();
        let target = demo_dep();
        let (reg, scheme, tools) = demo_plan(&root, target);
        let mut opts = demo_options(&root, &scheme, &tools);
        opts.root = &root;
        let dep_target = reg.get("dep:demo").unwrap();
        let order = [dep_target];
        let sel = Selection::default();
        let features = BTreeMap::new();
        let first = plan(&reg, &order, &sel, &features, &opts).unwrap();
        let key = ("demo".to_owned(), Some(Variant::Shared));
        let planned = &first.deps[&key];
        assert_eq!(planned.target.variant, Some(Variant::Shared));
        assert!(planned.entry.prefix.ends_with(format!(
            "demo-1.2.3-{}",
            layout::short_build_id(&planned.entry.build_id)
        )));
        assert_eq!(
            planned.workspace.join("src"),
            planned.work,
            "源码根必须是工作区下的 src"
        );
        let short = layout::short_build_id(&planned.entry.build_id);
        let opt_scope = layout::opt_scope(&layout::opt_dir(&root));
        assert!(
            planned
                .workspace
                .ends_with(format!("deps/src/demo/demo-{short}-{opt_scope}")),
            "{}",
            planned.workspace.display()
        );

        // 模拟上次已解压并成功执行过 configure：Makefile 在，会话记录 configure=success。
        fs::create_dir_all(&planned.work).unwrap();
        write_scripts(&planned.work, "exit 7");
        fs::write(
            planned.work.join("prefix.txt"),
            planned.entry.prefix.display().to_string(),
        )
        .unwrap();
        fs::write(
            planned.work.join("Makefile"),
            format!("prefix = {}\n", planned.entry.prefix.display()),
        )
        .unwrap();
        fs::write(planned.work.join("KEEP"), b"x").unwrap();
        let mut session = session::Session::initial(
            &planned.entry.build_id,
            &planned.log.display().to_string(),
            &planned.labels,
            &planned.entry.record,
        )
        .unwrap();
        session.extract = session::SUCCESS.into();
        session.phase = "configure".into();
        session.steps[0].status = session::SUCCESS.into();
        let session_path = planned.workspace.join(session::FILE_NAME);
        session::write(&session_path, &session).unwrap();

        let step = demo_step(planned);
        let handler = DepHandler {
            root: &root,
            ui: Mode::Plain,
            deps: &first.deps,
            active: std::sync::Mutex::new(BTreeMap::new()),
            strip: test_strip(),
            tools: &BTreeMap::new(),
            active_tool: std::sync::Mutex::new(BTreeMap::new()),
        };
        let result = phprt_build::run_with(
            std::slice::from_ref(&step),
            &phprt_build::Options {
                ui: Mode::Plain,
                parallel: 1,
                nodes: None,
                times: BTreeMap::new(),
                stats_dir: None,
                sample_system: false,
                jobserver: phprt_build::Jobserver::Pipe,
            },
            Some(&handler),
        );
        assert!(result.is_err(), "make 失败应返回错误");
        assert!(planned.work.join("KEEP").exists(), "失败后工作区应保留");
        assert!(
            !planned.work.join(".phprt-sig").exists(),
            "依赖不写 .phprt-sig"
        );
        assert!(!planned.entry.prefix.join("build.json").exists());
        assert_eq!(
            fs::read_to_string(planned.work.join("calls.log")).unwrap(),
            "build\n",
            "configure 成功且 Makefile 在时应跳过 configure"
        );
        let failed = session::read(&session_path).unwrap();
        assert_eq!(failed.status, session::FAILED);
        assert_eq!(failed.steps[0].status, session::SKIPPED);
        assert_eq!(failed.steps[1].status, session::FAILED);
        assert_eq!(failed.steps[2].status, session::PENDING);
        assert_eq!(
            fs::read_to_string(&planned.log)
                .unwrap()
                .lines()
                .filter(|line| line.starts_with("===== "))
                .count(),
            1
        );

        // 修好脚本后重跑：保留源码、不重跑 configure，日志追加且不覆盖旧记录。
        write_scripts(&planned.work, "exit 0");
        let handler = DepHandler {
            root: &root,
            ui: Mode::Plain,
            deps: &first.deps,
            active: std::sync::Mutex::new(BTreeMap::new()),
            strip: test_strip(),
            tools: &BTreeMap::new(),
            active_tool: std::sync::Mutex::new(BTreeMap::new()),
        };
        phprt_build::run_with(
            std::slice::from_ref(&step),
            &phprt_build::Options {
                ui: Mode::Plain,
                parallel: 1,
                nodes: None,
                times: BTreeMap::new(),
                stats_dir: None,
                sample_system: false,
                jobserver: phprt_build::Jobserver::Pipe,
            },
            Some(&handler),
        )
        .unwrap();
        assert_eq!(
            fs::read_to_string(planned.work.join("calls.log")).unwrap(),
            "build\nbuild\ninstall\n"
        );
        assert!(planned.work.join("KEEP").exists());
        let log = fs::read_to_string(&planned.log).unwrap();
        assert_eq!(
            log.lines()
                .filter(|line| line.starts_with("===== "))
                .count(),
            2,
            "重试应追加分隔头而不是覆盖日志"
        );
        assert!(
            !log.contains("$ ./configure"),
            "跳过 configure 不应写入命令"
        );
        let done = session::read(&session_path).unwrap();
        assert_eq!(done.status, session::SUCCESS);
        assert_eq!(done.extract, session::SUCCESS);
        assert_eq!(done.steps[0].status, session::SKIPPED);
        assert!(
            done.steps[1..]
                .iter()
                .all(|item| item.status == session::SUCCESS)
        );
        let record = fs::read_to_string(planned.entry.prefix.join("build.json")).unwrap();
        assert_eq!(record, planned.entry.record);
        assert_eq!(
            done.build,
            serde_json::from_str::<serde_json::Value>(&record).unwrap()
        );
        let next = plan(&reg, &order, &sel, &features, &opts).unwrap();
        assert!(next.is_ready("demo", Some(Variant::Shared)));

        let _ = fs::remove_dir_all(&root);
    }

    #[test]
    fn dep_strip_failure_keeps_build_json_absent_and_marks_session_failed() {
        let root =
            std::env::temp_dir().join(format!("phprt-strip-dep-fail-{}", std::process::id()));
        let _ = fs::remove_dir_all(&root);
        fs::create_dir_all(&root).unwrap();
        let target = demo_dep();
        let (reg, scheme, tools) = demo_plan(&root, target);
        let mut opts = demo_options(&root, &scheme, &tools);
        opts.build_environment_strip = enabled_test_strip();
        let dep_target = reg.get("dep:demo").unwrap();
        let order = [dep_target];
        let sel = Selection::default();
        let features = BTreeMap::new();
        let planned_plan = plan(&reg, &order, &sel, &features, &opts).unwrap();
        let key = ("demo".to_owned(), Some(Variant::Shared));
        let planned = &planned_plan.deps[&key];
        // 可读但不可写的 ELF 会被分类为可执行文件，交给 GNU strip 后因不能写回而失败。
        fs::create_dir_all(planned.entry.prefix.join("lib")).unwrap();
        let artifact = planned.entry.prefix.join("lib/libdemo.so");
        fs::copy("/bin/true", &artifact).unwrap();
        fs::set_permissions(&artifact, fs::Permissions::from_mode(0o444)).unwrap();
        let step = demo_step(planned);
        let session_path = planned.workspace.join(session::FILE_NAME);
        fs::create_dir_all(&planned.workspace).unwrap();
        let initial = session::Session::initial(
            &planned.entry.build_id,
            &planned.log.display().to_string(),
            &planned.labels,
            &planned.entry.record,
        )
        .unwrap();
        session::write(&session_path, &initial).unwrap();
        let lock = fs::File::create(root.join("dep.lock")).unwrap();
        let handler = DepHandler {
            root: &root,
            ui: Mode::Plain,
            deps: &planned_plan.deps,
            active: std::sync::Mutex::new(BTreeMap::from([(
                step.tag.clone(),
                ActiveDep {
                    key: key.clone(),
                    _lock: lock,
                    session_path: session_path.clone(),
                    session: initial,
                },
            )])),
            strip: &opts.build_environment_strip,
            tools: &BTreeMap::new(),
            active_tool: std::sync::Mutex::new(BTreeMap::new()),
        };
        let err = <DepHandler as Handler>::complete(&handler, &step, false).unwrap_err();
        assert!(err.to_string().contains("strip"), "{err:#}");
        assert!(
            !planned.entry.prefix.join("build.json").exists(),
            "Strip 失败不能写 build.json"
        );
        let failed = session::read(&session_path).unwrap();
        assert_eq!(failed.status, session::FAILED);
        let _ = fs::remove_dir_all(&root);
    }

    #[test]
    fn tool_strip_failure_removes_old_marker_and_does_not_write_new_marker() {
        let root =
            std::env::temp_dir().join(format!("phprt-strip-tool-fail-{}", std::process::id()));
        let _ = fs::remove_dir_all(&root);
        let prefix = root.join("tool");
        fs::create_dir_all(prefix.join("lib")).unwrap();
        let artifact = prefix.join("lib/libdemo.so");
        fs::copy("/bin/true", &artifact).unwrap();
        fs::set_permissions(&artifact, fs::Permissions::from_mode(0o444)).unwrap();
        let marker = prefix.join(".phprt-installed");
        fs::write(&marker, "old-sig\n").unwrap();

        let err = finish_tool(&prefix, "new-sig", &enabled_test_strip()).unwrap_err();
        assert!(err.to_string().contains("strip"), "{err:#}");
        assert!(
            !marker.exists(),
            "Strip 失败必须删除旧工具标记且不能写新标记"
        );

        finish_tool(&prefix, "new-sig", test_strip()).unwrap();
        assert_eq!(fs::read_to_string(&marker).unwrap(), "new-sig\n");
        let _ = fs::remove_dir_all(&root);
    }

    /// 已装好的共享工具在锁内复核后复用，不 Strip、不改写任何文件（运行中改写会 ETXTBSY）；
    /// 本次实际构建的工具在锁内 Strip 后写标记。
    #[test]
    fn reused_tool_is_left_untouched_and_built_tool_is_stripped_once() {
        let root = std::env::temp_dir().join(format!("phprt-tool-finish-{}", std::process::id()));
        let _ = fs::remove_dir_all(&root);
        let prefix = root.join("tools/demo-1");
        fs::create_dir_all(prefix.join("bin")).unwrap();
        let bin = prefix.join("bin/demo");
        fs::copy("/bin/true", &bin).unwrap();
        fs::write(prefix.join(".phprt-installed"), "sig-1\n").unwrap();
        let before = fs::metadata(&bin).unwrap().modified().unwrap();

        let tag = "[tools] demo 1".to_owned();
        let mut tools = BTreeMap::new();
        tools.insert(
            tag.clone(),
            ToolFinish {
                prefix: prefix.clone(),
                sig: "sig-1".to_owned(),
                artifacts: vec![bin.clone()],
                lock: root.join("locks/tool-demo-1.lock"),
            },
        );
        let strip = enabled_test_strip();
        let deps = BTreeMap::new();
        let handler = DepHandler {
            root: &root,
            ui: Mode::Plain,
            deps: &deps,
            active: std::sync::Mutex::new(BTreeMap::new()),
            strip: &strip,
            tools: &tools,
            active_tool: std::sync::Mutex::new(BTreeMap::new()),
        };
        let mut step = reset_step(&tag, root.join("work"), "x", None);
        step.dep = None;
        let action = <DepHandler as Handler>::prepare(&handler, &step).unwrap();
        assert!(matches!(action, phprt_build::Action::Reuse(_)));
        <DepHandler as Handler>::complete(&handler, &step, true).unwrap();
        assert_eq!(fs::metadata(&bin).unwrap().modified().unwrap(), before);
        assert_eq!(
            fs::read_to_string(prefix.join(".phprt-installed")).unwrap(),
            "sig-1\n"
        );

        // 签名变了：本次要构建，完成后在锁内写新标记。
        tools.get_mut(&tag).unwrap().sig = "sig-2".to_owned();
        let handler = DepHandler {
            root: &root,
            ui: Mode::Plain,
            deps: &deps,
            active: std::sync::Mutex::new(BTreeMap::new()),
            strip: test_strip(),
            tools: &tools,
            active_tool: std::sync::Mutex::new(BTreeMap::new()),
        };
        let action = <DepHandler as Handler>::prepare(&handler, &step).unwrap();
        assert!(matches!(action, phprt_build::Action::Run { .. }));
        assert!(
            !handler.active_tool.lock().unwrap().is_empty(),
            "构建期间持有工具锁"
        );
        <DepHandler as Handler>::complete(&handler, &step, false).unwrap();
        assert!(
            handler.active_tool.lock().unwrap().is_empty(),
            "完成后释放工具锁"
        );
        assert_eq!(
            fs::read_to_string(prefix.join(".phprt-installed")).unwrap(),
            "sig-2\n"
        );
        let _ = fs::remove_dir_all(&root);
    }

    #[test]
    fn damaged_session_recreates_workspace_and_mismatched_id_refuses() {
        // 会话缺失/损坏：删除旧工作区重新创建，不把旧源码当可恢复。
        let root = std::env::temp_dir().join(format!("phprt-session-bad-{}", std::process::id()));
        let _ = fs::remove_dir_all(&root);
        fs::create_dir_all(&root).unwrap();
        let target = demo_dep();
        let (reg, scheme, tools) = demo_plan(&root, target);
        let opts = demo_options(&root, &scheme, &tools);
        let dep_target = reg.get("dep:demo").unwrap();
        let order = [dep_target];
        let sel = Selection::default();
        let features = BTreeMap::new();
        let planned_plan = plan(&reg, &order, &sel, &features, &opts).unwrap();
        let key = ("demo".to_owned(), Some(Variant::Shared));
        let planned = &planned_plan.deps[&key];
        fs::create_dir_all(&planned.work).unwrap();
        fs::write(planned.work.join("STALE"), b"old").unwrap();
        let session_path = planned.workspace.join(session::FILE_NAME);
        fs::write(&session_path, "not json").unwrap();
        let step = demo_step(planned);
        let handler = DepHandler {
            root: &root,
            ui: Mode::Plain,
            deps: &planned_plan.deps,
            active: std::sync::Mutex::new(BTreeMap::new()),
            strip: test_strip(),
            tools: &BTreeMap::new(),
            active_tool: std::sync::Mutex::new(BTreeMap::new()),
        };
        let err = phprt_build::run_with(
            std::slice::from_ref(&step),
            &phprt_build::Options {
                ui: Mode::Plain,
                parallel: 1,
                nodes: None,
                times: BTreeMap::new(),
                stats_dir: None,
                sample_system: false,
                jobserver: phprt_build::Jobserver::Pipe,
            },
            Some(&handler),
        )
        .unwrap_err();
        // 重新准备后因为没有源码包，解压报错；旧源码必须已经被清掉。
        assert!(format!("{err:#}").contains("源码包不在缓存"), "{err:#}");
        assert!(!planned.work.join("STALE").exists());
        let failed = session::read(&session_path).unwrap();
        assert_eq!(failed.status, session::FAILED);
        assert_eq!(failed.extract, session::FAILED);

        // 完整 build_id 不一致：报错且不覆盖已有工作区。
        let root2 =
            std::env::temp_dir().join(format!("phprt-session-mismatch-{}", std::process::id()));
        let _ = fs::remove_dir_all(&root2);
        fs::create_dir_all(&root2).unwrap();
        let target = demo_dep();
        let (reg, scheme, tools) = demo_plan(&root2, target);
        let opts = demo_options(&root2, &scheme, &tools);
        let dep_target = reg.get("dep:demo").unwrap();
        let order = [dep_target];
        let planned_plan = plan(&reg, &order, &sel, &features, &opts).unwrap();
        let planned = &planned_plan.deps[&key];
        fs::create_dir_all(&planned.work).unwrap();
        fs::write(planned.work.join("KEEP"), b"x").unwrap();
        let mut other = session::Session::initial(
            "deadbeef00000000000000000000000000000000000000000000000000000000",
            &planned.log.display().to_string(),
            &planned.labels,
            &planned.entry.record,
        )
        .unwrap();
        other.extract = session::SUCCESS.into();
        let session_path = planned.workspace.join(session::FILE_NAME);
        session::write(&session_path, &other).unwrap();
        let step = demo_step(planned);
        let handler = DepHandler {
            root: &root2,
            ui: Mode::Plain,
            deps: &planned_plan.deps,
            active: std::sync::Mutex::new(BTreeMap::new()),
            strip: test_strip(),
            tools: &BTreeMap::new(),
            active_tool: std::sync::Mutex::new(BTreeMap::new()),
        };
        let err = phprt_build::run_with(
            std::slice::from_ref(&step),
            &phprt_build::Options {
                ui: Mode::Plain,
                parallel: 1,
                nodes: None,
                times: BTreeMap::new(),
                stats_dir: None,
                sample_system: false,
                jobserver: phprt_build::Jobserver::Pipe,
            },
            Some(&handler),
        )
        .unwrap_err();
        assert!(err.to_string().contains("属于另一个 build_id"), "{err}");
        assert!(planned.work.join("KEEP").exists());
        assert_eq!(
            session::read(&session_path).unwrap().build_id,
            other.build_id
        );

        let _ = fs::remove_dir_all(&root);
        let _ = fs::remove_dir_all(&root2);
    }

    #[test]
    fn rebuild_fresh_drops_old_workspace_before_extract() {
        let root = std::env::temp_dir().join(format!("phprt-session-fresh-{}", std::process::id()));
        let _ = fs::remove_dir_all(&root);
        fs::create_dir_all(&root).unwrap();
        let mut target = demo_dep();
        target.rebuild = Some("fresh".into());
        let (reg, scheme, tools) = demo_plan(&root, target);
        let opts = demo_options(&root, &scheme, &tools);
        let dep_target = reg.get("dep:demo").unwrap();
        let order = [dep_target];
        let sel = Selection::default();
        let features = BTreeMap::new();
        let planned_plan = plan(&reg, &order, &sel, &features, &opts).unwrap();
        let key = ("demo".to_owned(), Some(Variant::Shared));
        let planned = &planned_plan.deps[&key];
        assert!(planned.source.rebuild_fresh);
        fs::create_dir_all(&planned.work).unwrap();
        fs::write(planned.work.join("STALE"), b"old").unwrap();
        let mut session = session::Session::initial(
            &planned.entry.build_id,
            &planned.log.display().to_string(),
            &planned.labels,
            &planned.entry.record,
        )
        .unwrap();
        session.extract = session::SUCCESS.into();
        session::write(&planned.workspace.join(session::FILE_NAME), &session).unwrap();
        let step = demo_step(planned);
        let handler = DepHandler {
            root: &root,
            ui: Mode::Plain,
            deps: &planned_plan.deps,
            active: std::sync::Mutex::new(BTreeMap::new()),
            strip: test_strip(),
            tools: &BTreeMap::new(),
            active_tool: std::sync::Mutex::new(BTreeMap::new()),
        };
        let _ = phprt_build::run_with(
            std::slice::from_ref(&step),
            &phprt_build::Options {
                ui: Mode::Plain,
                parallel: 1,
                nodes: None,
                times: BTreeMap::new(),
                stats_dir: None,
                sample_system: false,
                jobserver: phprt_build::Jobserver::Pipe,
            },
            Some(&handler),
        );
        assert!(
            !planned.workspace.join("src").join("STALE").exists(),
            "fresh 应删除旧工作区后重新准备"
        );
        let failed = session::read(&planned.workspace.join(session::FILE_NAME)).unwrap();
        assert_eq!(failed.extract, session::FAILED);

        let _ = fs::remove_dir_all(&root);
    }

    #[test]
    fn ctx_deps_only_exposes_its_own_variant() {
        let mut deps = BTreeMap::new();
        deps.insert(
            ("foo".to_owned(), Some(Variant::Shared)),
            DepEntry {
                package: "foo".into(),
                version: "1".into(),
                prefix: PathBuf::from("/opt/foo-shared"),
                build_id: "shared-id".into(),
                record: String::new(),
            },
        );
        deps.insert(
            ("foo".to_owned(), Some(Variant::Static)),
            DepEntry {
                package: "foo".into(),
                version: "1".into(),
                prefix: PathBuf::from("/opt/foo-static"),
                build_id: "static-id".into(),
                record: String::new(),
            },
        );
        let mut requests = Requests::new();
        for variant in [Variant::Shared, Variant::Static] {
            requests
                .entry("foo".to_owned())
                .or_default()
                .insert(Some(variant), "主 unit".to_owned());
        }
        assert_eq!(
            ctx_deps(&deps, &requests, Some(Variant::Shared))["foo"],
            "/opt/foo-shared"
        );
        assert_eq!(
            ctx_deps(&deps, &requests, Some(Variant::Static))["foo"],
            "/opt/foo-static"
        );
    }

    #[test]
    fn pkgconfig_wrapper_only_adds_static_by_env() {
        let root = std::env::temp_dir().join(format!("phprt-pkgconfig-env-{}", std::process::id()));
        let _ = fs::remove_dir_all(&root);
        let dir = root.join("pkgconfig");
        fs::create_dir_all(&dir).unwrap();

        write_pkgconfig_wrapper(&dir).unwrap();
        let text = fs::read_to_string(dir.join("pkg-config")).unwrap();
        assert!(text.contains("PHPRT_PKG_STATIC"), "{text}");
        assert!(text.contains("pkg-config --static"), "{text}");

        fs::remove_dir_all(&root).unwrap();
    }

    fn sig_of_with_build(
        reg: &Registry,
        target: &Target,
        commands: &[Cmd],
        copy_from: Option<&str>,
        dep_sigs: &BTreeMap<DepKey, String>,
        deps: &BTreeSet<String>,
        build: &str,
    ) -> String {
        signature(
            reg,
            target,
            &SigInputs {
                strategy: Some(Strategy::Standalone),
                variant: Some(Variant::Shared),
                commands,
                env: &BTreeMap::new(),
                artifacts: &[],
                copy_from,
                dep_sigs,
                deps,
                component_deps: &BTreeSet::new(),
                tools: &[],
                tool_sigs: &BTreeMap::new(),
                build,
            },
        )
        .unwrap()
    }

    #[test]
    fn product_commands_use_merged_configure_options() {
        let mut prod = product(&[]);
        prod.bundled.clear();
        prod.build = autoconf_flow(&["--prefix={tree}"]);
        prod.configure_options.insert(
            "--with-ld-opt".to_owned(),
            vec![
                "-L{dep:libssl}/lib".to_owned(),
                "-L{dep:libssl}/lib".to_owned(),
            ],
        );
        let reg = Registry::from_targets(vec![dep("libssl", &[]), prod]).unwrap();
        let target = reg.product_any().unwrap();
        let ctx = node_ctx();
        let extra =
            render::product_configure_extra(&reg, target, &Selection::default(), &ctx).unwrap();
        let mut plan =
            crate::flow::explain(target.build.as_ref().unwrap(), &extra, &ctx, &reg).unwrap();
        plan.dedupe_configure_args();
        assert_eq!(
            plan.configure_list(),
            [
                "./configure".to_owned(),
                "--prefix=/tree".to_owned(),
                "--with-ld-opt=-L/opt/libssl-1/lib -L/opt/libssl-1/lib".to_owned(),
            ]
        );
    }

    #[test]
    fn folded_external_component_prepare_runs_before_configure() {
        let mut comp = external("brotli-module", &["brotli"], &[]);
        comp.modes = vec!["static".into()];
        comp.default_mode = "static".into();
        comp.prepare = vec![
            "mkdir -p deps/brotli/c".to_owned(),
            "ln -sfn {dep:brotli}/include deps/brotli/c/include".to_owned(),
        ];
        let mut prod = product(&["brotli-module"]);
        prod.bundled.clear();
        let reg = Registry::from_targets(vec![dep("brotli", &[]), comp, prod]).unwrap();
        let tree = "/root/.phprt/php-8.5.12";
        let commands = folded_prepare_commands(
            &reg,
            "php",
            reg.product_any().unwrap(),
            &Selection::default(),
            Path::new("/root"),
            tree,
            Path::new(tree),
            &node_ctx()
                .deps
                .iter()
                .map(|(name, prefix)| (name.clone(), prefix.clone()))
                .collect(),
            Path::new("/opt"),
        )
        .unwrap();
        let lines: Vec<_> = commands
            .iter()
            .map(|command| match command {
                Cmd::Shell(line) => line.clone(),
                other => panic!("prepare 必须是 shell：{other:?}"),
            })
            .collect();
        assert_eq!(
            lines,
            [
                "cd /root/.phprt/build/build-php@8.5/brotli-module/brotli-module-1.0 && mkdir -p deps/brotli/c",
                "cd /root/.phprt/build/build-php@8.5/brotli-module/brotli-module-1.0 && ln -sfn /opt/brotli-1/include deps/brotli/c/include",
            ]
        );
    }

    #[test]
    fn folded_external_component_is_copied_into_product_tree() {
        let mut comp = external("brotli-module", &["brotli"], &[]);
        comp.modes = vec!["static".into()];
        comp.default_mode = "static".into();
        comp.prepare = vec!["touch patched".to_owned()];
        let mut prod = product(&["brotli-module"]);
        prod.bundled.clear();
        prod.profile.bundled_path = "ext/{name}".into();
        let reg = Registry::from_targets(vec![dep("brotli", &[]), comp, prod]).unwrap();
        let tree = "/root/.phprt/php-8.5.12";
        let commands = folded_prepare_commands(
            &reg,
            "php",
            reg.product_any().unwrap(),
            &Selection::default(),
            Path::new("/root"),
            tree,
            Path::new(tree),
            &node_ctx()
                .deps
                .iter()
                .map(|(name, prefix)| (name.clone(), prefix.clone()))
                .collect(),
            Path::new("/opt"),
        )
        .unwrap();
        let lines: Vec<_> = commands
            .iter()
            .map(|command| match command {
                Cmd::Shell(line) => line.clone(),
                other => panic!("prepare 必须是 shell：{other:?}"),
            })
            .collect();
        assert_eq!(lines.len(), 3, "{lines:#?}");
        assert!(lines[0].contains("make distclean"), "{lines:#?}");
        assert!(lines[1].contains("touch patched"), "{lines:#?}");
        assert!(lines[2].contains("cp -a"), "{lines:#?}");
        assert!(lines[2].contains("ext/brotli-module"), "{lines:#?}");
        assert!(
            lines[2].contains("/root/.phprt/build/build-php@8.5/brotli-module/brotli-module-1.0"),
            "{lines:#?}"
        );
    }

    #[test]
    fn folded_external_component_source_path_overrides_product_tree_destination() {
        let mut comp = external("demo", &[], &[]);
        comp.modes = vec!["static".into()];
        comp.default_mode = "static".into();
        comp.source_path = "ext/custom".into();
        let mut prod = product(&["demo"]);
        prod.bundled.clear();
        prod.profile.bundled_path = "ext/{name}".into();
        let reg = Registry::from_targets(vec![comp, prod]).unwrap();
        let tree = "/root/.phprt/php-8.5.12";
        let commands = folded_prepare_commands(
            &reg,
            "php",
            reg.product_any().unwrap(),
            &Selection::default(),
            Path::new("/root"),
            tree,
            Path::new(tree),
            &BTreeMap::new(),
            Path::new("/opt"),
        )
        .unwrap();
        let lines: Vec<_> = commands
            .iter()
            .map(|command| match command {
                Cmd::Shell(line) => line.clone(),
                other => panic!("prepare 必须是 shell：{other:?}"),
            })
            .collect();
        assert_eq!(lines.len(), 2, "{lines:#?}");
        assert!(lines[1].contains("cp -a"), "{lines:#?}");
        assert!(lines[1].contains("ext/custom "), "{lines:#?}");
        assert!(!lines[1].contains("ext/demo"), "{lines:#?}");
    }

    #[test]
    fn signature_follows_merged_configure_options() {
        let mut prod = product(&[]);
        prod.bundled.clear();
        prod.configure = vec!["./configure".to_owned()];
        prod.configure_options.insert(
            "--with-ld-opt".to_owned(),
            vec!["-L{dep:libssl}/lib".to_owned()],
        );
        let reg = Registry::from_targets(vec![dep("libssl", &[]), prod]).unwrap();
        let target = reg.product_any().unwrap();
        let ctx = node_ctx();

        let sig = |target: &Target| {
            let args = render::product_configure_options(&reg, target, &ctx).unwrap();
            let commands = vec![Cmd::Program {
                program: "./configure".to_owned(),
                args,
            }];
            sig_of(
                &reg,
                target,
                &commands,
                None,
                &BTreeMap::new(),
                &BTreeSet::new(),
            )
        };

        let before = sig(target);
        assert!(
            before.contains("arg=--with-ld-opt=-L/opt/libssl-1/lib\n"),
            "{before}"
        );

        // 合并后的值变了，构建签名跟着变。
        let mut more = target.clone();
        more.configure_options
            .get_mut("--with-ld-opt")
            .unwrap()
            .push("-L{dep:libssl}/lib".to_owned());
        assert_ne!(before, sig(&more));
    }

    #[test]
    fn signature_changes_with_build_environment() {
        let reg = fixture();
        let def = component_def(&["phpize", "make"]);
        let ctx = node_ctx();
        let node = bundled("curl", &["libcurl"], &[]);
        let commands = component_commands(&node, &def, &[], &ctx, &reg).unwrap();
        let host = sig_of(
            &reg,
            &node,
            &commands,
            None,
            &BTreeMap::new(),
            &BTreeSet::new(),
        );
        let oci = sig_of_with_build(
            &reg,
            &node,
            &commands,
            None,
            &BTreeMap::new(),
            &BTreeSet::new(),
            "oci:sha256:aa",
        );
        assert_ne!(host, oci);
        assert!(oci.contains("build=oci:sha256:aa"));
        assert!(!host.contains("build="));
    }

    #[test]
    fn signature_changes_when_prepare_changes() {
        let reg = fixture();
        let def = component_def(&["phpize", "make"]);
        let ctx = node_ctx();

        let mut first = bundled("curl", &["libcurl"], &[]);
        first.prepare = vec!["echo one".into()];
        let commands = component_commands(&first, &def, &[], &ctx, &reg).unwrap();
        let sig_a = sig_of(
            &reg,
            &first,
            &commands,
            None,
            &BTreeMap::new(),
            &BTreeSet::new(),
        );

        let mut second = first.clone();
        second.prepare = vec!["echo two".into()];
        let commands = component_commands(&second, &def, &[], &ctx, &reg).unwrap();
        let sig_b = sig_of(
            &reg,
            &second,
            &commands,
            None,
            &BTreeMap::new(),
            &BTreeSet::new(),
        );

        assert_ne!(sig_a, sig_b);
        assert!(sig_a.contains("shell=echo one"));
        assert!(sig_b.contains("shell=echo two"));
    }

    #[test]
    fn signature_changes_when_copy_from_content_changes() {
        let root = std::env::temp_dir().join(format!("phprt-sig-copy-{}", std::process::id()));
        let _ = fs::remove_dir_all(&root);

        let mut sources = Vec::new();
        for content in ["first", "second"] {
            let dir = root.join(format!("src-{content}"));
            fs::create_dir_all(&dir).unwrap();
            fs::write(dir.join("foo.c"), content).unwrap();
            sources.push(dir);
        }
        let hash_a = source_sig(&sources[0]).unwrap();
        let hash_b = source_sig(&sources[1]).unwrap();
        assert_ne!(hash_a, hash_b);

        let reg = fixture();
        let target = bundled("curl", &["libcurl"], &[]);
        let sig_a = sig_of(
            &reg,
            &target,
            &[],
            Some(&hash_a),
            &BTreeMap::new(),
            &BTreeSet::new(),
        );
        let sig_b = sig_of(
            &reg,
            &target,
            &[],
            Some(&hash_b),
            &BTreeMap::new(),
            &BTreeSet::new(),
        );
        assert_ne!(sig_a, sig_b);
        assert!(sig_a.contains(&format!("copy-from={hash_a}")));

        // 同样的内容重复计算，签名稳定。
        assert_eq!(hash_a, source_sig(&sources[0]).unwrap());

        fs::remove_dir_all(&root).unwrap();
    }

    #[test]
    fn signature_follows_dep_version_and_dep_signature() {
        let sel = Selection::default();
        let features = BTreeMap::new();

        let reg = Registry::from_targets(vec![
            dep("libcurl", &[]),
            bundled("curl", &["libcurl"], &[]),
            product(&["curl"]),
        ])
        .unwrap();
        let component = reg.get("component:curl").unwrap();
        let deps = link_closure(&reg, &sel, &features, component).unwrap();
        let ctx = node_ctx();
        let def = reg.product_mode(component, "shared").unwrap();
        let commands = component_commands(component, def, &[], &ctx, &reg).unwrap();
        let sig_v1 = sig_of(&reg, component, &commands, None, &BTreeMap::new(), &deps);
        assert!(sig_v1.contains("dep=libcurl 1\n"));

        // dep 版本变化，下游签名变化。
        let reg = Registry::from_targets(vec![
            dep("libcurl-2", &[]),
            bundled("curl", &["libcurl-2"], &[]),
            product(&["curl"]),
        ])
        .unwrap();
        let component = reg.get("component:curl").unwrap();
        let deps = link_closure(&reg, &sel, &features, component).unwrap();
        let def = reg.product_mode(component, "shared").unwrap();
        let commands = component_commands(component, def, &[], &ctx, &reg).unwrap();
        let sig_v2 = sig_of(&reg, component, &commands, None, &BTreeMap::new(), &deps);
        assert_ne!(sig_v1, sig_v2);

        // dep 构建签名变化（版本没变），下游签名也要变化。
        let reg = Registry::from_targets(vec![
            dep("libcurl", &[]),
            bundled("curl", &["libcurl"], &[]),
            product(&["curl"]),
        ])
        .unwrap();
        let component = reg.get("component:curl").unwrap();
        let deps = link_closure(&reg, &sel, &features, component).unwrap();
        let ctx = node_ctx();
        let def = reg.product_mode(component, "shared").unwrap();
        let commands = component_commands(component, def, &[], &ctx, &reg).unwrap();
        let mut dep_sigs = BTreeMap::new();
        dep_sigs.insert(
            ("libcurl".to_owned(), Some(Variant::Shared)),
            "old-dep-sig".into(),
        );
        let sig_old = sig_of(&reg, component, &commands, None, &dep_sigs, &deps);
        dep_sigs.insert(
            ("libcurl".to_owned(), Some(Variant::Shared)),
            "new-dep-sig".into(),
        );
        let sig_new = sig_of(&reg, component, &commands, None, &dep_sigs, &deps);
        assert_ne!(sig_old, sig_new);
        assert!(sig_new.contains("dep-sig=new-dep-sig"));
    }

    #[test]
    fn signature_includes_component_dependency_version_and_signature() {
        let sel = Selection::default();
        let mut curl = bundled("curl", &["libcurl"], &[]);
        curl.version = "8.5.12".into();
        let mut child = external("swoole", &[], &[]);
        child.version = "6.2.7".into();
        child.component_needs = vec!["curl".into()];
        let reg = Registry::from_targets(vec![
            dep("libcurl", &[]),
            curl,
            child.clone(),
            product(&["swoole", "curl"]),
        ])
        .unwrap();
        let target = reg.component("swoole").unwrap();
        let component_deps = component_dependency_names(&reg, &sel, target).unwrap();
        assert_eq!(
            component_deps.iter().cloned().collect::<Vec<_>>(),
            vec!["curl".to_owned()]
        );
        let commands = vec![Cmd::Shell("make".into())];
        let mut dep_sigs = BTreeMap::new();
        dep_sigs.insert(
            ("curl".to_owned(), Some(Variant::Static)),
            "curl-sig-a".into(),
        );
        let sig_with = |reg: &Registry, target: &Target, dep_sigs: &BTreeMap<DepKey, String>| {
            signature(
                reg,
                target,
                &SigInputs {
                    strategy: Some(Strategy::Standalone),
                    variant: Some(Variant::Shared),
                    commands: &commands,
                    env: &BTreeMap::new(),
                    artifacts: &[],
                    copy_from: None,
                    dep_sigs,
                    deps: &BTreeSet::new(),
                    component_deps: &component_deps,
                    tools: &[],
                    tool_sigs: &BTreeMap::new(),
                    build: "host",
                },
            )
            .unwrap()
        };
        let sig_a = sig_with(&reg, target, &dep_sigs);
        assert!(sig_a.contains("component=curl 8.5.12"), "{sig_a}");
        assert!(sig_a.contains("component-sig=curl-sig-a"), "{sig_a}");
        dep_sigs.insert(
            ("curl".to_owned(), Some(Variant::Static)),
            "curl-sig-b".into(),
        );
        let sig_b = sig_with(&reg, target, &dep_sigs);
        assert_ne!(sig_a, sig_b);
        assert!(sig_b.contains("component-sig=curl-sig-b"), "{sig_b}");

        let mut newer = bundled("curl", &["libcurl"], &[]);
        newer.version = "8.5.13".into();
        let reg2 = Registry::from_targets(vec![
            dep("libcurl", &[]),
            newer,
            child,
            product(&["swoole", "curl"]),
        ])
        .unwrap();
        let sig_c = sig_with(&reg2, reg2.component("swoole").unwrap(), &dep_sigs);
        assert_ne!(sig_b, sig_c);
        assert!(sig_c.contains("component=curl 8.5.13"), "{sig_c}");
    }

    #[test]
    fn unselected_feature_does_not_change_signature() {
        let sel = Selection::default();
        let features = BTreeMap::new();
        let ctx = node_ctx();

        let mut with_feature = external("curl", &["libcurl"], &[]);
        with_feature.features.insert(
            "extra".into(),
            crate::recipe::Feature {
                needs: vec!["libextra".into()],
                ..Default::default()
            },
        );
        let mut prod = product(&["curl"]);
        prod.bundled.clear();
        let reg = Registry::from_targets(vec![
            dep("libcurl", &[]),
            dep("libextra", &[]),
            with_feature,
            prod,
        ])
        .unwrap();
        let component = reg.get("component:curl").unwrap();
        let deps = link_closure(&reg, &sel, &features, component).unwrap();
        let def = reg.product_mode(component, "shared").unwrap();
        let commands = component_commands(component, def, &[], &ctx, &reg).unwrap();
        let sig_with = sig_of(&reg, component, &commands, None, &BTreeMap::new(), &deps);

        // 同样的组件，但没有那个未启用的 feature 定义。
        let plain = external("curl", &["libcurl"], &[]);
        let mut prod = product(&["curl"]);
        prod.bundled.clear();
        let reg =
            Registry::from_targets(vec![dep("libcurl", &[]), dep("libextra", &[]), plain, prod])
                .unwrap();
        let component = reg.get("component:curl").unwrap();
        let deps = link_closure(&reg, &sel, &features, component).unwrap();
        let def = reg.product_mode(component, "shared").unwrap();
        let commands = component_commands(component, def, &[], &ctx, &reg).unwrap();
        let sig_without = sig_of(&reg, component, &commands, None, &BTreeMap::new(), &deps);

        assert_eq!(sig_with, sig_without);
    }

    #[test]
    fn same_inputs_produce_same_signature() {
        let reg = fixture();
        let target = bundled("curl", &["libcurl"], &[]);
        let commands = vec![Cmd::Shell("make".into())];
        let deps: BTreeSet<String> = ["libcurl"].iter().map(|s| s.to_string()).collect();
        let dep_sigs: BTreeMap<DepKey, String> = [(
            ("libcurl".to_string(), Some(Variant::Shared)),
            "dep-sig".to_string(),
        )]
        .into();
        let sig_a = sig_of(&reg, &target, &commands, None, &dep_sigs, &deps);
        let sig_b = sig_of(&reg, &target, &commands, None, &dep_sigs, &deps);
        assert_eq!(sig_a, sig_b);
    }

    #[test]
    fn profile_actions_run_in_declared_order() {
        let reg = fixture();
        let target = bundled("curl", &["libcurl"], &[]);
        let def = component_def(&["step one", "step two"]);
        let mut target = target;
        target.prepare = vec!["prepare one".into(), "prepare two".into()];
        let commands =
            component_commands(&target, &def, &["--flag".to_string()], &node_ctx(), &reg).unwrap();

        let lines: Vec<String> = commands
            .iter()
            .map(|cmd| match cmd {
                Cmd::Shell(line) => line.clone(),
                Cmd::Program { .. } => panic!("组件动作不应出现 Program"),
            })
            .collect();
        assert_eq!(
            lines,
            vec!["prepare one", "prepare two", "step one", "step two"]
        );
    }

    #[test]
    fn profile_steps_change_updates_signature() {
        let reg = fixture();
        let target = bundled("curl", &["libcurl"], &[]);
        let ctx = node_ctx();

        let commands =
            component_commands(&target, &component_def(&["make"]), &[], &ctx, &reg).unwrap();
        let sig_a = sig_of(
            &reg,
            &target,
            &commands,
            None,
            &BTreeMap::new(),
            &BTreeSet::new(),
        );

        let commands = component_commands(
            &target,
            &component_def(&["make", "make check"]),
            &[],
            &ctx,
            &reg,
        )
        .unwrap();
        let sig_b = sig_of(
            &reg,
            &target,
            &commands,
            None,
            &BTreeMap::new(),
            &BTreeSet::new(),
        );

        assert_ne!(sig_a, sig_b);
        assert!(sig_a.contains("shell=make"));
        assert!(sig_b.contains("shell=make check"));
    }
    #[test]
    fn requests_union_main_static_and_shared_component() {
        let plugin = external("plugin", &["openssl"], &[]);
        let mut prod = product(&[]);
        prod.bundled.clear();
        prod.components = vec!["plugin".into()];
        prod.needs = vec!["openssl".into()];
        let reg = Registry::from_targets(vec![dep("openssl", &[]), plugin, prod]).unwrap();
        let order: Vec<&Target> = ["dep:openssl", "component:plugin", "product:php@8.5.12"]
            .iter()
            .map(|id| reg.get(id).unwrap())
            .collect();

        let requests = variant_requests(
            &reg,
            &Selection::default(),
            &BTreeMap::new(),
            &order,
            Variant::Static,
            &BTreeMap::new(),
        )
        .unwrap();
        // 主 unit 的 openssl 要 static；独立组件 plugin 要 shared。
        assert!(requests["openssl"].contains_key(&Some(Variant::Static)));
        assert!(requests["openssl"].contains_key(&Some(Variant::Shared)));
    }

    #[test]
    fn dep_without_declared_variants_is_recorded_once() {
        // 纯数据包：没有 .a / .so，shared / static 都不声明，只建一份。
        let mut data = dep("data", &[]);
        if let Some(crate::flow::BuildFlow::Autoconf(flow)) = &mut data.build {
            flow.shared = None;
            flow.static_ = None;
        }
        let plugin = external("plugin", &["data"], &[]);
        let mut prod = product(&[]);
        prod.bundled.clear();
        prod.needs = vec!["data".into()];
        prod.components = vec!["plugin".into()];
        let reg = Registry::from_targets(vec![data, plugin, prod]).unwrap();
        let order: Vec<&Target> = ["dep:data", "component:plugin", "product:php@8.5.12"]
            .iter()
            .map(|id| reg.get(id).unwrap())
            .collect();

        // 主 unit 要 static、独立组件要 shared，数据包仍然只有一条。
        let requests = variant_requests(
            &reg,
            &Selection::default(),
            &BTreeMap::new(),
            &order,
            Variant::Static,
            &BTreeMap::new(),
        )
        .unwrap();
        assert_eq!(requests["data"].len(), 1, "{:?}", requests["data"]);
        assert!(requests["data"].contains_key(&None));
    }

    #[test]
    fn a_dep_with_one_declared_variant_is_used_as_is() {
        let mut static_only = dep("static-only", &[]);
        if let Some(crate::flow::BuildFlow::Autoconf(flow)) = &mut static_only.build {
            flow.shared = None;
        }
        let mut prod = product(&[]);
        prod.needs = vec!["static-only".into()];
        let reg = Registry::from_targets(vec![static_only, prod]).unwrap();
        let order: Vec<&Target> = ["dep:static-only", "product:php@8.5.12"]
            .iter()
            .map(|id| reg.get(id).unwrap())
            .collect();
        let requests = variant_requests(
            &reg,
            &Selection::default(),
            &BTreeMap::new(),
            &order,
            Variant::Shared,
            &BTreeMap::new(),
        )
        .unwrap();
        assert!(requests["static-only"].contains_key(&Some(Variant::Static)));
        assert!(!requests["static-only"].contains_key(&Some(Variant::Shared)));
    }

    #[test]
    fn explicit_variant_overrides_automatic_requests() {
        let mut prod = product(&[]);
        prod.needs = vec!["openssl".into()];
        let reg = Registry::from_targets(vec![dep("openssl", &[]), prod]).unwrap();
        let order: Vec<&Target> = ["dep:openssl", "product:php@8.5.12"]
            .iter()
            .map(|id| reg.get(id).unwrap())
            .collect();
        let mut sel = Selection::default();
        sel.dep_intents.insert(
            "openssl".into(),
            crate::recipe::DepIntent {
                variant: Some("static".into()),
                ..Default::default()
            },
        );
        let requests = variant_requests(
            &reg,
            &sel,
            &BTreeMap::new(),
            &order,
            Variant::Shared,
            &BTreeMap::new(),
        )
        .unwrap();
        assert_eq!(
            requests["openssl"].keys().copied().collect::<Vec<_>>(),
            vec![Some(Variant::Static)]
        );
    }

    #[test]
    fn explicit_variant_must_be_declared_by_the_dep() {
        let mut static_only = dep("static-only", &[]);
        if let Some(crate::flow::BuildFlow::Autoconf(flow)) = &mut static_only.build {
            flow.shared = None;
        }
        let mut prod = product(&[]);
        prod.needs = vec!["static-only".into()];
        let reg = Registry::from_targets(vec![static_only, prod]).unwrap();
        let order: Vec<&Target> = ["dep:static-only", "product:php@8.5.12"]
            .iter()
            .map(|id| reg.get(id).unwrap())
            .collect();
        let mut sel = Selection::default();
        sel.dep_intents.insert(
            "static-only".into(),
            crate::recipe::DepIntent {
                variant: Some("shared".into()),
                ..Default::default()
            },
        );
        let err = variant_requests(
            &reg,
            &sel,
            &BTreeMap::new(),
            &order,
            Variant::Shared,
            &BTreeMap::new(),
        )
        .unwrap_err()
        .to_string();
        assert!(err.contains("只声明 static"), "{err}");
    }

    #[test]
    fn bundle_variant_can_select_static_for_shared_main_unit() {
        let mut prod = product(&[]);
        prod.needs = vec!["openssl".into()];
        let reg = Registry::from_targets(vec![dep("openssl", &[]), prod]).unwrap();
        let order: Vec<&Target> = ["dep:openssl", "product:php@8.5.12"]
            .iter()
            .map(|id| reg.get(id).unwrap())
            .collect();
        let variants = BTreeMap::from([("openssl".into(), "static".into())]);
        let requests = variant_requests(
            &reg,
            &Selection::default(),
            &BTreeMap::new(),
            &order,
            Variant::Shared,
            &variants,
        )
        .unwrap();
        assert_eq!(
            requests["openssl"].keys().copied().collect::<Vec<_>>(),
            vec![Some(Variant::Static)]
        );
    }

    #[test]
    fn bundle_shared_does_not_downgrade_static_intent() {
        let mut prod = product(&[]);
        prod.needs = vec!["openssl".into()];
        let reg = Registry::from_targets(vec![dep("openssl", &[]), prod]).unwrap();
        let order: Vec<&Target> = ["dep:openssl", "product:php@8.5.12"]
            .iter()
            .map(|id| reg.get(id).unwrap())
            .collect();
        let variants = BTreeMap::from([("openssl".into(), "shared".into())]);
        let requests = variant_requests(
            &reg,
            &Selection::default(),
            &BTreeMap::new(),
            &order,
            Variant::Static,
            &variants,
        )
        .unwrap();
        assert_eq!(
            requests["openssl"].keys().copied().collect::<Vec<_>>(),
            vec![Some(Variant::Static)]
        );
    }

    #[test]
    fn explicit_variant_overrides_bundle_default() {
        let mut prod = product(&[]);
        prod.needs = vec!["openssl".into()];
        let reg = Registry::from_targets(vec![dep("openssl", &[]), prod]).unwrap();
        let order: Vec<&Target> = ["dep:openssl", "product:php@8.5.12"]
            .iter()
            .map(|id| reg.get(id).unwrap())
            .collect();
        let mut sel = Selection::default();
        sel.dep_intents.insert(
            "openssl".into(),
            crate::recipe::DepIntent {
                variant: Some("shared".into()),
                ..Default::default()
            },
        );
        let variants = BTreeMap::from([("openssl".into(), "static".into())]);
        let requests = variant_requests(
            &reg,
            &sel,
            &BTreeMap::new(),
            &order,
            Variant::Shared,
            &variants,
        )
        .unwrap();
        assert_eq!(
            requests["openssl"].keys().copied().collect::<Vec<_>>(),
            vec![Some(Variant::Shared)]
        );
    }

    #[test]
    fn bundle_variant_must_be_declared_by_the_dep() {
        let mut static_only = dep("static-only", &[]);
        if let Some(crate::flow::BuildFlow::Autoconf(flow)) = &mut static_only.build {
            flow.shared = None;
        }
        let mut prod = product(&[]);
        prod.needs = vec!["static-only".into()];
        let reg = Registry::from_targets(vec![static_only, prod]).unwrap();
        let order: Vec<&Target> = ["dep:static-only", "product:php@8.5.12"]
            .iter()
            .map(|id| reg.get(id).unwrap())
            .collect();
        let variants = BTreeMap::from([("static-only".into(), "shared".into())]);
        let err = variant_requests(
            &reg,
            &Selection::default(),
            &BTreeMap::new(),
            &order,
            Variant::Shared,
            &variants,
        )
        .unwrap_err()
        .to_string();
        assert!(err.contains("bundle [dep_options]"), "{err}");
        assert!(err.contains("只声明 static"), "{err}");
    }

    #[test]
    fn glob_match_supports_multiple_wildcards() {
        assert!(glob_match("*.so*", "libdemo.so.1.0"));
        assert!(glob_match("lib*.so*", "libz.so.1.3.1.zlib-ng"));
        assert!(!glob_match("*.so*", "libdemo.a"));
        assert!(glob_match_path(
            "lib/private/*.so*",
            "lib/private/libssl.so.3"
        ));
    }

    #[test]
    fn origin_to_builds_origin_relative_path() {
        assert_eq!(
            origin_to(Path::new("/t/bin"), Path::new("/t/lib/phprt")),
            "$ORIGIN/../lib/phprt"
        );
        assert_eq!(
            origin_to(
                Path::new("/t/lib/php/extensions/x"),
                Path::new("/t/lib/phprt")
            ),
            "$ORIGIN/../../../phprt"
        );
        assert_eq!(
            origin_to(Path::new("/t/lib"), Path::new("/t/lib")),
            "$ORIGIN"
        );
    }

    #[test]
    fn dedupe_rpath_keeps_order_and_drops_duplicates() {
        assert_eq!(
            dedupe_rpath(vec!["$ORIGIN/a:$ORIGIN/b".into(), "$ORIGIN/a".into()]),
            "$ORIGIN/a:$ORIGIN/b"
        );
    }

    #[test]
    fn component_facts_keep_explicit_component_artifacts_separate() {
        let dir = std::env::temp_dir().join(format!(
            "phprt-component-facts-{}-{}",
            std::process::id(),
            std::time::SystemTime::now()
                .duration_since(std::time::UNIX_EPOCH)
                .unwrap()
                .as_nanos()
        ));
        fs::create_dir_all(dir.join("modules")).unwrap();
        fs::write(dir.join("modules/a.so"), "").unwrap();
        fs::write(dir.join("modules/b.so"), "").unwrap();

        let mode = ProfileMode {
            strategy: "fold".into(),
            artifacts: vec!["modules/*.so".into()],
            ..ProfileMode::default()
        };
        let mut profile = Profile::default();
        profile.modes.insert("dynamic".into(), mode.clone());

        let mut product = product(&["a", "b"]);
        product.name = "nginx".into();
        product.version = "1.29.8".into();
        product.series = "1.29".into();
        product.profile = profile;
        product.domain = None;
        let component = |name: &str, artifact: &str| Target {
            kind: Kind::Component,
            name: name.into(),
            product: "nginx".into(),
            source: "external".into(),
            modes: vec!["dynamic".into()],
            default_mode: "dynamic".into(),
            artifacts: vec![artifact.into()],
            ..blank()
        };
        let reg = Registry::from_targets(vec![
            product,
            component("a", "modules/a.so"),
            component("b", "modules/b.so"),
        ])
        .unwrap();
        let facts = component_facts(
            &reg,
            reg.product_any().unwrap(),
            &Selection::default(),
            &dir,
            &BTreeMap::new(),
        )
        .unwrap();
        let by_name: BTreeMap<&str, Vec<String>> = facts
            .iter()
            .map(|facts| (facts.name.as_str(), facts.artifacts.clone()))
            .collect();
        assert_eq!(by_name["a"], ["modules/a.so"]);
        assert_eq!(by_name["b"], ["modules/b.so"]);
        let _ = fs::remove_dir_all(&dir);
    }

    #[test]
    fn write_entry_uses_bundle_entry_override() {
        let root = std::env::temp_dir().join(format!(
            "phprt-entry-override-{}-{}",
            std::process::id(),
            std::time::SystemTime::now()
                .duration_since(std::time::UNIX_EPOCH)
                .unwrap()
                .as_nanos()
        ));
        let _ = fs::remove_dir_all(&root);
        fs::create_dir_all(&root).unwrap();
        let repo = PathBuf::from(env!("CARGO_MANIFEST_DIR"));
        let mut product = blank();
        product.kind = Kind::Product;
        product.name = "php".into();
        product.series = "8.6".into();
        product.version = "8.6.1".into();
        product.recipe = repo
            .join("packages/product/php-8.6/php.star")
            .display()
            .to_string();
        product.profile.entry = "myphp-{series}".into();
        product.profile.entry_template = "entry.sh".into();
        product.domain = Some(serde_json::json!({
            "sapi": {
                "cli": {
                    "entry": "myphp-{series}",
                    "entry_template": "entry.sh"
                },
                "fpm": {}
            }
        }));
        product.selected_sections.insert(
            "sapi".into(),
            BTreeMap::from([("cli".into(), BTreeMap::new())]),
        );

        write_entry(&root, &product, "php", "php@8.6").unwrap();
        let default_entry = root.join("myphp-8.6");
        assert!(default_entry.is_file());
        assert!(!root.join("myphp-zts-8.6").exists());
        let text = fs::read_to_string(&default_entry).unwrap();
        assert!(text.contains("PREFIX=\"$PHPRT_ROOT/php-8.6.1\""), "{text}");

        product.entry_override = "myphp-zts-{series}".into();
        write_entry(&root, &product, "php-zts-embed", "php-zts-embed@8.6").unwrap();
        let variant_entry = root.join("myphp-zts-8.6");
        assert!(variant_entry.is_file());
        let text = fs::read_to_string(&variant_entry).unwrap();
        assert!(
            text.contains("PREFIX=\"$PHPRT_ROOT/php-zts-embed-8.6.1\""),
            "{text}"
        );
        let text = fs::read_to_string(&default_entry).unwrap();
        assert!(text.contains("PREFIX=\"$PHPRT_ROOT/php-8.6.1\""), "{text}");
        let _ = fs::remove_dir_all(&root);
    }
}
