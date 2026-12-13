# phprt-rs：统一 Spec DSL 重构开发计划

## 一、重构目标

将当前分散的组件选择、依赖版本绑定和依赖功能传递，统一为一套简单的 Spec DSL。

目标不是引入一门新的表达式语言，而是建立一种结构化的构建选择描述方式：

- 人可以直接编写 CLI。
- Agent 可以稳定生成、修改和检查 Spec。
- 未来 TUI 可以直接生成相同的 Spec，不需要额外的配置模型。
- Rust 内核使用统一的 Parser 和基础数据结构，再分别进行组件和依赖的语义校验。

**核心原则：统一语法和数据模型，不统一不同对象的业务语义。**

不引入 Spack 风格的函数、条件表达式、变量和复杂 DSL。

## 二、统一后的 DSL

### 2.1 基础语法

统一采用当前已经使用的 `名称=属性:值` 形式。

```text
SpecList  := Spec (";" Spec)*

Spec      := NAME ["=" Attribute ("," Attribute)*]

Attribute := KEY ":" VALUE
```

值支持普通字符串、列表和依赖 Feature 列表。

`;` 分隔不同 Spec，`,` 分隔同一个 Spec 的属性，`[]` 内的逗号属于列表内容。

例如：

```bash
--component 'curl=mode:shared,dep:libcurl[brotli,ldap];gd=feature:[jpeg,webp]'

--dep 'icu=source:managed,version:73.2;zlib=source:managed,provider:zlib-ng-compat,version:2.3,variant:static'
```

同样支持重复参数：

```bash
--dep 'icu=source:managed,version:73.2' \
--dep 'zlib=source:managed,provider:zlib-ng-compat,version:2.3,variant:static'
```

两种写法解析后必须得到相同的结果。

### 2.2 Component Spec

组件属性：

| 属性 | 含义 |
|---|---|
| `mode` | 组件挂载方式 |
| `version` | 组件版本线 |
| `feature` | 组件自身 Feature |
| `dep` | 组件向依赖传递 Feature 请求 |

示例：

```bash
phprt install php@8.5 \
  --component 'curl=mode:shared,dep:libcurl[brotli,ldap]' \
  --component 'swoole=mode:shared,dep:libcurl[psl,ssh]' \
  --component 'gd=feature:[jpeg,webp,freetype]'
```

保留当前依赖 Feature 的正负表达：

```bash
--component 'zip=mode:static,dep:libzip[encryption,-compression]'
```

- `compression`：显式启用。
- `-compression`：显式关闭，包括关闭 Bundle 默认值。
- 没有指定：遵循现有 State / Bundle 合并规则。

不要改成单独的 `--disable-dep-feature` 参数。

### 2.3 Dep Spec

依赖属性：

| 属性 | 含义 |
|---|---|
| `source` | 依赖来源 |
| `provider` | 实际提供依赖的 Recipe / Provider |
| `version` | 选择的版本线 |
| `variant` | 依赖构建变体 |

来源统一为：

| Source | 含义 |
|---|---|
| `managed` | phprt 独立构建、管理和复用 |
| `bundled` | 产品源码自带 |
| `system` | 操作系统提供 |

示例：

```bash
phprt install greatsql@8.4 \
  --dep 'icu=source:managed,version:73.2' \
  --dep 'zlib=source:managed,provider:zlib-ng-compat,version:2.3,variant:static'
```

### 2.4 明确区分 Component Mode 和 Dep Variant

这是本次重构必须保持的概念边界：

```bash
--component 'curl=mode:shared'
--dep 'libcurl=variant:static'
```

`mode` 表示组件自身如何构建和挂载。

`variant` 表示依赖实际提供哪种构建产物。

二者不能混为一谈。例如动态 PHP 扩展可以链接 PIC 的静态 libcurl。

另外，现有 `--static` 继续作为整体静态构建意向，未显式指定的依赖仍按当前 link unit 规则推导。显式 `--dep variant:` 优先于自动推导。

## 三、阶段一：建立通用 Spec Parser

主要修改：

- `src/recipe.rs`
- `src/main.rs`
- 必要时新增独立的 `src/spec.rs`

当前问题：

- `RawComponent` 和 `ComponentSpec` 是组件专用结构。
- `preparse()` 只预解析组件名称和 `version:`。
- `Selection::parse()` 负责组件语义解析。
- `parse_scheme()` 又有一套逗号分隔组件的特殊处理。
- `--dep` 完全没有进入这套 Parser，仍由 `pins_from_cli()` 单独解析 `NAME=LINE`。

将其收敛成两层：

**通用语法层：**

```rust
struct Spec {
    name: String,
    attributes: Vec<SpecAttribute>,
}

struct SpecAttribute {
    key: String,
    value: SpecValue,
}

enum SpecValue {
    Scalar(String),
    List(Vec<String>),
    DepFeatures(Vec<FeatureToggle>),
}

struct SpecList {
    items: Vec<Spec>,
}
```

上面是建议的数据模型，实际实现可以根据现有代码调整。

**业务语义层：**

```rust
struct ComponentSpec {
    mode: Option<String>,
    version: Option<String>,
    features: Option<BTreeSet<String>>,
    deps: BTreeMap<String, Vec<String>>,
}

struct DepSpec {
    source: Option<DepSource>,
    provider: Option<String>,
    version: Option<String>,
    variant: Option<Variant>,
}
```

要求：

1. 通用 Parser 不依赖 Recipe。
2. 先完成语法解析，再根据 Component / Dep 类型解释属性。
3. 版本线需要在 Recipe 完整加载之前参与绑定时，通用 AST 必须保留这些信息，供前置解析使用。
4. `[]` 中的逗号不能被误认为属性分隔符。
5. 支持 `;` 分隔多个 Spec。
6. 对括号不匹配、空属性、未知分隔结构给出明确错误。

对于多个参数中的同名对象：

- 不同属性可以合并。
- 相同属性出现冲突值时直接报错。
- 相同选择重复出现可以视为幂等。
- Feature 的开关继续使用现有显式开关合并规则。

不要简单地使用 `split(',')` 实现解析。

## 四、阶段二：统一 CLI 入口

主要修改：

- `src/main.rs`
- `src/recipe.rs`
- `src/marker.rs`

### 4.1 --component

保持现有可重复参数的行为，同时允许一个参数写多个 Spec：

```bash
--component 'curl=mode:shared,dep:libcurl[brotli];gd=feature:[jpeg,webp]'
```

### 4.2 --dep

把当前 `NAME=LINE` 的专用解析改成统一 Dep Spec Parser：

```bash
--dep 'icu=source:managed,version:73.2;zlib=provider:zlib-ng-compat,version:2.3,variant:static'
```

同样支持重复参数。

不新增：

- `--dep-source`
- `--dep-spec`
- `--dep-variant`

不为 source、provider、version、variant 分别增加 CLI 参数。

### 4.3 兼容旧语法

现有命令：

```bash
--dep zlib=1.3
--dep zlib=zlib-ng-compat@2.3
```

应继续作为兼容简写，解析后转换成统一的 DepSpec。

内部不能继续保留一套旧的依赖业务解析流程。

### 4.4 Add / Install / Plan / Update

这些命令使用同一套 Component / Dep Spec Parser。

`add` 当前使用位置参数传递单个组件：

```bash
phprt add php@8.5 'zip=mode:static,dep:libzip[-compression]'
```

保留这个使用形式，并让它复用相同的 Component Spec 语义；其 `--dep` 也使用统一的 Dep Spec List。

不在本次顺带改变 Add 的单组件命令定位。

### 4.5 Scheme 导出

修改 `scheme` 的命令生成与解析：

- 导出的组件和依赖选择使用规范 DSL。
- 版本、Provider、Source、Variant 都能够完整还原。
- 新导出的命令可以直接再次执行。
- 旧的逗号分隔方案列表继续兼容读取。

Scheme 是 Spec Parser 的重要消费者，不能遗漏。

## 五、阶段三：统一依赖选择和解析模型

主要修改：

- `src/bind.rs`
- `src/lock.rs`
- `src/recipe.rs`
- `src/plan.rs`
- `src/variant.rs`

建立清晰的依赖选择模型：

```text
DepSelection
  ├── slot
  ├── source
  ├── provider
  ├── version
  └── variant
```

Resolver 负责将用户选择解析成最终结果：

```text
DepSelection
      |
      v
Source Resolution
      |
      v
Provider Resolution
      |
      v
Version Resolution
      |
      v
Variant Resolution
      |
      v
Resolved Dependency
```

### 5.1 Provider

复用现有 `SlotChoice`、`PROVIDES` 和 `bind::resolve_choice()` 的能力。

例如：

```bash
--dep 'zlib=provider:zlib-ng-compat,version:2.3'
```

最终仍然通过 zlib 依赖槽选择 `zlib-ng-compat`，不能把 Provider 包名错误地当成另一个依赖槽。

### 5.2 Version

严格区分三个概念：

- Recipe：声明允许哪些版本线。
- Bundle：选择默认版本线。
- CLI：覆盖并明确选择版本线。

Recipe 中的兼容声明例如：

```python
allowed_lines = ["73.2", "73.3"]
```

它表示支持范围，不是默认选择。

CLI：

```bash
--dep 'icu=source:managed,version:73.2'
```

才是真正的版本选择。

不能让 Recipe 中的兼容约束被解释为默认版本。

### 5.3 Source

Source 优先级：

```text
CLI > State > Bundle > 唯一可用来源
```

Recipe 只声明来源能力和兼容约束，不声明默认选择。

如果 Recipe 支持多个 source，却没有 CLI 或 Bundle 提供选择，不能随意猜测一个来源，应明确报错。

对目前没有 source 声明的旧式 `needs`，保持原来的 managed 依赖行为，避免一次重构要求所有 Recipe 同时改写。

### 5.4 Variant

当前 `build::variant_requests()` 会根据主 link unit 和独立组件 link unit 自动推导依赖变体。

增加显式 Dep Variant 选择：

```bash
--dep 'libcurl=variant:static'
```

它是整个依赖槽的明确选择，覆盖自动推导出的 link unit 偏好。

例如：

```bash
--component 'curl=mode:shared' \
--dep 'libcurl=variant:static'
```

应该让动态 curl 扩展使用静态 libcurl，而不是因为组件是 Standalone 就强制请求 shared libcurl。

如果显式选择的变体不受 Recipe 支持，或者与已有约束冲突，直接报错。

不能将用户明确选择的 `variant` 静默替换成另一个变体。

## 六、阶段四：Bundle 和 Recipe 的职责

主要修改：

- `src/bundle.rs`
- `src/bind.rs`
- `recipes/bundles/defaults.toml`
- 产品 Bundle
- 对应产品 Recipe

### 6.1 Bundle 继续是默认配置

当前已有三层配置：

```text
bundles/defaults.toml
bundles/<product>/defaults.toml
bundles/<product>/<series>.toml
```

保留当前合并方式。

现有的：

```toml
[dep_features]
libzip = ["compression"]
```

仍然只表示默认启用 compression。

增加 Source 默认配置，例如：

```toml
[dep_sources]
icu = "bundled"
```

Source 默认配置也遵循 Global → Product → Series 的覆盖顺序。

默认版本仍然可以由现有 `[deps]` 提供，不要把它移入 Recipe 作为默认版本。

### 6.2 Recipe 声明来源能力与约束

增加一套依赖来源能力声明。

建议采用按依赖槽组织的声明，例如：

```python
dependency_sources = {
    "icu": {
        "allowed": ["bundled", "managed", "system"],
        "managed_lines": ["73.2", "73.3"],
    },
}
```

这是能力约束，不是用户选择。

该声明需要进入 Recipe 解析、校验和 Registry。

对于多来源依赖，Resolver 必须能区分：

- managed：进入 phprt 共享依赖构建和复用流程。
- bundled：由产品源码自身提供，不生成独立的 phprt 依赖构建任务。
- system：检测宿主提供的依赖，不构建独立的 phprt 依赖。

旧的 `needs` 继续作为 managed-only 依赖声明的简写。

### 6.3 Recipe 负责映射上游构建参数

Rust 内核不能硬编码 GreatSQL、MySQL 或其他产品的 CMake 参数。

为多来源依赖增加 Recipe 侧的来源适配声明，例如：

```python
dep_source_configure = {
    "icu": {
        "bundled": ["-DWITH_ICU=bundled"],
        "managed": ["-DWITH_ICU={dep:icu}"],
        "system": ["-DWITH_ICU=system"],
    },
}
```

最终字段名称和实际实现方式可以结合现有 BuildFlow / render 结构确定。

这里的原则是：Resolver 只提供已解析的 source 和依赖信息，Recipe 决定如何转换成上游构建参数。

不能假定所有 `WITH_*` 参数都支持安装路径。每个依赖都要按对应上游构建系统的实际能力声明可用来源和参数映射。

## 七、阶段五：GreatSQL 作为多来源依赖的第一个实际案例

主要修改：

- `recipes/products/greatsql/8.4.star`
- `recipes/bundles/greatsql/8.4.toml`

当前 GreatSQL Recipe：

```python
needs = ["openssl", "libaio", "ncurses"]
```

同时将以下依赖硬编码为 bundled：

```text
zlib
lz4
zstd
icu
protobuf
rapidjson
tirpc
editline
curl
```

本次不应该一口气把所有依赖都改成 managed/system。

先用 ICU 验证完整机制：

默认 Bundle：

```toml
[dep_sources]
icu = "bundled"
```

用户改为 phprt 管理：

```bash
phprt install greatsql@8.4 \
  --dep 'icu=source:managed,version:73.2'
```

选择 system：

```bash
phprt install greatsql@8.4 \
  --dep 'icu=source:system'
```

实现过程中要完成：

1. 将 ICU 声明为支持多来源的依赖。
2. 默认 bundled 时，不生成 managed ICU 构建任务。
3. 选择 managed 时，绑定 ICU 的具体版本线，进入 `opt/` 依赖构建和复用流程。
4. 选择 system 时，检测系统 ICU 的版本、头文件和库路径。
5. 根据选择使用 Recipe 中声明的 CMake 参数。
6. 将实际来源和解析结果纳入构建身份，避免 source 变化时错误复用旧构建。

其他 GreatSQL 依赖以后逐个扩展，不要为了统一 DSL 而改变它们当前已经工作的 bundled 行为。

## 八、阶段六：State、Add 和 Scheme 的一致性

主要修改：

- `src/state.rs`
- `src/main.rs`
- `src/marker.rs`

### 8.1 持久化用户选择

当前 State v6 中：

- `bindings` 保存用户显式指定的依赖版本线及 Provider。
- `DepState.variants` 保存实际构建出来的变体集合。

这两个概念必须继续区分。

新增 Source / 显式 Variant 的持久化字段，建议将现有 `SlotChoice` 抽象为完整的 `DepSelection`，避免 Provider、版本、Source、Variant 分散在多处且重复维护。

State 必须保存用户显式意图，而不是仅保存 Resolver 最终推导的结果。

提升 State schema 版本，并提供 v6 → 新版本的迁移。旧 State 中没有显式 Source / Variant 的依赖继续采用兼容的默认规则。

### 8.2 修复 Add 的提前返回

当前 `Cmd::Add` 在发现组件已经位于方案中且产物齐全时，会提前返回：

```rust
if in_scheme && !force {
    return Ok(RunOutcome::Done);
}
```

这发生在重新计算最终 `effective_selection` 之前。

需要调整为：

1. 先将 CLI Spec 与 State 合并。
2. 计算最终 Component / Dep 选择。
3. 与当前 State 对应的有效选择比较。
4. 没有任何变化时才作为 no-op 返回。
5. 如果显式选择发生变化，则继续 Resolver、构建和 State 更新。

例如，默认方案已经包含 zip 时：

```bash
phprt add php@8.5 \
  'zip=mode:static,dep:libzip[-compression]'
```

不能因为 zip 已经在方案里就忽略 `-compression`。

同时保留现有约束：组件 mode 需要改变时，仍然要求先 remove 再 add，不要顺带改变这条产品使用规则。

### 8.3 State 与 Bundle 的优先级

继续保留以下语义：

- Bundle 提供默认配置。
- State 保存已经明确选择的配置。
- CLI 显式选择覆盖 State。
- `-feature` 显式关闭可以覆盖 State 和 Bundle 的开启值。
- Bundle 默认值不能因为一次构建就永久写成 State 的显式选择。

## 九、阶段七：约束字段统一使用 variant

主要修改：

- `src/recipe.rs`
- `src/variant.rs`
- `src/build.rs`
- 所有使用 `ConstraintFact.linkage` 的 Recipe

当前：

```python
fact = {
    "unit": "parent",
    "dep": "pcre2",
    "linkage": "static",
}
```

统一修改为：

```python
fact = {
    "unit": "parent",
    "dep": "pcre2",
    "variant": "static",
}
```

例如 `recipes/components/nginx/lua-nginx-module.star`。

Rust 内部同步修改：

```rust
pub struct ConstraintFact {
    pub unit: String,
    pub dep: String,
    pub variant: String,
}
```

`variant::Rule` 中的 `linkage` 也改成 `variant`。

`build.rs` 中约束匹配、冲突信息和错误提示统一使用 variant 术语。

不保留 `linkage` 兼容别名。这是 Recipe DSL 内部字段的统一重命名，应同步完成所有 Recipe 和测试迁移。

## 十、阶段八：测试与文档

### Parser 测试

覆盖：

- 单个 Spec。
- 多个 Spec。
- 同一个参数中的多个 Spec。
- 多个重复参数。
- `[]` 内部的逗号。
- 重复属性、冲突属性和空值。
- 旧 `--dep NAME=LINE` 写法兼容。

### Component / Dep 语义测试

覆盖：

- Component 的 mode、version、feature。
- Component 向同一个依赖传递多个 Feature。
- `-feature` 覆盖历史显式开启和 Bundle 默认开启。
- Dep 的 source、provider、version、variant。
- Recipe 只声明兼容约束，不决定默认选择。
- Source / Provider / Version 组合不合法时给出明确错误。

### Resolver 和构建测试

覆盖：

- managed 依赖进入正常依赖闭包。
- bundled 不生成独立 managed 构建任务。
- system 依赖经过宿主检测。
- 显式 variant 覆盖自动推导。
- 不支持的 variant 报错。
- 约束 fact 使用 variant 后正常生效。
- 不同 source 和 variant 不会错误复用构建身份。

### State 和命令测试

覆盖：

- v6 State 迁移。
- State 的显式选择与 Bundle 默认值分开保存。
- Scheme 导出后重新执行，得到一致的选择。
- Add 对已存在组件的配置变化能够正确处理。
- 无变化的 Add 仍然保持幂等。

### 文档

更新 CLI 使用文档和 Recipe 编写规范，明确：

- Spec 的语法。
- Component 与 Dep 的属性表。
- 多 Spec 的分隔规则。
- `mode` 与 `variant` 的区别。
- `managed` / `bundled` / `system` 的区别。
- Recipe 约束、Bundle 默认和 CLI 选择之间的边界。

## 十一、实施顺序与边界

建议按以下顺序分批开发：

1. **先完成通用 Parser 和 AST。** 让 Component 和 Dep 都能得到统一的语法解析结果，先不要一次性改变 Resolver。
2. **接入 DepSpec。** 将 `--dep` 从 `NAME=LINE` 升级为多 Spec，同时保留旧语法兼容。
3. **调整 State 和 Scheme。** 持久化 Source / Variant 的用户选择，确保方案可导出和还原。
4. **加入显式 Dep Variant。** 修改 `build::variant_requests()` 和约束处理，统一 `linkage` → `variant`。
5. **加入多来源依赖解析。** 完成 Recipe 能力约束、Bundle 默认和 source-aware Resolver。
6. **用 GreatSQL ICU 验证。** 保留 bundled 默认，支持 managed/system 的明确选择。
7. **修复 Add 合并和提前返回。** 保证显式 Spec 修改不会被静默忽略。
8. **完善文档、兼容处理和测试。**

以下内容不属于本次重构范围：

- 实现 TUI 本身，只保证统一 AST 可以被未来 TUI 使用。
- 引入 Spack 式条件表达式和函数 DSL。
- 取消组件 `dep:` 的 Feature 传递机制。
- 增加一组 source / provider / version / variant 专用 CLI 参数。
- 一次性将所有 GreatSQL bundled 库改成 managed/system。
- 改变现有 `--static` 的整体构建意向规则。

## 十二、需要始终保持的设计边界

```text
Recipe
  声明依赖关系、来源能力、支持版本和构建约束
          |
          v
Bundle
  提供默认 Source、版本线、Feature 和组件选择
          |
          v
CLI / Agent / TUI
  使用统一 Spec 表达明确的用户选择
          |
          v
Spec Parser
  生成统一 AST
          |
          v
Typed Selection
  ComponentSpec / DepSpec
          |
          v
Resolver
  合并选择、绑定 Provider、解析 Source / Version / Variant
          |
          v
Build Plan
  构建、复用或检测对应依赖
          |
          v
State / Scheme
  保存显式意图并可还原
```

最重要的约束是：

**Recipe 声明允许什么，Bundle 决定默认选什么，CLI / Agent / TUI 表达用户选什么，Rust 内核负责验证和求解。**

统一 DSL 的目标是让这四层之间有稳定、简单、可序列化的接口，而不是让 Rust 内核承担越来越多隐藏的产品构建规则。
