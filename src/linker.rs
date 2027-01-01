//! Toolchain 能力表与 Linker 选择。
//!
//! 三层分开：
//! - 能力表 `packages/toolchain.toml`：有哪些具名 Linker、在哪些平台可用、探测哪个
//!   可执行文件，以及每种 Build Flow 怎么注入。
//! - 选择：bundle 全局 `[toolchain]` 给偏好和有序回退，`--linker` 给强制选择。
//! - 机制：这里实现固定的几种 method（`env` / `cmake_variable` / `cmake_flags`）。
//!
//! `system` 是保留值，表示不注入、不探测、不装包；它不写进能力表。

use std::collections::BTreeMap;
use std::fs;
use std::path::Path;

use anyhow::{Context, Result, anyhow, bail};
use phprt_build::Cmd;

use crate::flow::{BuildFlow, FlowPlan};
use crate::recipe::Kind;
use crate::version::compare_to_bound;

/// 整个 `packages/toolchain.toml`。
#[derive(Debug, Clone, Default)]
pub struct Table {
    /// 配置名 -> 能力。
    pub linkers: BTreeMap<String, Entry>,
    /// Flow 类型 -> 接入声明。
    pub flows: BTreeMap<FlowKind, FlowSpec>,
}

/// 一个具名 Linker 的能力。
#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub struct Entry {
    /// 缺命令探测顺序：取第一个存在且可执行的文件。
    pub executables: Vec<String>,
    /// 允许的构建平台；空表示全部。
    pub platforms: Vec<String>,
}

/// recipe 声明的 Build Flow；组件按 Autoconf 处理（它的 steps 里跑 configure）。
#[derive(Debug, Clone, Copy, PartialEq, Eq, PartialOrd, Ord)]
pub enum FlowKind {
    Autoconf,
    Cmake,
    Meson,
    Script,
}

impl FlowKind {
    pub fn as_str(self) -> &'static str {
        match self {
            FlowKind::Autoconf => "autoconf",
            FlowKind::Cmake => "cmake",
            FlowKind::Meson => "meson",
            FlowKind::Script => "script",
        }
    }

    pub fn from_name(text: &str) -> Option<Self> {
        Self::parse(text)
    }

    fn parse(text: &str) -> Option<Self> {
        match text {
            "autoconf" => Some(FlowKind::Autoconf),
            "cmake" => Some(FlowKind::Cmake),
            "meson" => Some(FlowKind::Meson),
            "script" => Some(FlowKind::Script),
            _ => None,
        }
    }
}

/// method 是封闭集合；数据只选 method 和填参数。
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum Method {
    /// 把展开后的参数追加到环境变量末尾。
    Env { name: String, template: String },
    /// 生成 `-D<name>=<values[选中的名字]>`。
    CmakeVariable {
        name: String,
        values: BTreeMap<String, String>,
    },
    /// 合并进三个 `CMAKE_*_LINKER_FLAGS`。
    CmakeFlags { template: String },
}

/// CMake 规则的一条；env 规则归一成 `version = *`。
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Rule {
    pub version: VersionReq,
    pub method: Method,
}

/// 一种 Flow 的规则列表；autoconf / script 只有一条 `*` 规则。
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct FlowSpec {
    pub rules: Vec<Rule>,
}

/// CMake 版本条件。
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum VersionReq {
    Any,
    Cmp { op: Op, version: String },
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Op {
    Ge,
    Gt,
    Le,
    Lt,
    Eq,
}

impl VersionReq {
    pub fn matches(&self, cmake: Option<&str>) -> bool {
        match self {
            VersionReq::Any => true,
            VersionReq::Cmp { .. } => {
                let Some(cmake) = cmake else {
                    return false;
                };
                let (op, version) = match self {
                    VersionReq::Cmp { op, version } => (*op, version),
                    VersionReq::Any => unreachable!(),
                };
                let order = compare_to_bound(cmake, version);
                match op {
                    Op::Ge => order != std::cmp::Ordering::Less,
                    Op::Gt => order == std::cmp::Ordering::Greater,
                    Op::Le => order != std::cmp::Ordering::Greater,
                    Op::Lt => order == std::cmp::Ordering::Less,
                    Op::Eq => order == std::cmp::Ordering::Equal,
                }
            }
        }
    }

    fn is_any(&self) -> bool {
        matches!(self, VersionReq::Any)
    }
}

/// 选择来源。
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Source {
    Cli,
    /// 选中的工具链（`[compilers.<族>] linker`）自带的 Linker。
    Toolchain,
    Implicit,
}

impl Source {
    pub fn as_str(self) -> &'static str {
        match self {
            Source::Cli => "cli",
            Source::Toolchain => "toolchain",
            Source::Implicit => "implicit",
        }
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Strength {
    /// 未选择时跟随系统默认（`system`），不探测。
    Preference,
    /// 命令行或显式选择，不允许回退。
    Requirement,
}

impl Strength {
    pub fn as_str(self) -> &'static str {
        match self {
            Strength::Preference => "preference",
            Strength::Requirement => "requirement",
        }
    }
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub enum Candidate {
    System,
    Named(String),
}

impl Candidate {
    pub fn as_str(&self) -> &str {
        match self {
            Candidate::System => "system",
            Candidate::Named(name) => name,
        }
    }
}

/// 纯解析结果：某一层给出的请求。
#[derive(Debug, Clone)]
pub struct Request {
    pub strength: Strength,
    pub source: Source,
    /// 至少一项；第一项是首选。
    pub chain: Vec<Candidate>,
}

impl Request {
    pub fn chain_strings(&self) -> Vec<String> {
        self.chain.iter().map(|c| c.as_str().to_owned()).collect()
    }
}

#[derive(Debug, Clone)]
pub enum Tried {
    /// 平台不允许。
    Platform {
        name: String,
        platforms: Vec<String>,
    },
    /// 平台允许但可执行文件都不在。
    Missing {
        name: String,
        executables: Vec<String>,
    },
}

impl Tried {
    pub fn reason(&self) -> String {
        match self {
            Tried::Platform { name, platforms } => format!(
                "Linker {name} 不支持当前平台（支持：{}）",
                platforms.join("、")
            ),
            Tried::Missing { name, executables } => format!(
                "Linker {name} 的可执行文件不在 PATH（探测：{}）",
                executables.join("、")
            ),
        }
    }
}

/// 探测后的结果：本次实际用哪一个。
#[derive(Debug, Clone)]
pub enum Resolved {
    System {
        request: Request,
    },
    Named {
        name: String,
        entry: Entry,
        /// 实际存在的可执行文件。
        executable: String,
        /// 本次方案里声明的 Flow 接入方式。
        flows: BTreeMap<FlowKind, FlowSpec>,
        request: Request,
        used_fallback: bool,
    },
    /// plan 可以展示；install 报错。
    Unavailable {
        request: Request,
        tried: Vec<Tried>,
    },
}

impl Resolved {
    pub fn name(&self) -> Option<&str> {
        match self {
            Resolved::Named { name, .. } => Some(name),
            _ => None,
        }
    }

    pub fn request(&self) -> &Request {
        match self {
            Resolved::System { request }
            | Resolved::Named { request, .. }
            | Resolved::Unavailable { request, .. } => request,
        }
    }

    pub fn injected(&self) -> bool {
        matches!(self, Resolved::Named { .. })
    }

    /// 只用于展示；探测失败时返回 None。
    pub fn probe(&self) -> Option<Probed> {
        let Resolved::Named { executable, .. } = self else {
            return None;
        };
        let version = crate::tools::probe_program(executable, &["--version"]).ok()?;
        Some(Probed {
            executable: executable.clone(),
            version,
        })
    }
}

/// 探测结果：只用于展示和缺命令报告，不进构建身份。
#[derive(Debug, Clone)]
pub struct Probed {
    pub executable: String,
    pub version: String,
}

/// 一个节点实际采用的注入方式。
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum Usage {
    Env {
        name: String,
        value: String,
        /// 模板里 `{linker}` 之前的部分，用于冲突检测。
        prefix: String,
    },
    CmakeVariable {
        name: String,
        value: String,
    },
    CmakeFlags {
        value: String,
    },
}

impl Usage {
    /// plan 里节点那一行的简短用法。
    pub fn label(&self) -> String {
        match self {
            Usage::Env { name, .. } => format!("env:{name}"),
            Usage::CmakeVariable { value, .. } => format!("cmake-linker-type:{value}"),
            Usage::CmakeFlags { .. } => "cmake-flags".to_owned(),
        }
    }
}

/// `cmake_flags` 的固定契约：合并进这三个变量。
const CMAKE_FLAG_VARIABLES: [&str; 3] = [
    "CMAKE_EXE_LINKER_FLAGS",
    "CMAKE_SHARED_LINKER_FLAGS",
    "CMAKE_MODULE_LINKER_FLAGS",
];

impl Table {
    /// 读取并严格校验能力表；文件不存在按空表处理。
    ///
    /// 每次运行都要调用，即使本次选的是 `system`：文件坏了是 recipes 的 bug。
    /// `path` 是 `toolchain.toml`（`[linkers.*]`），`flow_path` 是 `buildflow.toml`（`[flow.*.linker]`）。
    pub fn load(path: &Path, flow_path: &Path) -> Result<Self> {
        let value = read_toml(path)?;
        let flows = read_toml(flow_path)?;
        Self::parse(&value, path, &flows, flow_path)
    }

    fn parse(
        value: &toml::Value,
        path: &Path,
        flow_value: &toml::Value,
        flow_path: &Path,
    ) -> Result<Self> {
        let table = value
            .as_table()
            .ok_or_else(|| anyhow!("{} 的顶层必须是表", path.display()))?;
        if table.contains_key("flow") {
            bail!(
                "{} 里不能写 [flow.*]：Build Flow 的接入声明在 {}",
                path.display(),
                flow_path.display()
            );
        }
        only_keys(table, &["linkers", "compilers"], path, "顶层")?;
        let flow_table = flow_value
            .as_table()
            .ok_or_else(|| anyhow!("{} 的顶层必须是表", flow_path.display()))?;
        // `[jobserver]` 由 jobserver::Rules 读取。
        only_keys(flow_table, &["flow", "jobserver"], flow_path, "顶层")?;

        let mut linkers = BTreeMap::new();
        if let Some(value) = table.get("linkers") {
            let entries = value
                .as_table()
                .ok_or_else(|| anyhow!("{} 的 linkers 必须是表", path.display()))?;
            for (name, value) in entries {
                validate_linker_name(name, path)?;
                linkers.insert(name.clone(), parse_entry(value, path, name)?);
            }
        }

        let mut flows = BTreeMap::new();
        if let Some(value) = flow_table.get("flow") {
            let path = flow_path;
            let entries = value
                .as_table()
                .ok_or_else(|| anyhow!("{} 的 flow 必须是表", path.display()))?;
            for (name, value) in entries {
                let kind = FlowKind::parse(name).ok_or_else(|| {
                    anyhow!(
                        "{} 的 flow.{name} 不是已知 Flow（可用：autoconf、cmake、script）",
                        path.display()
                    )
                })?;
                let spec = parse_flow(value, path, kind, &linkers)?;
                flows.insert(kind, spec);
            }
        }

        Ok(Table { linkers, flows })
    }

    /// 能力表里的名字，加上保留值 `system`；错误提示用。
    fn choices(&self) -> String {
        let mut parts = vec!["system".to_owned()];
        parts.extend(self.linkers.keys().cloned());
        parts.join("、")
    }
}

fn validate_linker_name(name: &str, path: &Path) -> Result<()> {
    if name == "system" {
        bail!(
            "{} 的 linkers.system 是保留值，不能作为具名 Linker",
            path.display()
        );
    }
    let mut chars = name.chars();
    let Some(first) = chars.next() else {
        bail!("{} 的 linkers 里有空名字", path.display());
    };
    if !first.is_ascii_lowercase() && !first.is_ascii_digit() {
        bail!(
            "{} 的 Linker 名 {name} 不合法：只能用小写字母、数字、_ 和 -，且不能以分隔符开头",
            path.display()
        );
    }
    if !chars.all(|ch| ch.is_ascii_lowercase() || ch.is_ascii_digit() || ch == '_' || ch == '-') {
        bail!(
            "{} 的 Linker 名 {name} 不合法：只能用小写字母、数字、_ 和 -",
            path.display()
        );
    }
    Ok(())
}

fn parse_entry(value: &toml::Value, path: &Path, name: &str) -> Result<Entry> {
    let table = value
        .as_table()
        .ok_or_else(|| anyhow!("{} 的 linkers.{name} 必须是表", path.display()))?;
    only_keys(
        table,
        &["executables", "platforms"],
        path,
        &format!("linkers.{name}"),
    )?;

    let executables = string_array(
        table
            .get("executables")
            .ok_or_else(|| anyhow!("{} 的 linkers.{name} 缺少 executables", path.display()))?,
        path,
        &format!("linkers.{name}.executables"),
    )?;
    if executables.is_empty() {
        bail!("{} 的 linkers.{name}.executables 不能为空", path.display());
    }
    for item in &executables {
        if item.contains('/') {
            bail!(
                "{} 的 linkers.{name}.executables 里的 {item} 不能带路径，只写命令名",
                path.display()
            );
        }
        if item.chars().any(char::is_whitespace) {
            bail!(
                "{} 的 linkers.{name}.executables 里的 {item} 不能含空白",
                path.display()
            );
        }
    }

    let platforms = match table.get("platforms") {
        Some(value) => {
            let list = string_array(value, path, &format!("linkers.{name}.platforms"))?;
            for platform in &list {
                if !matches!(platform.as_str(), "linux" | "macos" | "windows") {
                    bail!(
                        "{} 的 linkers.{name}.platforms 里的 {platform} 不合法，只能是 linux、macos 或 windows",
                        path.display()
                    );
                }
            }
            list
        }
        None => Vec::new(),
    };

    Ok(Entry {
        executables,
        platforms,
    })
}

fn parse_flow(
    value: &toml::Value,
    path: &Path,
    kind: FlowKind,
    linkers: &BTreeMap<String, Entry>,
) -> Result<FlowSpec> {
    let table = value
        .as_table()
        .ok_or_else(|| anyhow!("{} 的 flow.{} 必须是表", kind.as_str(), path.display()))?;
    // `ccwrap` 子表由 ccwrap::FlowRules 读取（只允许写在 flow.meson），`jobserver` 由 jobserver::Rules 读取。
    only_keys(
        table,
        &["linker", "ccwrap", "jobserver"],
        path,
        &format!("flow.{}", kind.as_str()),
    )?;
    let linker = table.get("linker").ok_or_else(|| {
        anyhow!(
            "{} 的 flow.{} 缺少 linker 声明",
            path.display(),
            kind.as_str()
        )
    })?;
    let linker = linker.as_table().ok_or_else(|| {
        anyhow!(
            "{} 的 flow.{}.linker 必须是表",
            path.display(),
            kind.as_str()
        )
    })?;

    if kind == FlowKind::Cmake {
        only_keys(linker, &["rules"], path, "flow.cmake.linker")?;
        let rules = linker
            .get("rules")
            .ok_or_else(|| anyhow!("{} 的 flow.cmake.linker 缺少 rules", path.display()))?;
        let rules = rules
            .as_array()
            .ok_or_else(|| anyhow!("{} 的 flow.cmake.linker.rules 必须是数组", path.display()))?;
        if rules.is_empty() {
            bail!("{} 的 flow.cmake.linker.rules 不能为空", path.display());
        }
        let mut parsed = Vec::with_capacity(rules.len());
        for (index, rule) in rules.iter().enumerate() {
            parsed.push(parse_rule(
                rule,
                path,
                kind,
                true,
                &format!("flow.cmake.linker.rules[{index}]"),
                linkers,
            )?);
        }
        validate_rules(&parsed, path)?;
        Ok(FlowSpec { rules: parsed })
    } else {
        if linker.contains_key("rules") {
            bail!(
                "{} 的 flow.{}.linker 只能写一条规则，不能写 rules",
                path.display(),
                kind.as_str()
            );
        }
        let rule = parse_rule(
            &toml::Value::Table(linker.clone()),
            path,
            kind,
            false,
            &format!("flow.{}.linker", kind.as_str()),
            linkers,
        )?;
        Ok(FlowSpec { rules: vec![rule] })
    }
}

fn parse_rule(
    value: &toml::Value,
    path: &Path,
    kind: FlowKind,
    allow_version: bool,
    label: &str,
    linkers: &BTreeMap<String, Entry>,
) -> Result<Rule> {
    let table = value
        .as_table()
        .ok_or_else(|| anyhow!("{} 的 {label} 必须是表", path.display()))?;
    let method = table
        .get("method")
        .and_then(toml::Value::as_str)
        .ok_or_else(|| anyhow!("{} 的 {label} 缺少 method", path.display()))?;

    let version = if allow_version {
        let text = table
            .get("version")
            .and_then(toml::Value::as_str)
            .ok_or_else(|| anyhow!("{} 的 {label} 缺少 version", path.display()))?;
        parse_version_req(text, path, label)?
    } else {
        if table.contains_key("version") {
            bail!(
                "{} 的 {label} 是 {} Flow，不能写 version",
                path.display(),
                kind.as_str()
            );
        }
        VersionReq::Any
    };

    let parsed = match method {
        "env" => {
            if kind == FlowKind::Cmake {
                bail!(
                    "{} 的 {label} 用了 method=env，但它只适用于 autoconf / meson / script",
                    path.display()
                );
            }
            only_keys(table, &["method", "name", "template"], path, label)?;
            let name = required_string(table, "name", path, label)?;
            valid_env_name(&name, path, label)?;
            let template = required_string(table, "template", path, label)?;
            validate_template(&template, path, label)?;
            Method::Env { name, template }
        }
        "cmake_variable" => {
            if kind != FlowKind::Cmake {
                bail!(
                    "{} 的 {label} 用了 method=cmake_variable，但它只适用于 cmake",
                    path.display()
                );
            }
            only_keys(table, &["method", "version", "name", "values"], path, label)?;
            let name = required_string(table, "name", path, label)?;
            let values = table
                .get("values")
                .and_then(toml::Value::as_table)
                .ok_or_else(|| anyhow!("{} 的 {label} 缺少 values 表", path.display()))?;
            let mut map = BTreeMap::new();
            for (key, value) in values {
                let text = value.as_str().ok_or_else(|| {
                    anyhow!("{} 的 {label}.values.{key} 必须是字符串", path.display())
                })?;
                if text.is_empty()
                    || !text
                        .chars()
                        .all(|ch| ch.is_ascii_uppercase() || ch.is_ascii_digit() || ch == '_')
                {
                    bail!(
                        "{} 的 {label}.values.{key}={text} 不合法，只能是大写字母、数字和 _",
                        path.display()
                    );
                }
                map.insert(key.clone(), text.to_owned());
            }
            for name in linkers.keys() {
                if !map.contains_key(name) {
                    bail!(
                        "{} 的 {label}.values 缺少 {name}：每个声明的 Linker 都要有一项",
                        path.display()
                    );
                }
            }
            for name in map.keys() {
                if !linkers.contains_key(name) {
                    bail!(
                        "{} 的 {label}.values.{name} 不是 [linkers.*] 里的名字",
                        path.display()
                    );
                }
            }
            Method::CmakeVariable { name, values: map }
        }
        "cmake_flags" => {
            if kind != FlowKind::Cmake {
                bail!(
                    "{} 的 {label} 用了 method=cmake_flags，但它只适用于 cmake",
                    path.display()
                );
            }
            only_keys(table, &["method", "version", "template"], path, label)?;
            let template = required_string(table, "template", path, label)?;
            validate_template(&template, path, label)?;
            Method::CmakeFlags { template }
        }
        other => bail!(
            "{} 的 {label} 的 method={other} 未知（可用：env、cmake_variable、cmake_flags）",
            path.display()
        ),
    };

    Ok(Rule {
        version,
        method: parsed,
    })
}

fn validate_rules(rules: &[Rule], path: &Path) -> Result<()> {
    if !rules.last().is_some_and(|rule| rule.version.is_any()) {
        bail!(
            "{} 的 flow.cmake.linker.rules 最后一条必须是 version = \"*\"",
            path.display()
        );
    }
    for (index, rule) in rules.iter().enumerate() {
        if rule.version.is_any() && index + 1 != rules.len() {
            bail!(
                "{} 的 flow.cmake.linker.rules[{index}] 是 version=\"*\" 但后面还有规则，后面的永远不会命中",
                path.display()
            );
        }
    }
    for left in 0..rules.len() {
        for right in left + 1..rules.len() {
            if rules[left].version.is_any() || rules[right].version.is_any() {
                continue;
            }
            if ranges_overlap(&rules[left].version, &rules[right].version) {
                bail!(
                    "{} 的 flow.cmake.linker.rules[{left}] 和 rules[{right}] 的版本区间重叠，\
                     会靠顺序掩盖矛盾",
                    path.display()
                );
            }
        }
    }
    Ok(())
}

fn parse_version_req(text: &str, path: &Path, label: &str) -> Result<VersionReq> {
    if text == "*" {
        return Ok(VersionReq::Any);
    }
    let (op, rest) = if let Some(rest) = text.strip_prefix(">=") {
        (Op::Ge, rest)
    } else if let Some(rest) = text.strip_prefix("<=") {
        (Op::Le, rest)
    } else if let Some(rest) = text.strip_prefix('>') {
        (Op::Gt, rest)
    } else if let Some(rest) = text.strip_prefix('<') {
        (Op::Lt, rest)
    } else if let Some(rest) = text.strip_prefix('=') {
        (Op::Eq, rest)
    } else {
        bail!(
            "{} 的 {label}.version={text} 不合法，只能是 * 或 >=、>、<=、<、= 加版本号",
            path.display()
        );
    };
    let rest = rest.trim();
    let segments: Vec<&str> = rest.split('.').collect();
    if segments.is_empty()
        || segments.len() > 3
        || segments
            .iter()
            .any(|item| item.is_empty() || !item.chars().all(|ch| ch.is_ascii_digit()))
    {
        bail!(
            "{} 的 {label}.version={text} 的版本号不合法，最多三段数字，如 3.29",
            path.display()
        );
    }
    Ok(VersionReq::Cmp {
        op,
        version: rest.to_owned(),
    })
}

/// 两条非 `*` 规则的版本范围是否有交集。
fn ranges_overlap(left: &VersionReq, right: &VersionReq) -> bool {
    let (left_low, left_high) = bounds(left);
    let (right_low, right_high) = bounds(right);
    let low = max_lower(left_low, right_low);
    let high = min_upper(left_high, right_high);
    match (low, high) {
        (None, _) | (_, None) => true,
        (Some((low, low_inclusive)), Some((high, high_inclusive))) => {
            match compare_to_bound(&low, &high) {
                std::cmp::Ordering::Less => true,
                std::cmp::Ordering::Greater => false,
                std::cmp::Ordering::Equal => low_inclusive && high_inclusive,
            }
        }
    }
}

type Bound = Option<(String, bool)>;

fn bounds(req: &VersionReq) -> (Bound, Bound) {
    match req {
        VersionReq::Any => (None, None),
        VersionReq::Cmp { op, version } => match op {
            Op::Ge => (Some((version.clone(), true)), None),
            Op::Gt => (Some((version.clone(), false)), None),
            Op::Le => (None, Some((version.clone(), true))),
            Op::Lt => (None, Some((version.clone(), false))),
            Op::Eq => (Some((version.clone(), true)), Some((version.clone(), true))),
        },
    }
}

fn max_lower(left: Bound, right: Bound) -> Bound {
    match (left, right) {
        (None, other) | (other, None) => other,
        (Some((left, left_inc)), Some((right, right_inc))) => {
            match compare_to_bound(&left, &right) {
                std::cmp::Ordering::Less => Some((right, right_inc)),
                std::cmp::Ordering::Greater => Some((left, left_inc)),
                std::cmp::Ordering::Equal => Some((left, left_inc && right_inc)),
            }
        }
    }
}

fn min_upper(left: Bound, right: Bound) -> Bound {
    match (left, right) {
        (None, other) | (other, None) => other,
        (Some((left, left_inc)), Some((right, right_inc))) => {
            match compare_to_bound(&left, &right) {
                std::cmp::Ordering::Less => Some((left, left_inc)),
                std::cmp::Ordering::Greater => Some((right, right_inc)),
                std::cmp::Ordering::Equal => Some((left, left_inc && right_inc)),
            }
        }
    }
}

/// 读一个 TOML 文件；不存在按空表处理。
pub(crate) fn read_toml(path: &Path) -> Result<toml::Value> {
    let text = match fs::read_to_string(path) {
        Ok(text) => text,
        Err(err) if err.kind() == std::io::ErrorKind::NotFound => {
            return Ok(toml::Value::Table(toml::Table::new()));
        }
        Err(err) => return Err(err).with_context(|| format!("读不到 {}", path.display())),
    };
    toml::from_str(&text).with_context(|| format!("{} 不是合法 TOML", path.display()))
}

fn only_keys(table: &toml::Table, allowed: &[&str], path: &Path, label: &str) -> Result<()> {
    for key in table.keys() {
        if !allowed.contains(&key.as_str()) {
            bail!(
                "{} 的 {label} 里有未知字段 {key}（允许：{}）",
                path.display(),
                allowed.join("、")
            );
        }
    }
    Ok(())
}

fn string_array(value: &toml::Value, path: &Path, label: &str) -> Result<Vec<String>> {
    let list = value
        .as_array()
        .ok_or_else(|| anyhow!("{} 的 {label} 必须是数组", path.display()))?;
    let mut out = Vec::with_capacity(list.len());
    for item in list {
        let text = item
            .as_str()
            .ok_or_else(|| anyhow!("{} 的 {label} 里必须是字符串", path.display()))?;
        out.push(text.to_owned());
    }
    Ok(out)
}

fn required_string(table: &toml::Table, key: &str, path: &Path, label: &str) -> Result<String> {
    let text = table
        .get(key)
        .and_then(toml::Value::as_str)
        .ok_or_else(|| anyhow!("{} 的 {label} 缺少 {key}", path.display()))?;
    if text.is_empty() {
        bail!("{} 的 {label}.{key} 不能为空", path.display());
    }
    Ok(text.to_owned())
}

fn valid_env_name(name: &str, path: &Path, label: &str) -> Result<()> {
    let mut chars = name.chars();
    let Some(first) = chars.next() else {
        bail!("{} 的 {label}.name 不能为空", path.display());
    };
    if !(first.is_ascii_alphabetic() || first == '_')
        || !chars.all(|ch| ch.is_ascii_alphanumeric() || ch == '_')
    {
        bail!(
            "{} 的 {label}.name={name} 不是合法的环境变量名",
            path.display()
        );
    }
    Ok(())
}

fn validate_template(template: &str, path: &Path, label: &str) -> Result<()> {
    if template.is_empty() {
        bail!("{} 的 {label}.template 不能为空", path.display());
    }
    if template.chars().any(char::is_whitespace) {
        bail!(
            "{} 的 {label}.template 不能含空白；需要多个参数时以后再加数组语法",
            path.display()
        );
    }
    let count = template.matches("{linker}").count();
    if count != 1 {
        bail!(
            "{} 的 {label}.template 必须且只能有一个 {{linker}} 占位符",
            path.display()
        );
    }
    let stripped = template.replace("{linker}", "");
    if stripped.contains('{') || stripped.contains('}') {
        bail!(
            "{} 的 {label}.template 里有未知占位符，只支持 {{linker}}",
            path.display()
        );
    }
    Ok(())
}

fn template_prefix(template: &str) -> String {
    template
        .split("{linker}")
        .next()
        .unwrap_or_default()
        .to_owned()
}

/// 由 CLI / 工具链得到本次请求；纯解析、不碰文件系统。
///
/// 优先级：`--linker` > 选中工具链自带的 Linker（`[compilers.<族>] linker`）>
/// `system`（能力表没有声明编译器族时）。两者都是硬要求：缺工具时报错，不回退。
/// Platform Bundle 不配置 Linker。
pub fn request(
    table: &Table,
    cli: Option<&str>,
    toolchain_linker: Option<&str>,
) -> Result<Request> {
    if let Some(text) = cli {
        let candidate = parse_candidate(table, text)?;
        return Ok(Request {
            strength: Strength::Requirement,
            source: Source::Cli,
            chain: vec![candidate],
        });
    }
    if let Some(text) = toolchain_linker {
        let candidate = parse_candidate(table, text)?;
        return Ok(Request {
            strength: Strength::Requirement,
            source: Source::Toolchain,
            chain: vec![candidate],
        });
    }
    Ok(Request {
        strength: Strength::Preference,
        source: Source::Implicit,
        chain: vec![Candidate::System],
    })
}

fn parse_candidate(table: &Table, text: &str) -> Result<Candidate> {
    if text.is_empty() {
        bail!("linker 不能为空；要跟随系统默认写 system");
    }
    if text == "system" {
        return Ok(Candidate::System);
    }
    if table.linkers.contains_key(text) {
        return Ok(Candidate::Named(text.to_owned()));
    }
    if text.contains('/') || text.contains('\\') {
        bail!(
            "linker={text} 不接受路径，只写能力表里的名字；可选：{}",
            table.choices()
        );
    }
    bail!("未知的 linker {text}；可选：{}", table.choices())
}

/// 可用性 = 平台允许且存在可执行文件。
pub fn resolve(
    table: &Table,
    request: &Request,
    platform: &str,
    probe: &dyn Fn(&str) -> bool,
) -> Resolved {
    let requirement = request.strength == Strength::Requirement;
    let mut tried = Vec::new();
    for (index, candidate) in request.chain.iter().enumerate() {
        match candidate {
            Candidate::System => {
                return Resolved::System {
                    request: request.clone(),
                };
            }
            Candidate::Named(name) => {
                let Some(entry) = table.linkers.get(name) else {
                    tried.push(Tried::Missing {
                        name: name.clone(),
                        executables: Vec::new(),
                    });
                    if requirement {
                        break;
                    }
                    continue;
                };
                if !entry.platforms.is_empty() && !entry.platforms.iter().any(|p| p == platform) {
                    tried.push(Tried::Platform {
                        name: name.clone(),
                        platforms: entry.platforms.clone(),
                    });
                    if requirement {
                        break;
                    }
                    continue;
                }
                let executable = entry.executables.iter().find(|item| probe(item));
                match executable {
                    Some(executable) => {
                        return Resolved::Named {
                            name: name.clone(),
                            entry: entry.clone(),
                            executable: executable.clone(),
                            flows: table.flows.clone(),
                            request: request.clone(),
                            used_fallback: index > 0,
                        };
                    }
                    None => {
                        tried.push(Tried::Missing {
                            name: name.clone(),
                            executables: entry.executables.clone(),
                        });
                        if requirement {
                            break;
                        }
                    }
                }
            }
        }
    }
    Resolved::Unavailable {
        request: request.clone(),
        tried,
    }
}

/// 整条链都不可用时，缺的命令名和说明；交给 `host_commands::Report`。
pub fn missing(tried: &[Tried]) -> (Vec<String>, BTreeMap<String, String>) {
    let mut names = Vec::new();
    let mut reasons = BTreeMap::new();
    for item in tried {
        let Tried::Missing { name, executables } = item else {
            continue;
        };
        let Some(first) = executables.first() else {
            continue;
        };
        if !names.contains(first) {
            names.push(first.clone());
        }
        reasons
            .entry(first.clone())
            .or_insert_with(|| format!("Linker {name} 需要的可执行文件"));
    }
    (names, reasons)
}

/// 节点实际用哪种 Flow 接入；工具节点不注入。
pub fn flow_kind(kind: Kind, flow: Option<&BuildFlow>) -> Option<FlowKind> {
    match kind {
        Kind::Tool => None,
        // 组件的 steps 里跑 phpize / configure，按 Autoconf 处理。
        Kind::Component => Some(FlowKind::Autoconf),
        _ => match flow {
            Some(BuildFlow::Autoconf(_)) => Some(FlowKind::Autoconf),
            Some(BuildFlow::Cmake(_)) => Some(FlowKind::Cmake),
            Some(BuildFlow::Meson(_)) => Some(FlowKind::Meson),
            Some(BuildFlow::Script(_)) => Some(FlowKind::Script),
            None => None,
        },
    }
}

/// 使用期检查：解析成具名 Linker 时，方案里用到的 Flow 必须有声明。
pub fn check_flows(resolved: &Resolved, order: &[&crate::recipe::Target]) -> Result<()> {
    let Resolved::Named { name, flows, .. } = resolved else {
        return Ok(());
    };
    for node in order {
        let Some(kind) = flow_kind(node.kind, node.build.as_ref()) else {
            continue;
        };
        if !flows.contains_key(&kind) {
            bail!(
                "linker={name} 需要 [flow.{}.linker] 声明，packages/buildflow.toml 里没有；\
                 具名 Linker 不能静默退回系统默认",
                kind.as_str()
            );
        }
    }
    Ok(())
}

/// 某条 Flow 在给定 CMake 版本下的注入方式。
pub fn usage(spec: &FlowSpec, cmake: Option<&str>, linker: &str) -> Result<Usage> {
    let rule = spec
        .rules
        .iter()
        .find(|rule| rule.version.matches(cmake))
        .ok_or_else(|| {
            anyhow!(
                "没有匹配 CMake 版本 {} 的 linker 规则",
                cmake.unwrap_or("未知")
            )
        })?;
    match &rule.method {
        Method::Env { name, template } => Ok(Usage::Env {
            name: name.clone(),
            value: template.replace("{linker}", linker),
            prefix: template_prefix(template),
        }),
        Method::CmakeVariable { name, values } => {
            let value = values
                .get(linker)
                .ok_or_else(|| anyhow!("cmake_variable 的 values 缺少 Linker {linker}"))?;
            Ok(Usage::CmakeVariable {
                name: name.clone(),
                value: value.clone(),
            })
        }
        Method::CmakeFlags { template } => Ok(Usage::CmakeFlags {
            value: template.replace("{linker}", linker),
        }),
    }
}

/// 按节点算出注入方式；`System` / 工具节点 / 无 Flow 节点返回 None。
pub fn target_usage(
    resolved: &Resolved,
    kind: Kind,
    flow: Option<&BuildFlow>,
    cmake: Option<&str>,
) -> Result<Option<Usage>> {
    let Resolved::Named { name, flows, .. } = resolved else {
        return Ok(None);
    };
    let Some(kind) = flow_kind(kind, flow) else {
        return Ok(None);
    };
    let spec = flows.get(&kind).ok_or_else(|| {
        anyhow!(
            "linker={name} 需要 [flow.{}.linker] 声明，packages/buildflow.toml 里没有",
            kind.as_str()
        )
    })?;
    usage(spec, cmake, name).map(Some)
}

/// 某节点的 cmake 版本；解析不到时返回 None，规则落到 `*`。
pub fn cmake_version(tools: &[crate::tools::ResolvedTool]) -> Option<&str> {
    tools
        .iter()
        .find(|tool| tool.name == "cmake")
        .map(|tool| tool.version.as_str())
}

/// `env` method：追加到环境变量末尾；已有同一模板前缀时报错。
pub fn append_env(env: &mut BTreeMap<String, String>, usage: &Usage) -> Result<()> {
    let Usage::Env {
        name,
        value,
        prefix,
    } = usage
    else {
        return Ok(());
    };
    let current = env.get(name).cloned().unwrap_or_default();
    if !prefix.is_empty() && current.contains(prefix.as_str()) {
        bail!(
            "{name} 里已经有 {prefix}，和 linker 注入冲突；\
             删掉 recipe / 档位里的链接器参数，或改用 linker=system"
        );
    }
    let value = if current.trim().is_empty() {
        value.clone()
    } else {
        format!("{} {value}", current.trim_end())
    };
    env.insert(name.clone(), value);
    Ok(())
}

/// 宿主 LDFLAGS 里出现同一模板前缀时，执行前报错。
pub fn host_conflicts(host_ldflags: Option<&str>, usage: &Usage) -> bool {
    let Usage::Env { prefix, .. } = usage else {
        return false;
    };
    !prefix.is_empty() && host_ldflags.is_some_and(|value| value.contains(prefix.as_str()))
}

/// CMake method：把变量或 flags 合进 configure 参数。
///
/// `cmake_flags` 按固定契约处理三个 `CMAKE_*_LINKER_FLAGS`：已有值追加，没有就新增，
/// 绝不出现第二个同名 `-D`；其它参数不动。
pub fn apply_to_plan(usage: &Usage, plan: &mut FlowPlan) -> Result<()> {
    let target = match usage {
        Usage::Env { .. } => return Ok(()),
        Usage::CmakeVariable { .. } | Usage::CmakeFlags { .. } => usage,
    };
    let Some(Cmd::Program { args, .. }) = &mut plan.configure else {
        bail!("CMake Flow 没有 configure 命令，无法注入 linker 参数");
    };
    match target {
        Usage::CmakeVariable { name, value } => {
            let key = format!("-D{name}=");
            let expected = format!("-D{name}={value}");
            let mut found = false;
            for arg in args.iter() {
                if arg.starts_with(&key) {
                    if found {
                        bail!("configure 里出现了两个 -D{name}，不能确定 linker 参数该用哪个");
                    }
                    found = true;
                    if arg != &expected {
                        bail!(
                            "configure 里已有 {arg}，和 linker 注入的 {expected} 冲突；\
                             删掉 recipe 里的这一项，或改用 linker=system"
                        );
                    }
                }
            }
            if !found {
                args.push(expected);
            }
        }
        Usage::CmakeFlags { value } => {
            for variable in CMAKE_FLAG_VARIABLES {
                let key = format!("-D{variable}=");
                let mut positions = Vec::new();
                for (index, arg) in args.iter().enumerate() {
                    if arg.starts_with(&key) {
                        positions.push(index);
                    }
                }
                if positions.len() > 1 {
                    bail!(
                        "configure 里出现了两个 -D{variable}，不能确定 linker 参数该合并到哪一个"
                    );
                }
                match positions.first() {
                    Some(index) => {
                        args[*index] = format!("{} {value}", args[*index]);
                    }
                    None => args.push(format!("-D{variable}={value}")),
                }
            }
        }
        Usage::Env { .. } => unreachable!(),
    }
    Ok(())
}

impl FlowSpec {
    /// 进 `inputs_digest()` 的规范化文本；改模板 / values / 断点都会改指纹。
    pub fn canonical(&self) -> String {
        let rules: Vec<String> = self
            .rules
            .iter()
            .map(|rule| {
                let version = match &rule.version {
                    VersionReq::Any => "*".to_owned(),
                    VersionReq::Cmp { op, version } => {
                        let op = match op {
                            Op::Ge => ">=",
                            Op::Gt => ">",
                            Op::Le => "<=",
                            Op::Lt => "<",
                            Op::Eq => "=",
                        };
                        format!("{op}{version}")
                    }
                };
                let method = match &rule.method {
                    Method::Env { name, template } => {
                        format!("env name={name} template={template}")
                    }
                    Method::CmakeVariable { name, values } => {
                        let values: Vec<String> = values
                            .iter()
                            .map(|(key, value)| format!("{key}={value}"))
                            .collect();
                        format!("cmake_variable name={name} values={}", values.join(","))
                    }
                    Method::CmakeFlags { template } => {
                        format!("cmake_flags template={template}")
                    }
                };
                format!("{version} {method}")
            })
            .collect();
        rules.join(" | ")
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    /// 测试文本里 `[flow.*]` 和其余内容写在一起；拆成 toolchain.toml 和 buildflow.toml 两份。
    fn split(text: &str) -> (toml::Value, toml::Value) {
        let mut value: toml::Value = toml::from_str(text).unwrap();
        let mut flows = toml::Table::new();
        if let Some(flow) = value.as_table_mut().unwrap().remove("flow") {
            flows.insert("flow".to_owned(), flow);
        }
        (value, toml::Value::Table(flows))
    }

    fn parse_text(text: &str) -> Result<Table> {
        let (value, flows) = split(text);
        Table::parse(
            &value,
            Path::new("toolchain.toml"),
            &flows,
            Path::new("buildflow.toml"),
        )
    }

    fn table(text: &str) -> Table {
        parse_text(text).unwrap()
    }

    fn table_err(text: &str) -> String {
        parse_text(text).unwrap_err().to_string()
    }

    const BASE: &str = r#"
[linkers.bfd]
executables = ["ld.bfd"]

[linkers.mold]
executables = ["mold"]
platforms = ["linux"]

[flow.autoconf.linker]
method = "env"
name = "LDFLAGS"
template = "-fuse-ld={linker}"

[flow.script.linker]
method = "env"
name = "LDFLAGS"
template = "-fuse-ld={linker}"

[[flow.cmake.linker.rules]]
version = ">=3.29"
method = "cmake_variable"
name = "CMAKE_LINKER_TYPE"
values = { bfd = "BFD", mold = "MOLD" }

[[flow.cmake.linker.rules]]
version = "*"
method = "cmake_flags"
template = "-fuse-ld={linker}"
"#;

    #[test]
    fn flow_in_toolchain_toml_is_rejected() {
        let value: toml::Value = toml::from_str(BASE).unwrap();
        let err = Table::parse(
            &value,
            Path::new("toolchain.toml"),
            &toml::Value::Table(toml::Table::new()),
            Path::new("buildflow.toml"),
        )
        .unwrap_err()
        .to_string();
        assert!(
            err.contains("不能写 [flow.*]") && err.contains("buildflow.toml"),
            "{err}"
        );
    }

    #[test]
    fn repo_table_declares_lld_with_cmake_value() {
        let packages = Path::new(env!("CARGO_MANIFEST_DIR")).join("packages");
        let table = Table::load(
            &packages.join("toolchain.toml"),
            &packages.join("buildflow.toml"),
        )
        .unwrap();
        assert_eq!(table.linkers["lld"].executables, ["ld.lld"]);
        let spec = &table.flows[&FlowKind::Cmake];
        assert_eq!(
            usage(spec, Some("3.29"), "lld").unwrap(),
            Usage::CmakeVariable {
                name: "CMAKE_LINKER_TYPE".to_owned(),
                value: "LLD".to_owned()
            }
        );
    }

    #[test]
    fn table_loads_both_linkers_and_all_flows() {
        let table = table(BASE);
        assert_eq!(table.linkers["bfd"].executables, ["ld.bfd"]);
        assert_eq!(table.linkers["mold"].platforms, ["linux"]);
        assert_eq!(table.flows.len(), 3);
        assert_eq!(table.flows[&FlowKind::Cmake].rules.len(), 2);
    }

    #[test]
    fn table_rejects_bad_names_and_fields() {
        assert!(table_err("[linkers.system]\nexecutables = [\"x\"]\n").contains("保留值"));
        assert!(table_err("[linkers.Bfd]\nexecutables = [\"x\"]\n").contains("不合法"));
        assert!(table_err("[linkers.bfd]\nexecutables = []\n").contains("不能为空"));
        assert!(
            table_err("[linkers.bfd]\nexecutables = [\"/usr/bin/ld\"]\n").contains("不能带路径")
        );
        assert!(table_err("[linkers.bfd]\nexecutables = [\"ld bfd\"]\n").contains("不能含空白"));
        assert!(
            table_err("[linkers.bfd]\nexecutables = [\"x\"]\nsupported = true\n")
                .contains("未知字段")
        );
        assert!(
            table_err("[linkers.bfd]\nexecutables = [\"x\"]\nplatforms = [\"bsd\"]\n")
                .contains("不合法")
        );
        assert!(table_err("[bogus]\nx = 1\n").contains("未知字段"));
    }

    #[test]
    fn table_rejects_bad_methods() {
        let base = "[linkers.bfd]\nexecutables = [\"x\"]\n";
        assert!(
            table_err(&format!(
                "{base}[flow.autoconf.linker]\nmethod = \"bogus\"\nname = \"LDFLAGS\"\n"
            ))
            .contains("未知")
        );
        assert!(
            table_err(&format!(
                "{base}[flow.autoconf.linker]\nmethod = \"env\"\nname = \"LDFLAGS\"\ntemplate = \"-fuse-ld={{linker}}\"\nvalues = {{ bfd = \"BFD\" }}\n"
            ))
            .contains("未知字段")
        );
        assert!(
            table_err(&format!(
                "{base}[flow.autoconf.linker]\nmethod = \"env\"\nname = \"LDFLAGS\"\n"
            ))
            .contains("template")
        );
        assert!(
            table_err(&format!(
                "{base}[flow.cmake.linker.rules]\nversion = \"*\"\nmethod = \"cmake_variable\"\nname = \"X\"\nvalues = {{ bfd = \"BFD\" }}\n"
            ))
            .contains("必须是数组")
        );
        assert!(
            table_err(&format!(
                "{base}[[flow.cmake.linker.rules]]\nversion = \"*\"\nmethod = \"cmake_variable\"\nname = \"X\"\nvalues = {{}}\n"
            ))
            .contains("缺少 bfd")
        );
        assert!(
            table_err(&format!(
                "{base}[flow.autoconf.linker]\nmethod = \"env\"\nname = \"LDFLAGS\"\ntemplate = \"-Wl,{{other}}\"\n"
            ))
            .contains("占位符")
        );
    }

    #[test]
    fn cmake_rules_match_and_validate_order() {
        let table = table(BASE);
        let spec = &table.flows[&FlowKind::Cmake];
        assert_eq!(
            usage(spec, Some("3.28.0"), "mold").unwrap(),
            Usage::CmakeFlags {
                value: "-fuse-ld=mold".to_owned()
            }
        );
        assert_eq!(
            usage(spec, Some("3.29"), "mold").unwrap(),
            Usage::CmakeVariable {
                name: "CMAKE_LINKER_TYPE".to_owned(),
                value: "MOLD".to_owned()
            }
        );
        assert_eq!(
            usage(spec, None, "bfd").unwrap(),
            Usage::CmakeFlags {
                value: "-fuse-ld=bfd".to_owned()
            }
        );
    }

    #[test]
    fn overlapping_cmake_rules_are_rejected() {
        let err = table_err(
            "[linkers.bfd]\nexecutables = [\"x\"]\n\
             [[flow.cmake.linker.rules]]\nversion = \">=3.28\"\nmethod = \"cmake_flags\"\ntemplate = \"-fuse-ld={linker}\"\n\
             [[flow.cmake.linker.rules]]\nversion = \">=3.29\"\nmethod = \"cmake_flags\"\ntemplate = \"-fuse-ld={linker}\"\n\
             [[flow.cmake.linker.rules]]\nversion = \"*\"\nmethod = \"cmake_flags\"\ntemplate = \"-fuse-ld={linker}\"\n",
        );
        assert!(err.contains("重叠"), "{err}");
        let err = table_err(
            "[linkers.bfd]\nexecutables = [\"x\"]\n\
             [[flow.cmake.linker.rules]]\nversion = \">=3.29\"\nmethod = \"cmake_flags\"\ntemplate = \"-fuse-ld={linker}\"\n",
        );
        assert!(err.contains("最后一条"), "{err}");
    }

    #[test]
    fn request_cli_beats_toolchain_and_defaults_to_system() {
        let table = table(BASE);
        let cli = request(&table, Some("mold"), Some("bfd")).unwrap();
        assert_eq!(cli.strength, Strength::Requirement);
        assert_eq!(cli.source, Source::Cli);
        assert_eq!(cli.chain, [Candidate::Named("mold".to_owned())]);

        let toolchain = request(&table, None, Some("mold")).unwrap();
        assert_eq!(toolchain.strength, Strength::Requirement);
        assert_eq!(toolchain.source, Source::Toolchain);
        assert_eq!(toolchain.chain, [Candidate::Named("mold".to_owned())]);

        let implicit = request(&table, None, None).unwrap();
        assert_eq!(implicit.source, Source::Implicit);
        assert_eq!(implicit.chain, [Candidate::System]);
    }

    #[test]
    fn requirement_does_not_fall_back() {
        let table = table(BASE);
        let present = |name: &str| name == "ld.bfd";
        for req in [
            request(&table, Some("mold"), None).unwrap(),
            request(&table, None, Some("mold")).unwrap(),
        ] {
            assert!(matches!(
                resolve(&table, &req, "linux", &present),
                Resolved::Unavailable { .. }
            ));
        }
        let req = request(&table, None, Some("bfd")).unwrap();
        match resolve(&table, &req, "linux", &present) {
            Resolved::Named {
                name, executable, ..
            } => {
                assert_eq!(name, "bfd");
                assert_eq!(executable, "ld.bfd");
            }
            other => panic!("{other:?}"),
        }
    }

    #[test]
    fn request_rejects_bad_values() {
        let table = table(BASE);
        assert!(
            request(&table, Some(""), None)
                .unwrap_err()
                .to_string()
                .contains("不能为空")
        );
        let err = request(&table, Some("lld"), None).unwrap_err().to_string();
        assert!(
            err.contains("system") && err.contains("bfd") && err.contains("mold"),
            "{err}"
        );
        assert!(
            request(&table, Some("/usr/bin/ld"), None)
                .unwrap_err()
                .to_string()
                .contains("路径")
        );
        assert!(request(&table, None, Some("nope")).is_err());
    }

    #[test]
    fn platform_mismatch_is_unavailable() {
        let table = table(BASE);
        let present = |name: &str| name == "mold" || name == "ld.bfd";
        let req = request(&table, None, Some("mold")).unwrap();
        assert!(matches!(
            resolve(&table, &req, "macos", &present),
            Resolved::Unavailable { .. }
        ));
    }

    #[test]
    fn system_never_probes() {
        let table = table(BASE);
        let request = request(&table, Some("system"), Some("mold")).unwrap();
        assert!(matches!(
            resolve(&table, &request, "linux", &|_| false),
            Resolved::System { .. }
        ));
    }

    #[test]
    fn env_usage_appends_and_rejects_conflicts() {
        let table = table(BASE);
        let spec = &table.flows[&FlowKind::Autoconf];
        let usage = usage(spec, None, "bfd").unwrap();
        let mut env = BTreeMap::from([("LDFLAGS".to_owned(), "-L/opt/lib".to_owned())]);
        append_env(&mut env, &usage).unwrap();
        assert_eq!(env["LDFLAGS"], "-L/opt/lib -fuse-ld=bfd");

        let mut env = BTreeMap::from([("LDFLAGS".to_owned(), "-fuse-ld=lld".to_owned())]);
        assert!(
            append_env(&mut env, &usage)
                .unwrap_err()
                .to_string()
                .contains("冲突")
        );
        assert!(host_conflicts(Some("-fuse-ld=gold"), &usage));
        assert!(!host_conflicts(Some("-L/opt/lib"), &usage));
    }

    #[test]
    fn cmake_flags_merge_keeps_existing_values() {
        let usage = Usage::CmakeFlags {
            value: "-fuse-ld=bfd".to_owned(),
        };
        let mut plan = FlowPlan {
            prepare: Vec::new(),
            configure: Some(Cmd::Program {
                program: "cmake".to_owned(),
                args: vec![
                    "-DCMAKE_EXE_LINKER_FLAGS=-L/opt/libaio/lib -Wl,-rpath,/opt/libaio/lib"
                        .to_owned(),
                    "-DCMAKE_SHARED_LINKER_FLAGS=-L/opt/libaio/lib".to_owned(),
                ],
            }),
            ..Default::default()
        };
        apply_to_plan(&usage, &mut plan).unwrap();
        let Cmd::Program { args, .. } = plan.configure.unwrap() else {
            unreachable!()
        };
        assert_eq!(
            args,
            [
                "-DCMAKE_EXE_LINKER_FLAGS=-L/opt/libaio/lib -Wl,-rpath,/opt/libaio/lib -fuse-ld=bfd",
                "-DCMAKE_SHARED_LINKER_FLAGS=-L/opt/libaio/lib -fuse-ld=bfd",
                "-DCMAKE_MODULE_LINKER_FLAGS=-fuse-ld=bfd",
            ]
        );
        assert_eq!(
            args.iter()
                .filter(|arg| arg.starts_with("-DCMAKE_EXE_LINKER_FLAGS="))
                .count(),
            1
        );
    }

    #[test]
    fn cmake_variable_dedupes_and_rejects_conflicts() {
        let usage = Usage::CmakeVariable {
            name: "CMAKE_LINKER_TYPE".to_owned(),
            value: "MOLD".to_owned(),
        };
        let mut plan = FlowPlan {
            prepare: Vec::new(),
            configure: Some(Cmd::Program {
                program: "cmake".to_owned(),
                args: Vec::new(),
            }),
            ..Default::default()
        };
        apply_to_plan(&usage, &mut plan).unwrap();
        apply_to_plan(&usage, &mut plan).unwrap();
        let Cmd::Program { args, .. } = plan.configure.unwrap() else {
            unreachable!()
        };
        assert_eq!(args, ["-DCMAKE_LINKER_TYPE=MOLD"]);

        let mut other = FlowPlan {
            prepare: Vec::new(),
            configure: Some(Cmd::Program {
                program: "cmake".to_owned(),
                args: vec!["-DCMAKE_LINKER_TYPE=BFD".to_owned()],
            }),
            ..Default::default()
        };
        assert!(
            apply_to_plan(&usage, &mut other)
                .unwrap_err()
                .to_string()
                .contains("冲突")
        );
    }

    #[test]
    fn digest_canonical_follows_template_and_breakpoint() {
        let loaded = table(BASE);
        let old = loaded.flows[&FlowKind::Cmake].canonical();
        let changed = table(&BASE.replace(">=3.29", ">=3.30"));
        assert_ne!(old, changed.flows[&FlowKind::Cmake].canonical());
        assert!(old.contains("cmake_variable"));
        assert!(old.contains("cmake_flags"));
    }

    #[test]
    fn missing_lists_the_first_executable() {
        let tried = vec![
            Tried::Platform {
                name: "mold".to_owned(),
                platforms: ["linux".to_owned()].into_iter().collect(),
            },
            Tried::Missing {
                name: "bfd".to_owned(),
                executables: vec!["ld.bfd".to_owned(), "ld".to_owned()],
            },
        ];
        let (names, reasons) = missing(&tried);
        assert_eq!(names, ["ld.bfd"]);
        assert!(reasons["ld.bfd"].contains("bfd"));
    }
}
