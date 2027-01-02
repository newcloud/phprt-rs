use std::collections::{BTreeMap, BTreeSet};
use std::fs;
use std::path::{Path, PathBuf};

use anyhow::{Context, Result, bail};
use serde::{Deserialize, Serialize};

use crate::recipe::{ComponentSpec, Kind, Registry, Selection, Target, TargetSelection};

pub fn state_path(root: &Path, target: &str, series: &str) -> PathBuf {
    crate::layout::state_file(root, target, series)
}

fn state_version() -> u32 {
    18
}

#[derive(Debug, Clone, Default, Serialize, Deserialize)]
pub struct ComponentState {
    /// 选中的版本线，如 6.2；bundled 组件为空。
    #[serde(default)]
    pub line: String,
    /// 实际解析到的补丁，如 6.2.5；`--lock` 把它当作精确版本。
    #[serde(default)]
    pub version: String,
    /// 显式挂载方式，如 static / shared / dynamic；空表示没有显式 Options。
    #[serde(default)]
    pub mode: String,
    #[serde(default)]
    pub installed: bool,
    /// 依赖名 -> 转给该依赖的 feature 表达式（delta）。
    #[serde(default)]
    pub deps: BTreeMap<String, Vec<String>>,
    /// 组件名 -> 转给该 PHP 组件依赖的 feature 表达式（delta）。
    #[serde(default, skip_serializing_if = "BTreeMap::is_empty")]
    pub component_deps: BTreeMap<String, Vec<String>>,
    /// 组件自己的 feature 表达式；空列表表示没有显式 feature，
    /// `["-*"]` 表示显式空集合。
    #[serde(default)]
    pub features: Vec<String>,
    /// 显式 Options 的作用域：外部组件线 / bundled 产品系列。
    #[serde(default, skip_serializing_if = "String::is_empty")]
    pub scope: String,
    /// Options 来源：空表示用户显式；`migrated` 表示旧 state 迁移快照。
    #[serde(default, skip_serializing_if = "String::is_empty")]
    pub options_source: String,
}

#[derive(Debug, Clone, Default, Serialize, Deserialize)]
pub struct DepState {
    /// 具体包（recipe 名）；旧格式为空时等于依赖槽名。
    #[serde(default, skip_serializing_if = "String::is_empty")]
    pub package: String,
    #[serde(default)]
    pub line: String,
    #[serde(default)]
    pub version: String,
    /// 依赖自己的 feature 表达式；在 bundle 默认上加减，`-*` 清空。
    #[serde(default)]
    pub features: Vec<String>,
    /// 实际构建的变体：`shared` / `static`，排序去重；空表示不区分变体。
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub variants: Vec<String>,
    /// 用户显式指定的来源：managed / bundled / system；空表示没写。
    #[serde(default, skip_serializing_if = "String::is_empty")]
    pub source: String,
    /// 用户显式指定的库形态：shared / static；None 表示按 link unit 自动推导。
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub variant: Option<String>,
    /// Options 来源：空表示用户显式；`migrated` 表示旧 state 迁移快照。
    #[serde(default, skip_serializing_if = "String::is_empty")]
    pub options_source: String,
}

impl DepState {
    /// 具体包名；旧 state 没写时退回依赖槽名。
    pub fn package_name<'a>(&'a self, slot: &'a str) -> &'a str {
        if self.package.is_empty() {
            slot
        } else {
            &self.package
        }
    }
}

/// 构建环境的选择（宿主 / OCI 镜像）。
#[derive(Debug, Clone, Default, PartialEq, Eq, Serialize, Deserialize)]
pub struct BuildState {
    /// `oci` 或 `host`。
    #[serde(default)]
    pub mode: String,
    /// 镜像 manifest digest，如 sha256:...
    #[serde(default)]
    pub image: String,
    /// 拉取时的镜像引用，只作来源记录。
    #[serde(default)]
    pub image_ref: String,
    /// 运行时名；当前只有 youki。
    #[serde(default)]
    pub runtime: String,
    /// 当前实例名；实例是用户级全局对象，名字由用户或默认规则决定。
    #[serde(default)]
    pub instance: String,
}

impl BuildState {
    pub fn is_oci(&self) -> bool {
        self.mode == "oci" && !self.image.is_empty()
    }

    pub fn signature_key(&self) -> String {
        if self.is_oci() {
            format!("oci:{}", self.image)
        } else {
            "host".to_string()
        }
    }
}

/// 一次构建实际解析到的工具；只记录，不参与方案。
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct ToolState {
    pub name: String,
    #[serde(default)]
    pub version: String,
    /// `host` 或 `store`。
    pub provider: String,
}

/// `.phprt/<产品>-<系列>/state.json`：当前构建方案和已编译产物的状态。
///
/// 解析时它是 `--lock` 的版本来源：line 默认复用，`--lock` 再复用 version；
/// 真正的源码地址仍然只从 catalog 取。
#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct ProjectState {
    #[serde(default = "state_version")]
    pub version: u32,
    /// 是否已经写过状态。写过之后组件列表就是权威方案，即使为空。
    #[serde(default)]
    pub active: bool,
    /// 逻辑 Product（Recipe / Component 归属仍用它）。
    #[serde(default)]
    pub product: String,
    #[serde(default)]
    pub series: String,
    /// 用户安装目标（不带 `@series`），如 `php`、`php-zts-embed`。
    #[serde(default, skip_serializing_if = "String::is_empty")]
    pub target: String,
    /// Bundle Tag。
    #[serde(default, skip_serializing_if = "String::is_empty")]
    pub tag: String,
    /// Bundle 引用的 Product Package 自然定义名（如 `php`）。
    #[serde(default, skip_serializing_if = "String::is_empty")]
    pub package_name: String,
    /// 当前实例选用的 Platform Bundle 名字；旧 state 为空时按默认 Platform Bundle 处理。
    #[serde(default, skip_serializing_if = "String::is_empty")]
    pub platform_bundle: String,
    #[serde(default)]
    pub installed_version: String,
    /// 用户显式指定的依赖槽版本线；组件显式线保存在 `component_bindings`。
    #[serde(default)]
    pub bindings: BTreeMap<String, crate::bind::SlotChoice>,
    /// 用户显式指定的外部组件版本线；与 `bindings` 分开以支持同名组件和依赖。
    #[serde(default, skip_serializing_if = "BTreeMap::is_empty")]
    pub component_bindings: BTreeMap<String, crate::bind::SlotChoice>,
    /// 产品段选择：段名 -> 条目名 -> 配置名 -> 值。空表示沿用 bundle 默认值。
    #[serde(default, skip_serializing_if = "BTreeMap::is_empty")]
    pub sections: BTreeMap<String, TargetSelection>,
    /// 旧版 state 的 `targets` 键；load 时并进 `sections.sapi`，不再写回。
    #[serde(default, rename = "targets", skip_serializing)]
    pub(crate) legacy_targets: TargetSelection,
    /// 旧版 state 的 `sapi` 键；load 时并进 `sections.sapi`，不再写回。
    #[serde(default, rename = "sapi", skip_serializing)]
    pub(crate) legacy_sapi: TargetSelection,
    /// 产品线程模型；空表示沿用 bundle 默认值。
    #[serde(default, skip_serializing_if = "String::is_empty")]
    pub thread_safety: String,
    /// 产品额外 configure 参数；空表示没有。
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub configure: Vec<String>,
    /// 产品 feature 的集合表达式：`名字` / `-名字` 在 bundle 默认上加减，`-*` 清空；
    /// 空列表表示没写。bundle 默认值不写进来。
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub features: Vec<String>,
    /// 产品输入的实际值（输入名 -> 绝对路径）；空表示没有输入。
    #[serde(default, skip_serializing_if = "BTreeMap::is_empty")]
    pub inputs: BTreeMap<String, String>,
    #[serde(default)]
    pub components: BTreeMap<String, ComponentState>,
    #[serde(default)]
    pub deps: BTreeMap<String, DepState>,
    /// 上次构建实际用到的工具；`--lock` 复用其中的 built 版本。
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub tools: Vec<ToolState>,
    /// 上次构建设定的静态意向（`--static`）；只作用于主 link unit。
    /// 只影响后续增量构建和 add 的默认挂载方式，不是方案指纹的一部分。
    #[serde(default, skip_serializing_if = "is_false")]
    pub default_static: bool,
    /// 构建环境；没有这个字段表示宿主构建。
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub build: Option<BuildState>,
    /// 安装实例持续采用的 Strip 策略（Product / Build Environment）。
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub strip: Option<crate::strip::StripState>,
    /// 安装实例持续的 LTO 是否启用。
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub lto: Option<crate::lto::LtoState>,
    /// 显式选择的编译器身份；未写表示沿用默认 CC / CXX 行为。
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub compiler: Option<crate::compiler::CompilerState>,
    /// `--runtime-lib`：和产品一起装的运行时库，依赖槽 -> 用户点名的包和线。
    #[serde(default, skip_serializing_if = "BTreeMap::is_empty")]
    pub runtime_libs: BTreeMap<String, RuntimeLibState>,
}

/// 一个 `--runtime-lib`：用户写的包和线（线为空表示按 bundle 取）。
#[derive(Debug, Clone, Default, PartialEq, Eq, Serialize, Deserialize)]
pub struct RuntimeLibState {
    pub package: String,
    #[serde(default, skip_serializing_if = "String::is_empty")]
    pub line: String,
    /// 值上的 `feature:[...]`：根库 feature 表达式。
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub features: Vec<String>,
    /// 值上的 `deps-variant:`：只作用于 runtime-lib 独有的依赖。
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub deps_variant: Option<crate::variant::Variant>,
}

impl Default for ProjectState {
    fn default() -> Self {
        Self {
            version: state_version(),
            active: false,
            product: String::new(),
            series: String::new(),
            target: String::new(),
            tag: String::new(),
            package_name: String::new(),
            platform_bundle: String::new(),
            installed_version: String::new(),
            bindings: BTreeMap::new(),
            component_bindings: BTreeMap::new(),
            sections: BTreeMap::new(),
            legacy_targets: TargetSelection::new(),
            legacy_sapi: TargetSelection::new(),
            thread_safety: String::new(),
            configure: Vec::new(),
            features: Vec::new(),
            inputs: Default::default(),
            components: BTreeMap::new(),
            deps: BTreeMap::new(),
            tools: Vec::new(),
            default_static: false,
            build: None,
            strip: None,
            lto: None,
            compiler: None,
            runtime_libs: BTreeMap::new(),
        }
    }
}

fn is_false(value: &bool) -> bool {
    !*value
}

/// v3 -> v4：`line` 里的 `包@线` 拆成具体包 + 纯线，bindings 改成对象。
fn migrate_v3(value: &mut serde_json::Value) {
    if let Some(deps) = value.get_mut("deps").and_then(|deps| deps.as_object_mut()) {
        let names: Vec<String> = deps.keys().cloned().collect();
        for slot in names {
            let Some(dep) = deps.get_mut(&slot).and_then(|dep| dep.as_object_mut()) else {
                continue;
            };
            let Some(line) = dep.get("line").and_then(|line| line.as_str()) else {
                continue;
            };
            let (package, line) = split_legacy_line(&slot, line);
            dep.insert("package".into(), serde_json::Value::String(package));
            dep.insert("line".into(), serde_json::Value::String(line));
        }
    }
    if let Some(bindings) = value
        .get_mut("bindings")
        .and_then(|bindings| bindings.as_object_mut())
    {
        let names: Vec<String> = bindings.keys().cloned().collect();
        for slot in names {
            let Some(entry) = bindings.get_mut(&slot) else {
                continue;
            };
            let Some(line) = entry.as_str() else {
                continue;
            };
            let (package, line) = split_legacy_line(&slot, line);
            *entry = if package == slot {
                serde_json::json!({ "line": line })
            } else {
                serde_json::json!({ "package": package, "line": line })
            };
        }
    }
    value["version"] = serde_json::Value::from(state_version());
}

/// jpeg 槽的包名从 `jpeg` 改成 `libjpeg-turbo`；槽、线和版本不变。
///
/// 旧 state 的 `deps.jpeg.package` 可能为空或 `jpeg`；`bindings.jpeg.package`
/// 为空表示“默认提供者”，迁移后仍然为空。
/// v5 -> v6：`deps.*.build_type` 改成变体集合。
fn migrate_v5(value: &mut serde_json::Value) {
    let Some(deps) = value.get_mut("deps").and_then(|deps| deps.as_object_mut()) else {
        return;
    };
    for dep in deps.values_mut() {
        let Some(obj) = dep.as_object_mut() else {
            continue;
        };
        let old = obj
            .remove("build_type")
            .and_then(|value| value.as_str().map(str::to_owned))
            .unwrap_or_default();
        let variants: Vec<&str> = match old.as_str() {
            "static+shared" => vec!["shared", "static"],
            "static" => vec!["static"],
            "shared" => vec!["shared"],
            _ => Vec::new(),
        };
        obj.insert("variants".to_owned(), serde_json::json!(variants));
    }
}

fn migrate_jpeg_package(value: &mut serde_json::Value) {
    let migrate = |entry: &mut serde_json::Map<String, serde_json::Value>, empty: bool| {
        let package = entry
            .get("package")
            .and_then(serde_json::Value::as_str)
            .unwrap_or("");
        if package == "jpeg" || (empty && package.is_empty()) {
            entry.insert(
                "package".into(),
                serde_json::Value::String("libjpeg-turbo".into()),
            );
        }
    };
    if let Some(dep) = value
        .get_mut("deps")
        .and_then(|deps| deps.as_object_mut())
        .and_then(|deps| deps.get_mut("jpeg"))
        .and_then(|dep| dep.as_object_mut())
    {
        migrate(dep, true);
    }
    if let Some(entry) = value
        .get_mut("bindings")
        .and_then(|bindings| bindings.as_object_mut())
        .and_then(|bindings| bindings.get_mut("jpeg"))
        .and_then(|entry| entry.as_object_mut())
    {
        migrate(entry, false);
    }
}

/// v8 -> v9：产品 / 依赖的旧 feature 列表是隐式追加，非空时前补 `...` 保持旧行为；
/// 组件 state 本来就是替换语义，不补。显式空集合在旧 state 里不存在。
fn migrate_features_v9(value: &mut serde_json::Value) {
    fn prepend_base(items: &mut Vec<serde_json::Value>) {
        if items.is_empty() || items.iter().any(|item| item.as_str() == Some("...")) {
            return;
        }
        items.insert(0, serde_json::Value::String("...".into()));
    }
    if let Some(items) = value
        .get_mut("features")
        .and_then(serde_json::Value::as_array_mut)
    {
        prepend_base(items);
    }
    if let Some(deps) = value
        .get_mut("deps")
        .and_then(serde_json::Value::as_object_mut)
    {
        for dep in deps.values_mut() {
            if let Some(items) = dep
                .get_mut("features")
                .and_then(serde_json::Value::as_array_mut)
            {
                prepend_base(items);
            }
        }
    }
}

/// v17 -> v18：feature 表达式改成「默认在 base 上加减，`-*` 清空」。
///
/// - 集合表达式（产品 / 依赖 / 组件 / 运行时库的 `features`）：带 `...` 的去掉 `...`；
///   不带 `...` 的非空列表原来是替换，前补 `-*`；`["[]"]` 改成 `["-*"]`；空列表不动。
/// - 请求（组件的 `deps` / `component_deps`）原来就是 delta，只把 `[]` 改成 `-*`。
fn migrate_features_v18(value: &mut serde_json::Value) {
    fn expression(items: &mut Vec<serde_json::Value>) {
        if items.is_empty() {
            return;
        }
        let had_base = items.iter().any(|item| item.as_str() == Some("..."));
        items.retain(|item| !matches!(item.as_str(), Some("...") | Some("[]")));
        if !had_base {
            items.insert(0, serde_json::Value::String("-*".into()));
        }
    }
    fn request(items: &mut Vec<serde_json::Value>) {
        if items.iter().any(|item| item.as_str() == Some("[]")) {
            items.retain(|item| item.as_str() != Some("[]"));
            items.insert(0, serde_json::Value::String("-*".into()));
        }
    }
    fn each<'a>(
        value: &'a mut serde_json::Value,
        key: &str,
    ) -> impl Iterator<Item = &'a mut serde_json::Value> {
        value
            .get_mut(key)
            .and_then(serde_json::Value::as_object_mut)
            .into_iter()
            .flat_map(|map| map.values_mut())
    }
    fn list<'a>(
        value: &'a mut serde_json::Value,
        key: &str,
    ) -> Option<&'a mut Vec<serde_json::Value>> {
        value.get_mut(key).and_then(serde_json::Value::as_array_mut)
    }
    if let Some(items) = list(value, "features") {
        expression(items);
    }
    for dep in each(value, "deps") {
        if let Some(items) = list(dep, "features") {
            expression(items);
        }
    }
    for lib in each(value, "runtime_libs") {
        if let Some(items) = list(lib, "features") {
            expression(items);
        }
    }
    for component in each(value, "components") {
        if let Some(items) = list(component, "features") {
            expression(items);
        }
        for key in ["deps", "component_deps"] {
            for items in each(component, key) {
                if let Some(items) = items.as_array_mut() {
                    request(items);
                }
            }
        }
    }
}

/// v11 -> v12：旧状态没有记录 Options 来源（用户显式 vs Bundle 继承），
/// 不能假设已有值都是用户显式配置。把当前已解析值按当时线 / 系列附加为
/// `migrated` 快照；同作用域生效、换线不继承。
fn migrate_v12_options(value: &mut serde_json::Value) {
    let series = value
        .get("series")
        .and_then(serde_json::Value::as_str)
        .unwrap_or("")
        .to_owned();
    if let Some(components) = value
        .get_mut("components")
        .and_then(serde_json::Value::as_object_mut)
    {
        for entry in components.values_mut() {
            let Some(obj) = entry.as_object_mut() else {
                continue;
            };
            let line = obj
                .get("line")
                .and_then(serde_json::Value::as_str)
                .unwrap_or("")
                .to_owned();
            let features_nonempty = obj
                .get("features")
                .and_then(serde_json::Value::as_array)
                .is_some_and(|items| !items.is_empty());
            let scope = if line.is_empty() { &series } else { &line };
            obj.insert("scope".to_owned(), serde_json::Value::String(scope.clone()));
            obj.insert(
                "options_source".to_owned(),
                serde_json::Value::String("migrated".to_owned()),
            );
            if !features_nonempty {
                // 旧 schema 里组件空 features 表示显式空集合；保留这个结果，
                // 避免升级后突然被当前 Bundle 默认 feature 填充。
                obj.insert(
                    "features".to_owned(),
                    serde_json::Value::Array(vec![serde_json::Value::String("[]".to_owned())]),
                );
            }
        }
    }
    if let Some(deps) = value
        .get_mut("deps")
        .and_then(serde_json::Value::as_object_mut)
    {
        for entry in deps.values_mut() {
            let Some(obj) = entry.as_object_mut() else {
                continue;
            };
            let features_nonempty = obj
                .get("features")
                .and_then(serde_json::Value::as_array)
                .is_some_and(|items| !items.is_empty());
            let variant = obj
                .get("variant")
                .and_then(serde_json::Value::as_str)
                .is_some_and(|variant| !variant.is_empty());
            if features_nonempty || variant {
                obj.insert(
                    "options_source".to_owned(),
                    serde_json::Value::String("migrated".to_owned()),
                );
            }
        }
    }
}

fn split_legacy_line(slot: &str, line: &str) -> (String, String) {
    match line.split_once('@') {
        Some((package, line)) if !package.is_empty() && !line.is_empty() => {
            (package.to_owned(), line.to_owned())
        }
        _ => (slot.to_owned(), line.to_owned()),
    }
}

/// v13 -> v14：打开组件与依赖同名作用域；旧 state 的 `bindings` 里属于组件
/// 的显式线移到 `component_bindings`，依赖槽保留在 `bindings`。
fn migrate_component_bindings(value: &mut serde_json::Value) {
    let components: Vec<String> = value
        .get("components")
        .and_then(serde_json::Value::as_object)
        .map(|map| map.keys().cloned().collect())
        .unwrap_or_default();
    let deps: BTreeSet<String> = value
        .get("deps")
        .and_then(serde_json::Value::as_object)
        .map(|map| map.keys().cloned().collect())
        .unwrap_or_default();
    let Some(bindings) = value
        .get_mut("bindings")
        .and_then(serde_json::Value::as_object_mut)
    else {
        return;
    };
    let moved_keys: Vec<String> = components
        .into_iter()
        .filter(|name| !deps.contains(name) && bindings.contains_key(name))
        .collect();
    if moved_keys.is_empty() {
        return;
    }
    let mut moved = serde_json::Map::new();
    for name in moved_keys {
        if let Some(choice) = bindings.remove(&name) {
            moved.insert(name, choice);
        }
    }
    let root = value.as_object_mut().expect("state 是对象");
    let target = root
        .entry("component_bindings".to_owned())
        .or_insert_with(|| serde_json::Value::Object(serde_json::Map::new()));
    if let Some(target) = target.as_object_mut() {
        for (name, choice) in moved {
            target.entry(name).or_insert(choice);
        }
    }
}

impl ProjectState {
    pub fn load(path: &Path) -> Result<Self> {
        if !path.exists() {
            return Ok(Self::default());
        }
        let text =
            fs::read_to_string(path).with_context(|| format!("读不到 {}", path.display()))?;
        let mut value: serde_json::Value = serde_json::from_str(&text)
            .with_context(|| format!("{} 不是合法的 state.json", path.display()))?;
        let version = value
            .get("version")
            .and_then(serde_json::Value::as_u64)
            .unwrap_or(0);
        if version == 3 {
            migrate_v3(&mut value);
        }
        if version == 4 {
            // v4 -> v5：新增 ProjectState.default_static，按 false 兼容。
            value["version"] = serde_json::Value::from(5);
        }
        if version == 4 || version == 5 {
            migrate_v5(&mut value);
        }
        if (4..=7).contains(&version) {
            // v6 -> v7：依赖新增显式 source / variant。旧 state 没有显式意图，
            // 留空即可：source 空按 managed 生效，variant 空表示自动推导。
            // v7 -> v8：产品新增显式 feature 意向，旧 state 没有就留空。
            value["version"] = serde_json::Value::from(state_version());
        }
        if (3..=8).contains(&version) {
            // v8 -> v9：产品和依赖的 feature 改成集合表达式；旧值等价于 `...` + 旧项。
            migrate_features_v9(&mut value);
            value["version"] = serde_json::Value::from(state_version());
        }
        if version == 9 {
            // v9 -> v10：新增 target / tag / package_name；旧 state 留空，check 时按
            // 默认目标兼容恢复。
            value["version"] = serde_json::Value::from(state_version());
        }
        if version == 10 {
            // v10 -> v11：新增 platform_bundle；旧 state 留空，按默认 Platform Bundle 处理。
            value["version"] = serde_json::Value::from(state_version());
        }
        migrate_jpeg_package(&mut value);
        if (3..=11).contains(&version) {
            migrate_v12_options(&mut value);
            value["version"] = serde_json::Value::from(state_version());
        }
        if version == 12 {
            // v12 -> v13：新增 strip；旧 state 无 strip 时按 None 读取。
            value["version"] = serde_json::Value::from(13);
        }
        if (3..=13).contains(&version) {
            // v13 -> v14：组件显式线与依赖显式线拆开。
            migrate_component_bindings(&mut value);
        }
        if (3..=14).contains(&version) {
            // v14 -> v15：新增 lto；旧 state 无 lto 时按 None 读取（已安装实例按关闭）。
            value["version"] = serde_json::Value::from(15);
        }
        if version == 15 {
            // v15 -> v16：原先单一的 lto.enabled 拆成 product / build_environment。
            let enabled = value
                .get("lto")
                .and_then(serde_json::Value::as_object)
                .and_then(|lto| lto.get("enabled"))
                .and_then(serde_json::Value::as_bool);
            if let Some(enabled) = enabled {
                value["lto"] = serde_json::json!({
                    "product": { "enabled": enabled },
                    "build_environment": { "enabled": enabled },
                });
            }
            value["version"] = serde_json::Value::from(state_version());
        }
        if (3..=14).contains(&version) {
            value["version"] = serde_json::Value::from(state_version());
        }
        if version == 16 {
            // v16 -> v17：新增 compiler 身份；旧 state 未写表示沿用默认行为。
            value["version"] = serde_json::Value::from(state_version());
        }
        if (3..=17).contains(&version) {
            // v17 -> v18：feature 表达式默认在 base 上加减，`-*` 清空；去掉 `...`，
            // 替换写法补 `-*`，`[]` 改成 `-*`（见 migrate_features_v18）。
            migrate_features_v18(&mut value);
            value["version"] = serde_json::Value::from(state_version());
        }
        let had_active = value.get("active").is_some();
        let mut state: Self = serde_json::from_value(value)
            .with_context(|| format!("{} 不是合法的 state.json", path.display()))?;
        // `active` 表示“方案已经初始化”，不是“state 文件存在”。新文件会显式写出
        // 这个字段：`buildimages use` 只写构建环境时保存 active=false，之后由最终
        // 执行环境的 run_body 初始化默认组件。旧文件没有这个字段，按已初始化处理。
        let legacy = if state.legacy_sapi.is_empty() {
            std::mem::take(&mut state.legacy_targets)
        } else {
            state.legacy_sapi.clone()
        };
        if !legacy.is_empty() {
            state.sections.entry("sapi".to_owned()).or_insert(legacy);
        }
        if state.version != state_version() {
            bail!(
                "{} 是旧格式（version={}），当前只支持 version={}；\
                 删掉旧的 .phprt/*/state.json 并按新方案重新安装",
                path.display(),
                state.version,
                state_version()
            );
        }
        if !had_active {
            state.active = true;
        }
        // 旧状态把 Product Package 的内部 id 写进 package_name（如 php-8.6）；
        // 现在 package_name 记录自然名（php），按 product+series 兼容归一。
        if !state.product.is_empty()
            && state.package_name != state.product
            && state.package_name == format!("{}-{}", state.product, state.series)
        {
            state.package_name = state.product.clone();
        }
        Ok(state)
    }

    /// 首次使用时写入产品、系列和 Bundle 身份；已有状态必须与当前目标一致。
    ///
    /// 旧 State 缺少 `target` / `tag` / `package_name` 时按默认目标兼容恢复：
    /// `target` 默认为原逻辑 Product，`tag` 默认为 `default`，
    /// `package_name` 取当前解析结果（默认 Bundle）。
    pub fn check(&mut self, identity: &crate::bundle::InstallTarget) -> Result<()> {
        identity.validate()?;
        if !self.active {
            self.product = identity.product.clone();
            self.series = identity.series.clone();
            self.target = identity.target.clone();
            self.tag = identity.tag.clone();
            self.package_name = identity.package_name.clone();
            return Ok(());
        }
        if self.target.is_empty() {
            self.target = self.product.clone();
        }
        if self.tag.is_empty() {
            self.tag = "default".to_owned();
        }
        if self.package_name.is_empty() {
            self.package_name = identity.package_name.clone();
        }
        let expected_target = crate::bundle::generate_target(&self.product, &self.tag);
        if self.target != expected_target {
            bail!(
                "状态文件的 Bundle 身份不一致：requested_target={:?}，但 logical_product={:?} 与 tag={:?} 生成 {:?}",
                self.target,
                self.product,
                self.tag,
                expected_target
            );
        }
        if self.product != identity.product
            || self.series != identity.series
            || self.target != identity.target
            || self.tag != identity.tag
            || self.package_name != identity.package_name
        {
            let state_label = format!("{}@{}", self.target, self.series);
            let expected_label = identity.label();
            bail!(
                "状态文件属于 {state_label}（product={} tag={} package_name={}），不是 {expected_label}（product={} tag={} package_name={}）；同一路径不能混用不同安装目标或 Bundle（全局模式同一 prefix 只保留一个安装实例，请换 --prefix 或先移除旧实例）",
                self.product,
                self.tag,
                self.package_name,
                identity.product,
                identity.tag,
                identity.package_name
            );
        }
        Ok(())
    }

    /// 丢掉已安装时保存的组件、版本选择和段配置，回到首次安装的求解状态。
    ///
    /// 保留产品补丁（`installed_version`）、产品输入和构建环境：这些不是
    /// “按默认配置重来”要重置的内容。
    pub fn reset_to_defaults(&mut self) {
        self.active = false;
        self.bindings.clear();
        self.component_bindings.clear();
        self.sections.clear();
        self.legacy_targets.clear();
        self.legacy_sapi.clear();
        self.thread_safety.clear();
        self.configure.clear();
        self.features.clear();
        self.components.clear();
        self.deps.clear();
        self.default_static = false;
        self.strip = None;
        self.lto = None;
        self.compiler = None;
        self.runtime_libs.clear();
    }

    pub fn save(&self, path: &Path) -> Result<()> {
        let text = serde_json::to_string_pretty(self)?;
        write_atomic(path, text.as_bytes())
    }

    /// 新 Package 路径的 state 校验。
    ///
    /// 新路径只加载当前闭包真正用到的依赖槽；state 里可能保留上次方案用过、
    /// 本次已不再需要的依赖记录（例如 remove 组件后尚未覆盖 state）。这些
    /// 历史记录不阻断加载，等最终闭包确定后再由 prune/同步处理。
    pub fn validate_scoped(&self, reg: &Registry) -> Result<()> {
        self.validate_inner(reg, true)
    }

    fn validate_inner(&self, reg: &Registry, scoped: bool) -> Result<()> {
        let series = reg
            .product_any()
            .map(|product| product.series.clone())
            .unwrap_or_default();
        for (name, state) in &self.components {
            let component = reg
                .component(name)
                .with_context(|| format!("state.json 里的 component:{name} 不存在"))?;
            let current_scope = crate::bundle::component_scope(component, &series);
            if !state.scope.is_empty() && !scope_matches(&state.scope, &current_scope) {
                continue;
            }
            let label = if state.options_source == "migrated" {
                "state.json（migrated 迁移快照）"
            } else {
                "state.json"
            };
            if !state.mode.is_empty() {
                if !component.modes.iter().any(|m| m == &state.mode) {
                    bail!(
                        "{label} 里 component:{name} 的 mode={} 不受契约支持",
                        state.mode
                    );
                }
                reg.product_mode(component, &state.mode)?;
            }
            for (dep_name, feats) in &state.deps {
                if !component.dep_configure.contains_key(dep_name) {
                    let available: Vec<&str> =
                        component.dep_configure.keys().map(String::as_str).collect();
                    let hint = if available.is_empty() {
                        "无".to_owned()
                    } else {
                        available.join(", ")
                    };
                    bail!(
                        "{label} 里 component:{name} 的 dep={dep_name} 不存在（可写：{hint}）；\
                         旧状态需要手工迁移或删除 .phprt/{}-{}/state.json",
                        self.product,
                        self.series
                    );
                }
                if feats.is_empty() {
                    continue;
                }
                let Some(dep) = reg.get(&format!("dep:{dep_name}")) else {
                    if scoped {
                        continue;
                    }
                    bail!("{label} 里 component:{name} 的 dep:{dep_name} 不存在");
                };
                for f in feats {
                    if f == "-*" {
                        continue;
                    }
                    let negative = f.starts_with('-');
                    let feature = f.strip_prefix('-').unwrap_or(f);
                    if !dep.features.contains_key(feature) {
                        let available: Vec<&str> =
                            dep.features.keys().map(String::as_str).collect();
                        let hint = if available.is_empty() {
                            "无".to_owned()
                        } else {
                            available.join(", ")
                        };
                        bail!(
                            "{label} 里 component:{name} 转发的 dep:{} 没有 feature {feature}（可用：{hint}）",
                            dep.name
                        );
                    }
                    if negative {
                        continue;
                    }
                    if let Err(err) = crate::recipe::require_feature_available(reg, dep, feature) {
                        bail!(
                            "{label} 里 component:{name} 转发的 {err}；\
                             修改 state.json 或换依赖线后重试"
                        );
                    }
                }
            }
            for (target_name, feats) in &state.component_deps {
                if !component.component_configure.contains_key(target_name) {
                    let available: Vec<&str> = component
                        .component_configure
                        .keys()
                        .map(String::as_str)
                        .collect();
                    let hint = if available.is_empty() {
                        "无".to_owned()
                    } else {
                        available.join(", ")
                    };
                    bail!(
                        "{label} 里 component:{name} 的 component={target_name} 不存在（可写：{hint}）；\
                         旧状态需要手工迁移或删除 .phprt/{}-{}/state.json",
                        self.product,
                        self.series
                    );
                }
                if feats.is_empty() {
                    continue;
                }
                let Some(target) = reg.component(target_name).ok() else {
                    if scoped {
                        continue;
                    }
                    bail!("{label} 里 component:{name} 的 component:{target_name} 不存在");
                };
                for f in feats {
                    if f == "-*" {
                        continue;
                    }
                    let negative = f.starts_with('-');
                    let feature = f.strip_prefix('-').unwrap_or(f);
                    if !target.features.contains_key(feature) {
                        let available: Vec<&str> =
                            target.features.keys().map(String::as_str).collect();
                        let hint = if available.is_empty() {
                            "无".to_owned()
                        } else {
                            available.join(", ")
                        };
                        bail!(
                            "{label} 里 component:{name} 转发的 component:{target_name} 没有 feature {feature}（可用：{hint}）"
                        );
                    }
                    if negative {
                        continue;
                    }
                    if let Err(err) = crate::recipe::require_feature_available(reg, target, feature)
                    {
                        bail!(
                            "{label} 里 component:{name} 转发的 {err}；\
                             修改 state.json 或换依赖线后重试"
                        );
                    }
                }
            }
            crate::spec::FeatureExpr::parse(&state.features)
                .with_context(|| format!("{label} 里 component:{name} 的 feature 表达式不合法"))?;
            for feature in &state.features {
                if feature == "-*" {
                    continue;
                }
                let name_positive = feature.strip_prefix('-').unwrap_or(feature);
                if !component.features.contains_key(name_positive) {
                    let available: Vec<&str> =
                        component.features.keys().map(String::as_str).collect();
                    let hint = if available.is_empty() {
                        "无".to_owned()
                    } else {
                        available.join(", ")
                    };
                    bail!(
                        "{label} 里 component:{name} 没有 feature {name_positive}（可用：{hint}）"
                    );
                }
                if feature.starts_with('-') {
                    // 关闭项只抵消默认值，不要求宿主条件。
                    continue;
                }
                if let Err(err) =
                    crate::recipe::require_feature_available(reg, component, name_positive)
                {
                    bail!("{label} 里 {err}；改 state 或换依赖线后重试");
                }
            }
        }
        for (section, selection) in &self.sections {
            crate::sections::validate_section(reg, section, selection, "state.json")?;
        }
        for (name, dep) in &self.deps {
            let label = if dep.options_source == "migrated" {
                "state.json（migrated 迁移快照）"
            } else {
                "state.json"
            };
            let target = reg.get(&format!("dep:{name}"));
            if target.is_none() {
                // bundled / system 来源的依赖不进构建图，只保留显式意图；
                // 没有解析结果时不必要求 recipe 已加载。
                if dep.line.is_empty() && dep.version.is_empty() {
                    continue;
                }
                // 新 Package 路径只加载当前闭包：历史 state 里暂未用到的依赖
                // 仍校验字段格式，但不要求它的 recipe 已经加载。
                if !scoped {
                    bail!("{label} 里的 dep:{name} 不存在");
                }
            }
            for variant in &dep.variants {
                if !matches!(variant.as_str(), "shared" | "static") {
                    bail!(
                        "{label} 里 dep:{name} 的 variants 含 {variant}，只能是 shared 或 static"
                    );
                }
            }
            if !dep.source.is_empty() && crate::recipe::DepSource::parse(&dep.source).is_none() {
                bail!(
                    "{label} 里 dep:{name} 的 source={} 不合法，只能是 managed / bundled / system",
                    dep.source
                );
            }
            if let Some(variant) = &dep.variant
                && !matches!(variant.as_str(), "shared" | "static")
            {
                bail!("{label} 里 dep:{name} 的 variant={variant} 不合法，只能是 shared 或 static");
            }
            crate::spec::FeatureExpr::parse(&dep.features)
                .with_context(|| format!("{label} 里 dep:{name} 的 feature 表达式不合法"))?;
            let scope_matches = dep_scope_matches(dep, name, target);
            let managed = dep.source.is_empty() || dep.source == "managed";
            if !scope_matches || !managed {
                continue;
            }
            for f in &dep.features {
                if f == "-*" {
                    continue;
                }
                let Some(target) = target else {
                    continue;
                };
                let feature = f.strip_prefix('-').unwrap_or(f);
                if !target.features.contains_key(feature) {
                    let available: Vec<&str> = target.features.keys().map(String::as_str).collect();
                    let hint = if available.is_empty() {
                        "无".to_owned()
                    } else {
                        available.join(", ")
                    };
                    bail!("{label} 里 dep:{name} 没有 feature {feature}（可用：{hint}）");
                }
                if f.starts_with('-') {
                    // 关闭项只抵消默认值，不要求宿主命令。
                    continue;
                }
                if let Err(err) = crate::recipe::require_feature_available(reg, target, feature) {
                    bail!("{label} 里 {err}；装上缺少的命令，或修改 state.json");
                }
            }
        }
        for arg in &self.configure {
            if arg.trim().is_empty() {
                bail!("state.json 的 configure 里有空参数");
            }
        }
        if !self.features.is_empty() {
            crate::spec::FeatureExpr::parse(&self.features)
                .context("state.json 里产品的 feature 表达式不合法")?;
            let product = reg.product(&self.product)?;
            for item in &self.features {
                if item == "-*" {
                    continue;
                }
                let name = item.strip_prefix('-').unwrap_or(item);
                if !product.features.contains_key(name) {
                    let available: Vec<&str> =
                        product.features.keys().map(String::as_str).collect();
                    let hint = if available.is_empty() {
                        "无".to_owned()
                    } else {
                        available.join(", ")
                    };
                    bail!(
                        "state.json 里产品 {} 没有 feature {name}（可用：{hint}）",
                        self.product
                    );
                }
                if item.starts_with('-') {
                    // 关闭项只抵消默认值，不要求宿主条件。
                    continue;
                }
                if let Err(err) = crate::recipe::require_feature_available(reg, product, name) {
                    bail!("state.json 里 {err}；改 state 或换依赖线后重试");
                }
            }
        }
        Ok(())
    }

    /// 当前构建方案 = 状态里的组件 ∪ 本次命令行点名的组件。
    pub fn scheme_with(&self, cli_names: &[String]) -> Vec<String> {
        let mut names: Vec<String> = if self.active {
            self.components.keys().cloned().collect()
        } else {
            Vec::new()
        };
        for name in cli_names {
            if !names.contains(name) {
                names.push(name.clone());
            }
        }
        names.sort();
        names
    }

    /// 把方案写进 product.components；求解器只认这一份，不从 recipe 取默认组件。
    pub fn apply_scheme(&self, reg: &mut Registry, names: &[String]) -> Result<()> {
        for name in names {
            reg.component(name)?;
        }
        let product_id = reg.product_any()?.id();
        reg.targets
            .get_mut(&product_id)
            .expect("product 目标刚刚检查过")
            .components = names.to_vec();
        Ok(())
    }

    /// 把状态里的显式 Options 和命令行选择合并成一次求解用的选择。
    ///
    /// 优先级：CLI 显式 > State 显式 > Bundle component_options > Recipe 默认。
    /// State 的 Options 只在作用域（组件线 / bundled 产品系列）匹配时生效；
    /// `migrated` 快照同作用域生效，但不算用户新的显式配置。
    pub fn effective_selection(
        &self,
        reg: &Registry,
        cli: &Selection,
        presets: &Selection,
        names: &[String],
    ) -> Result<Selection> {
        let series = reg
            .product_any()
            .map(|product| product.series.clone())
            .unwrap_or_default();
        let mut out = Selection::default();
        for name in names {
            let component = reg.component(name)?;
            let scope = crate::bundle::component_scope(component, &series);
            let cli_spec = cli.per_component.get(name).cloned().unwrap_or_default();
            let preset = presets.per_component.get(name).cloned().unwrap_or_default();
            let state = self
                .components
                .get(name)
                .filter(|state| scope_matches(&state.scope, &scope));

            let cli_feature_expr = match (&cli_spec.feature_expr, &cli_spec.features) {
                (Some(expr), _) => Some(expr.clone()),
                // 求值后的具体集合：按精确集合保存（`-*` 加上这些项）。
                (None, Some(set)) => Some(crate::spec::FeatureExpr {
                    clear: true,
                    on: set.clone(),
                    ..Default::default()
                }),
                (None, None) => None,
            };
            let state_feature_expr = match state {
                Some(state) if !state.features.is_empty() => Some(
                    crate::spec::FeatureExpr::parse(&state.features).with_context(|| {
                        format!("state.json 里 component:{name} 的 feature 表达式不合法")
                    })?,
                ),
                _ => None,
            };

            let mut spec = ComponentSpec {
                version: cli_spec.version.clone(),
                ..ComponentSpec::default()
            };

            // mode：CLI > State（同作用域）> Bundle > Recipe 默认。
            let explicit_mode = cli_spec.mode.clone().or_else(|| {
                state
                    .filter(|state| !state.mode.is_empty())
                    .map(|state| state.mode.clone())
            });
            spec.explicit_mode = explicit_mode.clone();
            spec.mode = explicit_mode.clone().or(preset.mode.clone()).or_else(|| {
                (!component.default_mode.is_empty()).then(|| component.default_mode.clone())
            });

            // deps：按槽后层覆盖前层；[] 清除该槽。
            let mut explicit_deps: BTreeMap<String, Vec<String>> =
                state.map(|state| state.deps.clone()).unwrap_or_default();
            for (dep, feats) in &cli_spec.deps {
                explicit_deps.insert(dep.clone(), feats.clone());
            }
            spec.explicit_deps = explicit_deps.clone();
            let mut effective_deps: BTreeMap<String, Vec<String>> = preset
                .deps
                .iter()
                .map(|(k, v)| (k.clone(), v.clone()))
                .collect();
            for (dep, feats) in &explicit_deps {
                if feats.is_empty() {
                    effective_deps.remove(dep);
                } else {
                    effective_deps.insert(dep.clone(), feats.clone());
                }
            }
            spec.deps = effective_deps;

            // 组件转发：显式值覆盖 preset；空列表仍表示选中集成但不转发 feature。
            let mut explicit_component_deps: BTreeMap<String, Vec<String>> = state
                .map(|state| state.component_deps.clone())
                .unwrap_or_default();
            for (target, feats) in &cli_spec.component_deps {
                explicit_component_deps.insert(target.clone(), feats.clone());
            }
            spec.explicit_component_deps = explicit_component_deps.clone();
            let mut effective_component_deps: BTreeMap<String, Vec<String>> = preset
                .component_deps
                .iter()
                .map(|(k, v)| (k.clone(), v.clone()))
                .collect();
            for (target, feats) in &explicit_component_deps {
                effective_component_deps.insert(target.clone(), feats.clone());
            }
            spec.component_deps = effective_component_deps;

            // features：Bundle 默认是 base；State 表达式在其上求值，CLI 再合成。
            let mut base: Vec<String> = preset
                .features
                .as_ref()
                .map(|set| set.iter().cloned().collect())
                .unwrap_or_default();
            base.sort();
            base.dedup();
            let mut resolved = base;
            if let Some(expr) = &state_feature_expr {
                resolved = expr.eval(&resolved);
            }
            if let Some(expr) = &cli_feature_expr {
                resolved = expr.eval(&resolved);
            }
            resolved.sort();
            resolved.dedup();
            spec.features = Some(resolved.into_iter().collect());

            let combined = match (&state_feature_expr, &cli_feature_expr) {
                (Some(state), Some(cli)) => Some(state.compose(cli)),
                (Some(state), None) => Some(state.clone()),
                (None, Some(cli)) => Some(cli.clone()),
                (None, None) => None,
            }
            .filter(|expr| !expr.is_unset());
            spec.feature_expr = combined;

            spec.explicit_dirty = cli_spec.mode.is_some()
                || cli_feature_expr.is_some()
                || !cli_spec.deps.is_empty()
                || !cli_spec.component_deps.is_empty();

            out.per_component.insert(name.clone(), spec);
        }

        // 依赖级意图：State 只在最终绑定作用域匹配时生效，CLI 最后合成。
        for (name, dep) in &self.deps {
            let current = reg.get(&format!("dep:{name}"));
            let scope_matches = dep_scope_matches(dep, name, current);
            let managed = dep.source.is_empty() || dep.source == "managed";
            let mut intent = crate::recipe::DepIntent::default();
            if !dep.source.is_empty() {
                intent.source = Some(dep.source.clone());
            }
            if scope_matches && managed {
                intent.variant = dep.variant.clone();
                intent.features = dep.features.clone();
            }
            if intent != crate::recipe::DepIntent::default() {
                out.dep_intents.insert(name.clone(), intent);
            }
        }
        for (name, cli_intent) in &cli.dep_intents {
            let intent = out.dep_intents.entry(name.clone()).or_default();
            if cli_intent.source.is_some() {
                intent.source = cli_intent.source.clone();
            }
            if cli_intent.variant.is_some() {
                intent.variant = cli_intent.variant.clone();
            }
            let state_expr = crate::spec::FeatureExpr::parse(&intent.features)
                .with_context(|| format!("dep:{name} 的 feature 表达式不合法"))?;
            let cli_expr = crate::spec::FeatureExpr::parse(&cli_intent.features)
                .with_context(|| format!("--dep {name} 的 feature 表达式不合法"))?;
            intent.features = state_expr.compose(&cli_expr).to_tokens();
            if cli_intent.explicit_dirty {
                intent.explicit_dirty = true;
            }
        }
        out.dep_intents.retain(|_, intent| !intent.is_empty());
        Ok(out)
    }

    pub fn add_component_with_preset(
        &mut self,
        _reg: &Registry,
        name: &str,
        _preset: Option<&ComponentSpec>,
    ) -> Result<bool> {
        if self.components.contains_key(name) {
            return Ok(false);
        }
        self.components
            .insert(name.to_owned(), ComponentState::default());
        self.active = true;
        Ok(true)
    }

    pub fn remove_component(&mut self, name: &str) -> bool {
        let Some(_component) = self.components.remove(name) else {
            return false;
        };
        // 组件显式线只删组件作用域；同名依赖槽的 binding 仍保留在 `bindings`。
        self.component_bindings.remove(name);
        true
    }

    pub fn set_installed_all(&mut self) {
        for component in self.components.values_mut() {
            component.installed = true;
        }
    }

    /// 把本次求解的显式 Options 写回状态，保留 installed。
    ///
    /// Bundle 默认值不写入 State；旧线 / 旧 Provider 的作用域不匹配时清理旧块。
    pub fn sync_selection(
        &mut self,
        reg: &Registry,
        sel: &Selection,
        names: &[String],
    ) -> Result<()> {
        let series = reg
            .product_any()
            .map(|product| product.series.clone())
            .unwrap_or_default();
        for name in names {
            let component = reg.component(name)?;
            let spec = sel.per_component.get(name).cloned().unwrap_or_default();
            let scope = crate::bundle::component_scope(component, &series);
            let old = self.components.get(name).cloned();
            let old_matches = old
                .as_ref()
                .is_some_and(|entry| scope_matches(&entry.scope, &scope));
            let keep_migrated = old
                .as_ref()
                .is_some_and(|entry| entry.options_source == "migrated")
                && old_matches
                && !spec.explicit_dirty;
            let entry = self.components.entry(name.clone()).or_default();
            entry.mode = spec.explicit_mode.clone().unwrap_or_default();
            entry.deps = spec.explicit_deps.clone();
            entry.component_deps = spec.explicit_component_deps.clone();
            entry.features = match &spec.feature_expr {
                Some(expr) => expr.to_tokens(),
                None => Vec::new(),
            };
            entry.scope = scope;
            entry.options_source = if keep_migrated {
                "migrated".to_owned()
            } else {
                String::new()
            };
            entry.line = component.line.clone();
            entry.version = component.version.clone();
        }
        // 方案之外的组件不留在状态里。
        self.components.retain(|name, _| names.contains(name));
        self.active = true;
        Ok(())
    }

    /// 测试与 marker 用的显式方案转换；生产路径用按作用域过滤的 `as_selection_for`。
    #[cfg(test)]
    pub fn as_selection(&self) -> Selection {
        Selection {
            per_component: self
                .components
                .iter()
                .map(|(name, entry)| {
                    let feature_expr = if entry.features.is_empty() {
                        None
                    } else {
                        crate::spec::FeatureExpr::parse(&entry.features).ok()
                    };
                    let resolved: BTreeSet<String> = feature_expr
                        .as_ref()
                        .map(|expr| expr.eval(&[]).into_iter().collect())
                        .unwrap_or_default();
                    (
                        name.clone(),
                        ComponentSpec {
                            mode: (!entry.mode.is_empty()).then(|| entry.mode.clone()),
                            features: feature_expr.as_ref().map(|_| resolved),
                            feature_expr,
                            deps: entry.deps.clone(),
                            component_deps: entry.component_deps.clone(),
                            version: None,
                            explicit_mode: (!entry.mode.is_empty()).then(|| entry.mode.clone()),
                            explicit_deps: entry.deps.clone(),
                            explicit_component_deps: entry.component_deps.clone(),
                            explicit_dirty: false,
                        },
                    )
                })
                .collect(),
            dep_intents: {
                let mut intents: BTreeMap<String, crate::recipe::DepIntent> = self
                    .deps
                    .iter()
                    .map(|(name, dep)| {
                        (
                            name.clone(),
                            crate::recipe::DepIntent {
                                source: (!dep.source.is_empty()).then(|| dep.source.clone()),
                                variant: dep.variant.clone(),
                                features: dep.features.clone(),
                                explicit_dirty: false,
                            },
                        )
                    })
                    .collect();
                // 没有任何显式意图的依赖不占位置，和 effective_selection 的形状一致。
                intents.retain(|_, intent| !intent.is_empty());
                intents
            },
        }
    }

    /// `scheme` 导出用的显式选择：只保留当前作用域匹配的 State Options。
    ///
    /// 不注入 Bundle 默认值；旧作用域的显式块 / `migrated` 快照按换线规则不导出。
    pub fn as_selection_for(&self, reg: &Registry) -> Selection {
        let series = reg
            .product_any()
            .map(|product| product.series.clone())
            .unwrap_or_default();
        let mut per_component = BTreeMap::new();
        for (name, entry) in &self.components {
            let Ok(component) = reg.component(name) else {
                continue;
            };
            let scope = crate::bundle::component_scope(component, &series);
            if !entry.scope.is_empty() && !scope_matches(&entry.scope, &scope) {
                continue;
            }
            let feature_expr = if entry.features.is_empty() {
                None
            } else {
                crate::spec::FeatureExpr::parse(&entry.features).ok()
            };
            let resolved: BTreeSet<String> = feature_expr
                .as_ref()
                .map(|expr| expr.eval(&[]).into_iter().collect())
                .unwrap_or_default();
            per_component.insert(
                name.clone(),
                ComponentSpec {
                    mode: (!entry.mode.is_empty()).then(|| entry.mode.clone()),
                    features: feature_expr.as_ref().map(|_| resolved),
                    feature_expr,
                    deps: entry.deps.clone(),
                    component_deps: entry.component_deps.clone(),
                    version: None,
                    explicit_mode: (!entry.mode.is_empty()).then(|| entry.mode.clone()),
                    explicit_deps: entry.deps.clone(),
                    explicit_component_deps: entry.component_deps.clone(),
                    explicit_dirty: false,
                },
            );
        }
        let mut dep_intents = BTreeMap::new();
        for (name, dep) in &self.deps {
            let target = reg.get(&format!("dep:{name}"));
            let scope_matches = dep_scope_matches(dep, name, target);
            let managed = dep.source.is_empty() || dep.source == "managed";
            let intent = crate::recipe::DepIntent {
                source: (!dep.source.is_empty()).then(|| dep.source.clone()),
                variant: (scope_matches && managed)
                    .then(|| dep.variant.clone())
                    .flatten(),
                features: if scope_matches && managed {
                    dep.features.clone()
                } else {
                    Vec::new()
                },
                explicit_dirty: false,
            };
            if !intent.is_empty() {
                dep_intents.insert(name.clone(), intent);
            }
        }
        Selection {
            per_component,
            dep_intents,
        }
    }

    /// 用本次闭包重建 deps 状态；重编成功后才能覆盖 line / version。
    ///
    /// 显式 Options 只保存用户显式值，作用域按最终 `(package, line)` 记录；
    /// 换线 / 换 Provider 后旧作用域的快照不继承。
    pub fn set_deps(
        &mut self,
        order: &[&Target],
        _features: &BTreeMap<String, Vec<String>>,
        requests: &crate::variant::Requests,
        intents: &BTreeMap<String, crate::recipe::DepIntent>,
    ) {
        let old = std::mem::take(&mut self.deps);
        for target in order.iter().filter(|t| t.kind == Kind::Dep) {
            let intent = intents.get(&target.name);
            let previous = old.get(&target.name);
            let current_package = if target.package.is_empty() {
                target.name.clone()
            } else {
                target.package.clone()
            };
            let old_scope_matches = previous.is_some_and(|dep| {
                !dep.line.is_empty()
                    && dep.package_name(&target.name) == current_package
                    && dep.line == target.line
            });
            let keep_migrated = previous.is_some_and(|dep| dep.options_source == "migrated")
                && old_scope_matches
                && intent.is_none_or(|intent| !intent.explicit_dirty);
            self.deps.insert(
                target.name.clone(),
                DepState {
                    package: target.package.clone(),
                    line: target.line.clone(),
                    version: target.version.clone(),
                    features: intent
                        .map(|intent| intent.features.clone())
                        .unwrap_or_default(),
                    variants: crate::variant::variants_of(requests, &target.name)
                        .into_iter()
                        .flatten()
                        .map(|v| v.as_str().to_owned())
                        .collect(),
                    source: intent
                        .and_then(|intent| intent.source.clone())
                        .unwrap_or_default(),
                    variant: intent.and_then(|intent| intent.variant.clone()),
                    options_source: if keep_migrated {
                        "migrated".to_owned()
                    } else {
                        String::new()
                    },
                },
            );
        }
        // bundled / system 的依赖不进构建图，但显式来源仍要持久化：
        // 只要 recipe 加载过这个 dep 节点，就把它记进 state。
        for (name, intent) in intents {
            if self.deps.contains_key(name) {
                continue;
            }
            if intent.is_empty() {
                continue;
            }
            let old_migrated = old
                .get(name)
                .is_some_and(|dep| dep.options_source == "migrated");
            self.deps.insert(
                name.clone(),
                DepState {
                    source: intent.source.clone().unwrap_or_default(),
                    variant: intent.variant.clone(),
                    features: intent.features.clone(),
                    options_source: if old_migrated && !intent.explicit_dirty {
                        "migrated".to_owned()
                    } else {
                        String::new()
                    },
                    ..DepState::default()
                },
            );
        }
    }

    /// 记录本次实际解析到的工具（host + built），按名字 / 版本排序。
    pub fn set_tools(&mut self, resolution: &crate::tools::Resolution) {
        self.tools = resolution
            .report()
            .into_iter()
            .map(|tool| ToolState {
                name: tool.name.clone(),
                version: tool.version.clone(),
                provider: tool.provider.as_str().to_owned(),
            })
            .collect();
    }

    /// `--lock` 用：state 里记录过的 built 版本，按名字分组。
    pub fn locked_tools(&self) -> BTreeMap<String, Vec<String>> {
        let mut out: BTreeMap<String, Vec<String>> = BTreeMap::new();
        for tool in &self.tools {
            if tool.provider == "store" && !tool.version.is_empty() {
                out.entry(tool.name.clone())
                    .or_default()
                    .push(tool.version.clone());
            }
        }
        out
    }

    /// 不重编的 remove：保留已记录的 line / version 和显式 Options，删掉闭包外的 dep。
    ///
    /// 当前 catalog 解析出来的版本没有真正编译过，不能覆盖 state。
    pub fn prune_deps(&mut self, order: &[&Target], _features: &BTreeMap<String, Vec<String>>) {
        let needed: BTreeSet<&str> = order
            .iter()
            .filter(|t| t.kind == Kind::Dep)
            .map(|t| t.name.as_str())
            .collect();
        // bundled / system 的依赖不在构建图里，但有显式来源 / Options 时保留。
        self.deps.retain(|name, dep| {
            needed.contains(name.as_str())
                || !dep.source.is_empty()
                || dep.variant.is_some()
                || !dep.features.is_empty()
        });
    }

    /// 按最终闭包收窄显式线。
    ///
    /// 只在已经算出 `order` 的路径上调用（目前是 `remove`），避免在这里猜
    /// 哪些名字会被当前方案使用；闭包外的 binding 没有语义意义。
    pub fn prune_bindings(&mut self, components: &BTreeSet<String>, deps: &BTreeSet<String>) {
        self.component_bindings
            .retain(|name, _| components.contains(name));
        self.bindings.retain(|name, _| deps.contains(name));
    }

    pub fn component_status(&self, name: &str) -> &'static str {
        match self.components.get(name) {
            Some(c) if c.installed => "installed",
            Some(_) => "pending",
            None => "available",
        }
    }
}

/// 空作用域（手写 / 旧测试）视为当前作用域；记录过作用域时必须相等。
fn scope_matches(recorded: &str, current: &str) -> bool {
    recorded.is_empty() || current.is_empty() || recorded == current
}

/// 依赖状态里的 `package@line` 是否仍与当前最终绑定一致。
fn dep_scope_matches(dep: &DepState, slot: &str, target: Option<&Target>) -> bool {
    let Some(target) = target else {
        return false;
    };
    let current_package = if target.package.is_empty() {
        target.name.as_str()
    } else {
        target.package.as_str()
    };
    dep.line.is_empty() || (dep.package_name(slot) == current_package && dep.line == target.line)
}

fn write_atomic(path: &Path, bytes: &[u8]) -> Result<()> {
    if let Some(dir) = path.parent() {
        fs::create_dir_all(dir).with_context(|| format!("建不了目录 {}", dir.display()))?;
    }
    let name = path.file_name().and_then(|s| s.to_str()).unwrap_or("state");
    let tmp = path.with_file_name(format!(".{name}.tmp"));
    fs::write(&tmp, bytes).with_context(|| format!("写不了 {}", tmp.display()))?;
    fs::rename(&tmp, path).with_context(|| format!("替换不了 {}", path.display()))?;
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::recipe::Target;

    fn dep(name: &str, features: &[&str]) -> Target {
        let mut t = Target {
            prebuilt: false,
            kind: Kind::Dep,
            name: name.into(),
            version: "1.0".into(),
            url: "https://example.com/x.tar.gz".into(),
            ..blank()
        };
        for f in features {
            t.features.insert(
                (*f).into(),
                crate::recipe::Feature {
                    needs: vec![],
                    component_needs: vec![],
                    configure: vec![],
                    configure_options: Default::default(),
                    disable: vec![],
                    make: vec![],
                    tools: vec![],
                    requires: Default::default(),
                    artifacts: vec![],
                    verify: vec![],
                    desc: String::new(),
                },
            );
        }
        t
    }

    fn component(name: &str) -> Target {
        let mut t = Target {
            prebuilt: false,
            kind: Kind::Component,
            name: name.into(),
            product: "php".into(),
            source: "bundled".into(),
            modes: vec!["static".into(), "shared".into()],
            default_mode: "static".into(),
            modules: vec![name.into()],
            ini: format!("20-{name}.ini"),
            ..blank()
        };
        t.dep_configure.insert("libcurl".into(), vec![]);
        t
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

    fn registry() -> Registry {
        let mut curl = component("curl");
        curl.needs = vec!["libcurl".into()];
        let mut swoole = component("swoole");
        swoole.needs = vec!["libcurl".into()];
        swoole.source = "external".into();
        swoole.modes = vec!["shared".into()];
        swoole.default_mode = "shared".into();
        let mut profile = crate::recipe::Profile::default();
        profile.modes.insert(
            "static".into(),
            crate::recipe::ProfileMode {
                strategy: "fold".into(),
                ..Default::default()
            },
        );
        profile.modes.insert(
            "shared".into(),
            crate::recipe::ProfileMode {
                strategy: "standalone".into(),
                ..Default::default()
            },
        );
        profile.defaults.insert("bundled".into(), "static".into());
        profile.defaults.insert("external".into(), "shared".into());
        let product = Target {
            prebuilt: false,
            kind: Kind::Product,
            name: "php".into(),
            version: "8.5.12".into(),
            url: "https://example.com/php.tar.gz".into(),
            series: "8.5".into(),
            bundled: vec!["curl".into()],
            profile,
            ..blank()
        };
        Registry::from_targets(vec![
            dep("libcurl", &["ssl", "nghttp2"]),
            curl,
            swoole,
            product,
        ])
        .unwrap()
    }

    #[test]
    fn component_deps_parse_forward_and_sync() {
        use crate::recipe::{apply_component_forwarding, validate_component_forwarding};
        let mut reg = registry();
        let curl = reg.targets.get_mut("component:curl").unwrap();
        curl.component_needs = vec!["swoole".into()];
        curl.component_configure
            .insert("swoole".into(), vec!["--enable-curl-swoole".into()]);
        let swoole = reg.targets.get_mut("component:swoole").unwrap();
        for name in ["foo", "bar"] {
            swoole.features.insert(
                name.into(),
                crate::recipe::Feature {
                    needs: vec![],
                    component_needs: vec![],
                    configure: vec![format!("--enable-{name}")],
                    configure_options: Default::default(),
                    disable: vec![],
                    make: vec![],
                    tools: vec![],
                    requires: Default::default(),
                    artifacts: vec![],
                    verify: vec![],
                    desc: String::new(),
                },
            );
        }
        reg.targets
            .get_mut("product:php@8.5.12")
            .unwrap()
            .components = vec!["curl".into(), "swoole".into()];

        let names = vec!["curl".to_owned(), "swoole".to_owned()];
        let cli = Selection::parse(&reg, &["curl=component:swoole[bar,-foo]".into()]).unwrap();
        assert_eq!(
            cli.per_component["curl"].component_deps["swoole"],
            vec!["bar".to_owned(), "-foo".to_owned()]
        );
        let mut sel = ProjectState::default()
            .effective_selection(&reg, &cli, &Selection::default(), &names)
            .unwrap();
        apply_component_forwarding(&reg, &Selection::default(), &names, &mut sel).unwrap();
        validate_component_forwarding(&reg, &names, &mut sel).unwrap();
        let features = sel.features_of(reg.component("swoole").unwrap()).unwrap();
        assert!(features.contains("bar"), "{features:?}");
        assert!(!features.contains("foo"), "{features:?}");

        // state 只保存显式转发；读回后仍按同一表达式生效。
        let mut state = ProjectState {
            active: true,
            ..ProjectState::default()
        };
        for name in &names {
            state
                .components
                .insert(name.clone(), ComponentState::default());
        }
        state.sync_selection(&reg, &sel, &names).unwrap();
        assert_eq!(
            state.components["curl"].component_deps["swoole"],
            vec!["bar".to_owned(), "-foo".to_owned()]
        );
        let json = serde_json::to_string(&state).unwrap();
        assert!(json.contains("component_deps"), "{json}");
        let back: ProjectState = serde_json::from_str(&json).unwrap();
        let sel2 = back
            .effective_selection(&reg, &Selection::default(), &Selection::default(), &names)
            .unwrap();
        assert_eq!(
            sel2.per_component["curl"].component_deps,
            sel.per_component["curl"].component_deps
        );
    }

    #[test]
    fn component_configure_key_is_validated() {
        let reg = registry();
        let curl = reg.component("curl").unwrap();
        let err = Selection::parse(&reg, &["curl=component:swoole".into()])
            .unwrap_err()
            .to_string();
        assert!(err.contains("component_configure"), "{err}");
        assert!(!curl.component_configure.contains_key("swoole"));
    }

    #[test]
    fn section_selection_round_trips_through_json() {
        let sapi = crate::sections::parse_cli(&["cli,fpm=user:www-data,group:www-data".to_owned()])
            .unwrap();
        let state = ProjectState {
            sections: BTreeMap::from([("sapi".to_owned(), sapi)]),
            ..ProjectState::default()
        };
        let text = serde_json::to_string(&state).unwrap();
        assert!(text.contains("\"sections\""), "{text}");
        let back: ProjectState = serde_json::from_str(&text).unwrap();
        assert_eq!(back.sections, state.sections);
    }

    #[test]
    fn configure_round_trips_through_json() {
        let state = ProjectState {
            configure: vec!["--disable-zend-signals".into()],
            ..ProjectState::default()
        };
        let text = serde_json::to_string(&state).unwrap();
        assert!(text.contains("\"configure\""), "{text}");
        let back: ProjectState = serde_json::from_str(&text).unwrap();
        assert_eq!(back.configure, state.configure);

        let empty = serde_json::to_string(&ProjectState::default()).unwrap();
        assert!(!empty.contains("\"configure\""), "{empty}");
    }

    #[test]
    fn old_targets_key_is_read_as_sapi() {
        let dir = std::env::temp_dir().join(format!("phprt-state-legacy-{}", std::process::id()));
        fs::create_dir_all(&dir).unwrap();
        let path = dir.join("state.json");

        fs::write(&path, r#"{"version":3,"targets":{"fpm":{}}}"#).unwrap();
        let state = ProjectState::load(&path).unwrap();
        assert!(state.sections["sapi"].contains_key("fpm"));

        fs::write(&path, r#"{"version":3,"sapi":{"cli":{}}}"#).unwrap();
        let state = ProjectState::load(&path).unwrap();
        assert!(state.sections["sapi"].contains_key("cli"));

        let _ = fs::remove_dir_all(&dir);
    }

    #[test]
    fn default_scheme_is_empty() {
        let state = ProjectState::default();
        assert!(state.scheme_with(&[]).is_empty());

        let mut reg = registry();
        state.apply_scheme(&mut reg, &[]).unwrap();
        assert!(reg.product_any().unwrap().components.is_empty());
    }

    #[test]
    fn scheme_takes_cli_components() {
        let state = ProjectState::default();
        assert_eq!(state.scheme_with(&["swoole".to_owned()]), vec!["swoole"]);
    }

    #[test]
    fn explicit_disable_overrides_state_and_can_be_re_enabled() {
        let reg = registry();
        let mut state = ProjectState::default();
        state.add_component_with_preset(&reg, "curl", None).unwrap();
        state
            .components
            .get_mut("curl")
            .unwrap()
            .deps
            .insert("libcurl".into(), vec!["ssl".into()]);
        let names = vec!["curl".to_owned()];

        let cli = Selection::parse(&reg, &["curl=dep:libcurl[-ssl]".into()]).unwrap();
        let sel = state
            .effective_selection(&reg, &cli, &Selection::default(), &names)
            .unwrap();
        assert_eq!(sel.features(&reg)["libcurl"], vec!["-ssl"]);

        let cli = Selection::parse(&reg, &["curl=dep:libcurl[ssl]".into()]).unwrap();
        let sel = state
            .effective_selection(&reg, &cli, &Selection::default(), &names)
            .unwrap();
        assert_eq!(sel.features(&reg)["libcurl"], vec!["ssl"]);
    }

    #[test]
    fn effective_selection_carries_state_deps() {
        let reg = registry();
        let mut state = ProjectState::default();
        state.add_component_with_preset(&reg, "curl", None).unwrap();
        state
            .add_component_with_preset(&reg, "swoole", None)
            .unwrap();
        state
            .components
            .get_mut("curl")
            .unwrap()
            .deps
            .insert("libcurl".into(), vec!["nghttp2".into()]);
        let cli = Selection::default();
        let names = state.scheme_with(&[]);
        let sel = state
            .effective_selection(&reg, &cli, &Selection::default(), &names)
            .unwrap();
        assert_eq!(names, vec!["curl", "swoole"]);
        assert_eq!(sel.features(&reg)["libcurl"], vec!["nghttp2"]);
        assert_eq!(sel.mode_of(reg.component("swoole").unwrap()), "shared");
    }

    #[test]
    fn first_install_scheme_survives_state_sync() {
        let reg = registry();
        let names = vec!["curl".to_owned(), "swoole".to_owned()];
        let empty = Selection::default();
        let sections = BTreeMap::new();
        let digest = |sel: &Selection| {
            crate::marker::scheme_digest(sel, &BTreeMap::new(), &sections, "", &[])
        };

        // 首次安装：默认组件从 bundle 铺开，mode 没有显式写。
        let first = ProjectState::default()
            .effective_selection(&reg, &empty, &empty, &names)
            .unwrap();
        assert_eq!(first.per_component["curl"].mode.as_deref(), Some("static"));
        assert_eq!(
            first.per_component["swoole"].mode.as_deref(),
            Some("shared")
        );

        // 装完 sync_selection 把解析后的 mode 写进 state；再算一次方案指纹必须不变。
        let mut state = ProjectState::default();
        state.sync_selection(&reg, &first, &names).unwrap();
        let again = state
            .effective_selection(&reg, &empty, &empty, &names)
            .unwrap();
        assert_eq!(digest(&first), digest(&again));
    }

    #[test]
    fn preset_applies_only_without_existing_state() {
        let reg = registry();
        let mut presets = Selection::default();
        presets.per_component.insert(
            "curl".into(),
            ComponentSpec {
                mode: Some("shared".into()),
                features: Some(BTreeSet::from(["ssl".into()])),
                deps: BTreeMap::from([("libcurl".into(), vec!["ssl".into()])]),
                ..Default::default()
            },
        );
        let names = vec!["curl".to_owned()];

        let state = ProjectState::default();
        let sel = state
            .effective_selection(&reg, &Selection::default(), &presets, &names)
            .unwrap();
        assert_eq!(
            sel.features_of(reg.component("curl").unwrap()),
            Some(&BTreeSet::from(["ssl".to_owned()]))
        );
        assert_eq!(sel.deps_of(reg.component("curl").unwrap()).count(), 1);
        assert_eq!(sel.mode_of(reg.component("curl").unwrap()), "shared");

        let mut state = ProjectState::default();
        state
            .add_component_with_preset(&reg, "curl", presets.per_component.get("curl"))
            .unwrap();
        // State 只记录显式 Options；Bundle 默认值不写入 State。
        assert!(state.components["curl"].features.is_empty());
        assert!(state.components["curl"].deps.is_empty());
        let sel = state
            .effective_selection(&reg, &Selection::default(), &presets, &names)
            .unwrap();
        assert_eq!(
            sel.features_of(reg.component("curl").unwrap()),
            Some(&BTreeSet::from(["ssl".to_owned()]))
        );

        // 已有 State 的显式空集合才清空 Bundle 默认值。
        state.components.get_mut("curl").unwrap().features = vec!["-*".into()];
        let sel = state
            .effective_selection(&reg, &Selection::default(), &presets, &names)
            .unwrap();
        assert_eq!(
            sel.features_of(reg.component("curl").unwrap()),
            Some(&BTreeSet::new())
        );
    }

    #[test]
    fn component_feature_expression_extends_or_replaces_preset() {
        let mut reg = registry();
        let curl = reg.targets.get_mut("component:curl").unwrap();
        for name in ["a", "b", "c"] {
            curl.features
                .insert(name.into(), crate::recipe::Feature::default());
        }
        let presets = Selection {
            per_component: BTreeMap::from([(
                "curl".to_owned(),
                ComponentSpec {
                    features: Some(BTreeSet::from(["a".to_owned(), "b".to_owned()])),
                    ..Default::default()
                },
            )]),
            ..Default::default()
        };
        let names = vec!["curl".to_owned()];
        let features = |cli: &[&str]| {
            let cli = Selection::parse(
                &reg,
                &cli.iter()
                    .map(|item| (*item).to_owned())
                    .collect::<Vec<_>>(),
            )
            .unwrap();
            let sel = ProjectState::default()
                .effective_selection(&reg, &cli, &presets, &names)
                .unwrap();
            let mut out: Vec<String> = sel
                .features_of(reg.component("curl").unwrap())
                .unwrap()
                .iter()
                .cloned()
                .collect();
            out.sort();
            out
        };

        // 没写：preset。
        assert_eq!(features(&[]), ["a", "b"]);
        // 在 preset 上加减。
        assert_eq!(features(&["curl=feature:[c]"]), ["a", "b", "c"]);
        assert_eq!(features(&["curl=feature:[c,-a]"]), ["b", "c"]);
        // -*：替换 preset。
        assert_eq!(features(&["curl=feature:[-*,c]"]), ["c"]);
        assert!(features(&["curl=feature:[-*]"]).is_empty());
    }

    #[test]
    fn prune_deps_keeps_versions_and_drops_deps_outside_the_closure() {
        let reg = registry();
        let mut state = ProjectState::default();
        state.deps.insert(
            "libcurl".into(),
            DepState {
                package: String::new(),
                line: "8.23".into(),
                version: "8.23.0".into(),
                features: vec!["ssl".into(), "nghttp2".into()],
                variants: Vec::new(),
                ..DepState::default()
            },
        );
        // 已删除组件留下的历史依赖，这次闭包里没有。
        state.deps.insert(
            "openssl".into(),
            DepState {
                package: String::new(),
                line: "3.5".into(),
                version: "3.5.9".into(),
                features: vec![],
                variants: Vec::new(),
                ..DepState::default()
            },
        );

        let order = vec![reg.get("dep:libcurl").unwrap()];
        state.prune_deps(
            &order,
            &BTreeMap::from([("libcurl".to_string(), vec!["ssl".to_string()])]),
        );

        assert!(!state.deps.contains_key("openssl"));
        // 版本是上次真正编译过的，不按当前 catalog 重算。
        assert_eq!(state.deps["libcurl"].line, "8.23");
        assert_eq!(state.deps["libcurl"].version, "8.23.0");
        assert_eq!(state.deps["libcurl"].features, vec!["ssl", "nghttp2"]);
    }

    #[test]
    fn prune_bindings_keeps_only_the_current_closure() {
        let mut state = ProjectState::default();
        state
            .bindings
            .insert("openssl".into(), crate::bind::SlotChoice::bare("3.5"));
        state
            .bindings
            .insert("libmemcached".into(), crate::bind::SlotChoice::bare("1.1"));
        state
            .component_bindings
            .insert("swoole".into(), crate::bind::SlotChoice::bare("6.2"));

        state.prune_bindings(
            &BTreeSet::from(["php".to_owned(), "swoole".to_owned()]),
            &BTreeSet::from(["php".to_owned(), "openssl".to_owned()]),
        );

        assert_eq!(state.bindings.len(), 1);
        assert_eq!(state.component_bindings.len(), 1);
        assert_eq!(state.bindings["openssl"].line, "3.5");
        assert_eq!(state.component_bindings["swoole"].line, "6.2");
        assert!(!state.bindings.contains_key("libmemcached"));
    }

    #[test]
    fn reset_to_defaults_drops_saved_choices_and_keeps_product_state() {
        let mut state = ProjectState {
            active: true,
            product: "php".into(),
            series: "8.5".into(),
            installed_version: "8.5.13".into(),
            ..ProjectState::default()
        };
        state.bindings.insert(
            "zlib".into(),
            crate::bind::SlotChoice::named("zlib-ng-compat", "2.3"),
        );
        state.sections.insert("sapi".into(), TargetSelection::new());
        state.thread_safety = "zts".into();
        state.configure = vec!["--with-foo".into()];
        state
            .components
            .insert("xdebug".into(), ComponentState::default());
        state.deps.insert(
            "zlib".into(),
            DepState {
                package: "zlib-ng-compat".into(),
                line: "2.3".into(),
                version: "2.3.3".into(),
                features: Vec::new(),
                variants: Vec::new(),
                ..DepState::default()
            },
        );
        state.inputs.insert("php_path".into(), "/opt/php".into());

        state.reset_to_defaults();

        assert!(!state.active);
        assert!(state.bindings.is_empty());
        assert!(state.sections.is_empty());
        assert!(state.thread_safety.is_empty());
        assert!(state.configure.is_empty());
        assert!(state.components.is_empty());
        assert!(state.deps.is_empty());
        // 产品补丁、产品输入和构建环境不是“按默认配置重来”要重置的内容。
        assert_eq!(state.installed_version, "8.5.13");
        assert_eq!(state.inputs["php_path"], "/opt/php");
    }

    #[test]
    fn status_reflects_installed_flag() {
        let reg = registry();
        let mut state = ProjectState::default();
        assert_eq!(state.component_status("curl"), "available");
        state.add_component_with_preset(&reg, "curl", None).unwrap();
        assert_eq!(state.component_status("curl"), "pending");
        state.set_installed_all();
        assert_eq!(state.component_status("curl"), "installed");
        state.remove_component("curl");
        assert_eq!(state.component_status("curl"), "available");
    }

    #[test]
    fn inactive_state_stays_inactive_until_run_body_initializes_it() {
        let path =
            std::env::temp_dir().join(format!("phprt-state-inactive-{}.json", std::process::id()));
        let mut state = ProjectState {
            product: "php".to_owned(),
            series: "8.5".to_owned(),
            ..ProjectState::default()
        };
        state.build = Some(BuildState {
            mode: "oci".to_owned(),
            image: "sha256:abc".to_owned(),
            image_ref: "fedora:43".to_owned(),
            runtime: "youki".to_owned(),
            instance: "php-8.5".to_owned(),
        });
        state.save(&path).unwrap();
        let loaded = ProjectState::load(&path).unwrap();
        assert!(!loaded.active);
        assert!(loaded.components.is_empty());
        assert!(loaded.build.is_some());
        let _ = std::fs::remove_file(&path);

        // 旧文件没有 active 字段时仍按已初始化处理。
        std::fs::write(
            &path,
            r#"{"version": 4, "product": "php", "series": "8.5"}"#,
        )
        .unwrap();
        assert!(ProjectState::load(&path).unwrap().active);
        let _ = std::fs::remove_file(&path);
    }

    #[test]
    fn v3_state_is_migrated_to_packages() {
        let path = std::env::temp_dir().join(format!("phprt-state-v3-{}.json", std::process::id()));
        std::fs::write(
            &path,
            r#"{
              "version": 3, "active": true, "product": "php", "series": "8.5",
              "installed_version": "8.5.13",
              "bindings": { "zlib": "zlib-ng-compat@2.3" },
              "components": {},
              "deps": {
                "zlib": { "line": "zlib-ng-compat@2.3", "version": "2.3.3", "features": [] },
                "openssl": { "line": "3.5", "version": "3.5.9", "features": [] }
              }
            }"#,
        )
        .unwrap();
        let state = ProjectState::load(&path).unwrap();
        assert_eq!(state.version, state_version());
        assert_eq!(state.deps["zlib"].package, "zlib-ng-compat");
        assert_eq!(state.deps["zlib"].line, "2.3");
        assert_eq!(state.deps["openssl"].package, "openssl");
        assert_eq!(state.deps["openssl"].line, "3.5");
        assert_eq!(state.bindings["zlib"].package, "zlib-ng-compat");
        assert_eq!(state.bindings["zlib"].line, "2.3");
        let text = serde_json::to_string(&state).unwrap();
        let value: serde_json::Value = serde_json::from_str(&text).unwrap();
        assert_eq!(value["version"], serde_json::Value::from(state_version()));
        assert_eq!(value["deps"]["zlib"]["package"], "zlib-ng-compat");
        let _ = std::fs::remove_file(&path);
    }

    #[test]
    fn jpeg_package_is_migrated_to_libjpeg_turbo() {
        let path =
            std::env::temp_dir().join(format!("phprt-state-jpeg-{}.json", std::process::id()));
        std::fs::write(
            &path,
            r#"{
              "version": 4, "active": true, "product": "php", "series": "8.5",
              "installed_version": "8.5.13",
              "bindings": {
                "jpeg": { "package": "jpeg", "line": "3.1" },
                "libpng": { "line": "1.6" }
              },
              "components": {},
              "deps": {
                "jpeg": { "package": "jpeg", "line": "3.1", "version": "3.1.4.1", "features": [] },
                "webp": { "package": "webp", "line": "1.6", "version": "1.6.0", "features": [] }
              }
            }"#,
        )
        .unwrap();
        let state = ProjectState::load(&path).unwrap();
        assert_eq!(state.deps["jpeg"].package, "libjpeg-turbo");
        assert_eq!(state.deps["jpeg"].line, "3.1");
        assert_eq!(state.deps["jpeg"].version, "3.1.4.1");
        assert_eq!(state.bindings["jpeg"].package, "libjpeg-turbo");
        assert_eq!(state.bindings["jpeg"].line, "3.1");
        assert_eq!(state.deps["webp"].package, "webp");
        let _ = std::fs::remove_file(&path);
    }

    #[test]
    fn empty_jpeg_package_is_migrated_but_empty_binding_stays_empty() {
        let path = std::env::temp_dir().join(format!(
            "phprt-state-jpeg-empty-{}.json",
            std::process::id()
        ));
        std::fs::write(
            &path,
            r#"{
              "version": 4, "active": true, "product": "php", "series": "8.5",
              "installed_version": "8.5.13",
              "bindings": { "jpeg": { "line": "3.1" } },
              "components": {},
              "deps": {
                "jpeg": { "line": "3.1", "version": "3.1.4.1", "features": [] }
              }
            }"#,
        )
        .unwrap();
        let state = ProjectState::load(&path).unwrap();
        assert_eq!(state.deps["jpeg"].package, "libjpeg-turbo");
        assert_eq!(state.bindings["jpeg"].package, "");
        assert_eq!(state.bindings["jpeg"].line, "3.1");
        let _ = std::fs::remove_file(&path);
    }

    #[test]
    fn v7_state_migrates_with_empty_product_features() {
        let path = std::env::temp_dir().join(format!("phprt-state-v7-{}.json", std::process::id()));
        std::fs::write(
            &path,
            r#"{
              "version": 7, "active": true, "product": "nginx", "series": "1.31",
              "installed_version": "1.31.10",
              "components": {}, "deps": {}
            }"#,
        )
        .unwrap();
        let state = ProjectState::load(&path).unwrap();
        assert_eq!(state.version, state_version());
        assert!(state.features.is_empty());
        state.save(&path).unwrap();
        let saved = std::fs::read_to_string(&path).unwrap();
        assert!(
            saved.contains(&format!("\"version\": {}", state_version())),
            "{saved}"
        );
        let _ = std::fs::remove_file(&path);
    }

    #[test]
    fn v8_features_are_migrated_to_base_expressions() {
        // v8 → v9 补 ...，v17 → v18 再去掉：最终仍是「在 base 上加减」。
        let path = std::env::temp_dir().join(format!("phprt-state-v8-{}.json", std::process::id()));
        std::fs::write(
            &path,
            r#"{
              "version": 8, "active": true, "product": "nginx", "series": "1.31",
              "installed_version": "1.31.10",
              "features": ["-xcrypt"],
              "components": {"curl": {"features": ["argon2"]}},
              "deps": {"libcurl": {"features": ["-ssl"]}}
            }"#,
        )
        .unwrap();
        let state = ProjectState::load(&path).unwrap();
        assert_eq!(state.version, state_version());
        assert_eq!(state.features, ["-xcrypt"]);
        assert_eq!(state.deps["libcurl"].features, ["-ssl"]);
        // 组件原来是替换语义：补 -*。
        assert_eq!(state.components["curl"].features, ["-*", "argon2"]);
        let _ = std::fs::remove_file(&path);
    }

    #[test]
    fn v17_features_are_migrated_to_delta_expressions() {
        let path =
            std::env::temp_dir().join(format!("phprt-state-v17-{}.json", std::process::id()));
        std::fs::write(
            &path,
            r#"{
              "version": 17, "active": true, "product": "php", "series": "8.5",
              "installed_version": "8.5.14",
              "features": ["...", "a", "-b"],
              "components": {
                "gd": {"features": ["jpeg"], "deps": {"jpeg": ["[]"], "libpng": ["x"]}},
                "curl": {"features": ["[]"]},
                "zip": {"features": []}
              },
              "deps": {"libcurl": {"features": ["ssl"]}, "zstd": {"features": []}},
              "runtime_libs": {"libvips": {"package": "libvips", "line": "8.19", "features": ["...", "-fftw"]}}
            }"#,
        )
        .unwrap();
        let state = ProjectState::load(&path).unwrap();
        assert_eq!(state.version, state_version());
        assert_eq!(state.features, ["a", "-b"]);
        assert_eq!(state.components["gd"].features, ["-*", "jpeg"]);
        assert_eq!(state.components["gd"].deps["jpeg"], ["-*"]);
        assert_eq!(state.components["gd"].deps["libpng"], ["x"]);
        assert_eq!(state.components["curl"].features, ["-*"]);
        assert!(state.components["zip"].features.is_empty());
        assert_eq!(state.deps["libcurl"].features, ["-*", "ssl"]);
        assert!(state.deps["zstd"].features.is_empty());
        assert_eq!(state.runtime_libs["libvips"].features, ["-fftw"]);
        let _ = std::fs::remove_file(&path);
    }

    #[test]
    fn v10_state_migrates_with_empty_platform_bundle() {
        let path =
            std::env::temp_dir().join(format!("phprt-state-v10-{}.json", std::process::id()));
        std::fs::write(
            &path,
            r#"{
              "version": 10, "active": true, "product": "demo", "series": "1.0",
              "target": "demo", "tag": "default", "package_name": "demo-1.0",
              "installed_version": "1.0.0", "components": {}, "deps": {}
            }"#,
        )
        .unwrap();
        let state = ProjectState::load(&path).unwrap();
        assert_eq!(state.version, state_version());
        assert!(state.platform_bundle.is_empty());
        state.save(&path).unwrap();
        let saved = std::fs::read_to_string(&path).unwrap();
        assert!(
            saved.contains(&format!("\"version\": {}", state_version())),
            "{saved}"
        );
        let _ = std::fs::remove_file(&path);
    }

    #[test]
    fn v12_state_migrates_without_strip() {
        let path =
            std::env::temp_dir().join(format!("phprt-state-v12-{}.json", std::process::id()));
        fs::write(
            &path,
            r#"{"version":12,"active":true,"product":"php","series":"8.6","target":"php","tag":"default","package_name":"php-8.6"}"#,
        )
        .unwrap();
        let state = ProjectState::load(&path).unwrap();
        assert_eq!(state.version, state_version());
        assert!(state.strip.is_none());
        let _ = fs::remove_file(&path);
    }

    #[test]
    fn reset_to_defaults_drops_strip_policy() {
        let mut state = ProjectState {
            strip: Some(crate::strip::StripState::from_configs(
                &crate::strip::StripConfig {
                    enabled: true,
                    ..Default::default()
                },
                &crate::strip::StripConfig::default(),
            )),
            ..Default::default()
        };
        state.reset_to_defaults();
        assert!(state.strip.is_none());
    }

    #[test]
    fn old_state_version_is_rejected() {
        let path = std::env::temp_dir().join(format!("phprt-state-v2-{}.json", std::process::id()));
        std::fs::write(&path, r#"{"version":2,"php":"8.5.12","ext":{}}"#).unwrap();
        let err = ProjectState::load(&path).unwrap_err().to_string();
        assert!(err.contains("旧格式"), "{err}");
        let _ = std::fs::remove_file(&path);
    }
    #[test]
    fn dep_variants_and_static_intent_are_recorded() {
        let dep = Target {
            kind: Kind::Dep,
            name: "openssl".to_owned(),
            version: "3.5.10".to_owned(),
            ..Target::default()
        };
        let mut requests = crate::variant::Requests::new();
        for variant in [
            crate::variant::Variant::Shared,
            crate::variant::Variant::Static,
        ] {
            requests
                .entry("openssl".to_owned())
                .or_default()
                .insert(Some(variant), "主 unit".to_owned());
        }
        let mut state = ProjectState::default();
        state.set_deps(&[&dep], &BTreeMap::new(), &requests, &BTreeMap::new());
        assert_eq!(state.deps["openssl"].variants, ["shared", "static"]);

        state.default_static = true;
        state.reset_to_defaults();
        assert!(!state.default_static);
    }
    #[test]
    fn set_deps_keeps_explicit_source_for_a_dep_outside_the_build_order() {
        let mut state = ProjectState::default();
        let intents = BTreeMap::from([(
            "icu".to_owned(),
            crate::recipe::DepIntent {
                source: Some("system".to_owned()),
                ..Default::default()
            },
        )]);
        state.set_deps(
            &[],
            &BTreeMap::new(),
            &crate::variant::Requests::new(),
            &intents,
        );
        assert_eq!(state.deps["icu"].source, "system");

        // 没有显式意图、也不在构建图里的依赖不写进 state。
        state.deps.clear();
        state.set_deps(
            &[],
            &BTreeMap::new(),
            &crate::variant::Requests::new(),
            &BTreeMap::new(),
        );
        assert!(state.deps.is_empty());
    }

    #[test]
    fn v4_state_is_migrated_to_the_current_version() {
        let path = std::env::temp_dir().join(format!(
            "phprt-state-v4-migrate-{}.json",
            std::process::id()
        ));
        std::fs::write(
            &path,
            r#"{
              "version": 4, "active": true, "product": "php", "series": "8.5",
              "deps": {
                "openssl": { "package": "openssl", "line": "3.5", "version": "3.5.9", "features": [] }
              }
            }"#,
        )
        .unwrap();
        let state = ProjectState::load(&path).unwrap();
        assert_eq!(state.version, state_version());
        assert!(state.deps["openssl"].variants.is_empty());
        assert!(!state.default_static);
        let _ = std::fs::remove_file(&path);
    }

    #[test]
    fn v13_state_splits_component_and_dep_bindings() {
        let path =
            std::env::temp_dir().join(format!("phprt-state-v13-scope-{}.json", std::process::id()));
        std::fs::write(
            &path,
            r#"{
              "version": 13, "active": true, "product": "php", "series": "8.5",
              "components": {
                "swoole": { "line": "6.2", "version": "6.2.5", "installed": true }
              },
              "deps": {
                "openssl": { "package": "openssl", "line": "3.5", "version": "3.5.9" }
              },
              "bindings": {
                "swoole": { "line": "6.2" },
                "openssl": { "line": "3.5" }
              }
            }"#,
        )
        .unwrap();
        let state = ProjectState::load(&path).unwrap();
        assert_eq!(state.version, state_version());
        assert_eq!(state.bindings.len(), 1);
        assert_eq!(state.bindings["openssl"].line, "3.5");
        assert_eq!(state.component_bindings.len(), 1);
        assert_eq!(state.component_bindings["swoole"].line, "6.2");
        let _ = std::fs::remove_file(&path);
    }

    #[test]
    fn component_and_dep_bindings_can_share_a_name() {
        let mut state = ProjectState::default();
        state
            .component_bindings
            .insert("lz4".into(), crate::bind::SlotChoice::bare("0.8"));
        state
            .bindings
            .insert("lz4".into(), crate::bind::SlotChoice::bare("1.10"));
        let text = serde_json::to_string(&state).unwrap();
        let back: ProjectState = serde_json::from_str(&text).unwrap();
        assert_eq!(back.component_bindings["lz4"].line, "0.8");
        assert_eq!(back.bindings["lz4"].line, "1.10");
    }

    #[test]
    fn v6_state_keeps_deps_and_defaults_new_source_variant_fields() {
        let path = std::env::temp_dir().join(format!(
            "phprt-state-v6-migrate-{}.json",
            std::process::id()
        ));
        std::fs::write(
            &path,
            r#"{
              "version": 6, "active": true, "product": "php", "series": "8.5",
              "deps": {
                "openssl": { "line": "3.5", "version": "3.5.9", "features": [], "variants": ["shared"] }
              }
            }"#,
        )
        .unwrap();
        let state = ProjectState::load(&path).unwrap();
        assert_eq!(state.version, state_version());
        assert!(state.deps["openssl"].source.is_empty());
        assert!(state.deps["openssl"].variant.is_none());
        assert_eq!(state.deps["openssl"].variants, ["shared"]);
        let _ = std::fs::remove_file(&path);
    }

    #[test]
    fn v5_build_type_is_migrated_to_variants() {
        let path = std::env::temp_dir().join(format!(
            "phprt-state-v5-migrate-{}.json",
            std::process::id()
        ));
        std::fs::write(
            &path,
            r#"{
              "version": 5, "active": true, "product": "php", "series": "8.5",
              "deps": {
                "openssl": { "line": "3.5", "version": "3.5.9", "build_type": "static+shared" }
              }
            }"#,
        )
        .unwrap();
        let state = ProjectState::load(&path).unwrap();
        assert_eq!(state.version, state_version());
        assert_eq!(state.deps["openssl"].variants, ["shared", "static"]);
        let _ = std::fs::remove_file(&path);
    }
}
