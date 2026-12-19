# phprt Package 分包设计方案 4

状态：已完成（2026-12-19，commit 450df48）。仅作历史；现行行为见
[design/PACKAGE-MIGRATION.md](../../design/PACKAGE-MIGRATION.md) 与
[design/RECIPES.md](../../design/RECIPES.md)。

本文在方案 3 的基础上继续演化，重点明确 Package 的版本组织边界、产品与扩展的关系，以及不同类型 Package 的身份和资源归属。

本文讨论 Package 的组织、职责、身份和关系，以及 Recipe、BuildDefinition、Resolver、ResolvedTarget 与 Plan 的数据关系；不涉及 Rust 加载器、Resolver 或构建内核的具体实现细节。

---

## 1. 设计目标

将当前 `recipes/` 中的产品、组件、依赖和工具拆分为独立 Package，统一组织在 `packages/` 下。

每个 Package 是一个独立的软件资源组织单位，具有自己的身份、构建定义、源码来源和必要的辅助资源。

本次设计希望解决：

- 产品、组件、依赖和工具拥有清晰独立的资源边界。
- Package 不等于一个具体的软件补丁版本或固定版本系列。
- 同一个 Package 可以根据实际资源组织管理一个或多个版本系列。
- 产品可以包含自己的内置组件 Recipe。
- 产品的外部扩展可以独立成为 Component Package，并明确声明自己扩展哪个产品。
- Package 之间通过逻辑身份和关系建立联系，不通过物理文件路径引用。
- 不同类型的 Package 不强制采用相同的内部结构。
- 保留当前 Starlark Recipe 的多版本构建能力；版本兼容矩阵作为索引信息放在 `package.toml`。
- 先通过 Nginx 完成完整分包实践，再逐步扩展到 PHP、GreatSQL 等产品。

## 2. Package 的基本组成

一个 Package 采用三个基础文件：

```text
package/
    package.toml        # 必需，包入口和身份
    xxx.star            # 必需，构建定义 Recipe
    source.toml         # 可选，源码版本和更新配置
    ...                 # 包内辅助资源
```

| 文件 | 职责 | 必需 |
|---|---|---|
| package.toml | Package 身份、类型、归属、兼容约束、内置组件和 Recipe 清单 | 是 |
| xxx.star | 选定目标的构建行为、构建条件和构建依赖 | 是 |
| source.toml | 源码版本、下载地址、SHA256、上游更新规则 | 否 |

### 2.1 package.toml

`package.toml` 是 Package 的唯一入口，负责描述 Package 身份、包类型、逻辑产品归属、版本系列、内置组件登记、依赖槽提供关系和 Recipe 入口。

- 所有 Package 都必须显式声明 `schema`、`kind`、`name`、`id`、`recipe`。
- `id` 是 Package 定义的全局唯一标识，不代表产品变体、版本系列或构建能力。
- 组件包使用 `product` 声明宿主逻辑产品；`extends` 不再是 `package.toml` 字段。
- 产品包通过 `series`、`extendable` 和 `[components]` 描述资源范围与登记归属。
- 依赖包通过 `[provides]` 声明异名依赖槽的提供关系。
- 外部组件包必须包含 `[compat]` 表，其内部结构由兼容关系专题定义。
- `source` 不是字段；是否存在 `source.toml` 是文件系统事实。

它回答的问题是：

**这个包是什么？它负责哪些资源范围？它登记或关联了哪些资源？**

`package.toml` 是扫描阶段读取的索引文件，不要求先读取或执行 Star 脚本；兼容矩阵和依赖线约束必须在扫描时就能得到。

完整字段和校验规则见 §2.4。

目录名称和目录层级只用于组织和阅读，不表达 Package 的程序语义。

### 2.2 Recipe

Package 的构建定义继续采用现有 Starlark 声明方式，不重新设计一套构建 DSL。

Recipe 负责：

- 实际构建方式：`modes`、`prepare`、`tools`、`needs`、`configure`、`build`、`profile`、`domain`、`ignored` 等。
- 各版本系列的构建差异，通过声明上下文中已确定的目标自身事实（产品系列、自身版本线、角色等）选择声明分支；不读取尚未确定的依赖绑定和最终选择结果。
- 构建级条件，例如 feature 的 `requires`、`domain` 支持范围和 `modes`。
- feature、configure 参数和构建依赖。

Recipe 不再声明：

- 产品系列列表、产品包身份和组件归属。
- `PRODUCT_LINES`、`PRODUCT_DEP_LINES` 等全局兼容矩阵。
- `PROVIDES`、`BUILTIN_EXTS` 等资源身份和归属索引。
- 内部源码版本线；源码版本与下载信息由 `source.toml` 提供。

版本兼容矩阵和依赖线约束不在 Recipe 中声明，由 `package.toml` 索引提供；Recipe 只处理已经选定的版本线和组合如何构建。Recipe 的构建级条件不能替代 Package 兼容约束，也不能反向修改 Package 索引。

它回答的问题是：

**这个目标如何构建？在当前组合下哪些构建能力成立？**

### 2.3 source.toml

`source.toml` 统一承担当前 `catalog.toml` 和 upstream 配置的职责。

内容包括：

- 软件版本系列。
- 具体补丁版本。
- 源码下载 URL。
- SHA256。
- 上游查询配置。
- 在线升级规则。

它回答的问题是：

**这个包从哪里获取源码？有哪些可用版本？是否支持在线更新？**

不再将 Catalog 和 Upstream 拆成两个文件。

### 2.4 package.toml Schema

本节确定 `package.toml` 的候选 Schema，只覆盖字段结构、身份规则和基础校验，不展开 `[compat]` 内部结构、依赖解析规则和 Bundle 合并规则。

#### 2.4.1 身份字段

三个身份字段职责分离：

| 字段 | 语义 | 使用范围 |
|---|---|---|
| `name` | 逻辑资源名称：产品名、组件名、依赖名或工具名 | 所有 Package，必填 |
| `id` | 某一份 Package 定义的唯一标识 | 所有 Package，必填，Repository 内全局唯一 |
| `product` | 组件所属的逻辑产品名 | 仅 Component Package，必填 |

规则：

- `id` 不能由目录名、文件名或 `name` 自动推导，也不能用于表达产品变体、系列或构建能力。
- `product` 是 Component Package 的宿主逻辑产品名，对应 Product Package 的 `name`，不是 Product Package 的 `id`。
- `product` 替代原来的 `extends` 字段；`extends` 不再出现在 `package.toml` 中，只可作为概念描述。
- 产品本身没有 `variant` 字段。SAPI、线程模型、静态或共享等形态由产品包、Product Bundle 和用户参数组合产生。

各类型的逻辑身份和唯一性：

| 类型 | 逻辑身份 | 唯一性规则 |
|---|---|---|
| Product | `name` | 允许同一逻辑产品存在多个 Package 定义，由不同 `id` 区分 |
| Component | `(product, name)` | 同一逻辑产品下的组件名唯一，不依赖任何 Product Package 的 `id` |
| Dep | `name` | 唯一 |
| Tool | `name` | 唯一 |

无论类型如何，`id` 始终全局唯一。

Bundle 引用语义与此保持一致：

- Bundle 的 `package` 引用 Product Package 的 `id`，选择具体产品包定义。
- Bundle 的 `product` 引用 Product Package 的 `name`，表达逻辑产品或选择范围。
- Product Bundle 必须显式声明 `package` 定位具体产品包定义，不能仅凭 `product` 隐式选择；找不到匹配定义直接报错。

#### 2.4.2 通用字段和字段矩阵

所有四类 Package 的通用顶层字段：

| 字段 | 类型 | 约束 |
|---|---|---|
| `schema` | 整数 | 必填，当前只接受 `1`；缺失、类型错误或未知版本直接报错 |
| `kind` | 字符串 | 必填，只能是 `product`、`component`、`dep`、`tool` |
| `name` | 字符串 | 必填，逻辑资源名称 |
| `id` | 字符串 | 必填，Package 定义唯一标识，全局唯一 |
| `recipe` | 字符串 | 必填，包内主 Recipe 的相对路径，必须通过严格路径校验 |

四类 Package 的字段矩阵：

| 字段 | Product | Component | Dep | Tool |
|---|---|---|---|---|
| `schema` | 必填 | 必填 | 必填 | 必填 |
| `kind` | 必填 | 必填 | 必填 | 必填 |
| `name` | 必填 | 必填 | 必填 | 必填 |
| `id` | 必填 | 必填 | 必填 | 必填 |
| `recipe` | 必填 | 必填 | 必填 | 必填 |
| `series` | 必填 | 禁止 | 禁止 | 禁止 |
| `extendable` | 可选 | 禁止 | 禁止 | 禁止 |
| `product` | 禁止 | 必填 | 禁止 | 禁止 |
| `[components]` | 可选 | 禁止 | 禁止 | 禁止 |
| `[provides]` | 禁止 | 禁止 | 可选 | 禁止 |
| `[compat]` | 禁止 | 必填 | 禁止 | 禁止 |

字段细节：

- `series`：Product 专属，非空字符串数组，不能重复；即使只有一个系列也使用数组；顺序不表达身份语义。
- `extendable`：Product 专属，可选布尔值，省略视为 `false`。
- `recipe`：必须是相对路径；规范化后不能越出 Package 根目录；符号链接解析后的真实目标也不能越出 Package 根目录；目标必须是可加载的 Star 文件。仅检查字符串前缀不足以通过校验。
- `[compat]`：Component 专属且必填，确定为表。空表允许通过语法解析；它在后续兼容性校验中是否具有实际意义由兼容规则决定，本轮不定义内部字段。
- `package.toml` 不声明 `source` 字段；`source.toml` 是否存在直接由文件存在性决定。

已知待补的 Schema 缺口（不改变已确认字段，后续专题确定）：

- 产品级依赖线约束：当前 Product Recipe 的 `LINES` 可以声明产品本体对依赖槽的允许版本线；Product Package 当前字段矩阵尚无对应表，需确定增加产品级依赖线约束表还是保留在其他层。
- 平台约束：当前 Recipe 顶层 `PLATFORM`、版本线平台条件和 Feature `requires.platform` 分层存放；Product / Dep / Tool 的平台约束在新 Package/Source 体系中的位置需要后续兼容专题确定，不能全部塞进 Component 的 `[compat]`。
- 无源码 Product Package（例如 FrankenPHP 等由外部工具获取源码的特殊构建产品）的 `source.toml` 和版本记录规则见 §4.5 的待确认说明。

#### 2.4.3 `[components]` 结构

`[components]` 是 Product Package 专属的可选表，key 是组件名，value 是组件条目。

每个组件条目只允许 `recipe` 和 `deps` 两个字段：

| 字段 | 类型 | 约束 |
|---|---|---|
| `recipe` | 字符串 | 可选；有值时必须是包内相对路径、通过严格路径校验并指向可加载的 Star 文件；省略表示没有独立 Component Recipe |
| `deps` | 表 | 可选；按产品系列声明依赖槽约束 |

`deps` 结构：

- 第一层 key 是产品系列名，必须属于当前 Product Package 的 `series`。
- 第二层 key 是依赖槽名。
- value 是非空字符串数组，表示该依赖槽允许的版本线；数组内不能重复。
- 某个系列未声明 `deps` 表示没有额外依赖线约束；一旦声明某个槽，就按列出的版本线严格约束。

组件身份和登记归属是两件事：

- **逻辑身份**是 `(product, component)`，例如 `(php, openssl)`，不随 Product Package 的 `id` 或系列变化。
- **登记归属**是某个 Product Package 的 `id` 和 `series` 中登记了该组件，表示该产品包在哪些系列中包含它。
- 同一个逻辑组件可以由多个 Product Package 定义分别登记；它们仍是同一个 `(product, component)`。例如标准 PHP 产品包和 FrankenPHP 方向的 PHP 产品包都可以登记 `openssl`。
- `deps` 中按系列列出的约束只是组件在特定产品系列中的依赖线约束，不参与组件身份计算。
- 组件名由 `[components]` 的表 key 确定，不在条目内部重复声明。

最小登记条目合法：

```toml
[components.ffi]
```

它表示已登记的内置组件，不表示有独立构建节点，也不表示没有构建能力；它如何参与产品主 Recipe 的配置和构建，留给组件构建专题。

组件条目内禁止出现 `name`、`product`、`modes`、`features`、`compat`、`provides`、`source` 等字段。

#### 2.4.4 `[provides]` 结构

`[provides]` 是 Dep Package 专属的可选表。

- 第一层 key 是 Dep Package 自己的版本线。
- 第二层 key 是它能填充的依赖槽名。
- value 是非空字符串数组，表示该版本线为该槽提供的逻辑版本线；数组内不能重复。
- 第一层 key 必须存在于该包 `source.toml` 的 `[versions]` 中；没有 `source.toml` 的 Dep Package 不允许声明 `[provides]`。
- 槽名不能为空；同一版本线下不能重复声明同一槽。
- 槽名与包自身 `name` 相同时不需要也不建议重复写 `[provides]`；`[provides]` 用于异名槽。
- 一个版本线可以声明多个槽，不同版本线可以分别声明不同的提供关系。
- 具体槽解析、多 provider 冲突和依赖线交集由依赖专题定义。

#### 2.4.5 严格 Schema 和未知字段策略

- `schema` 是顶层整数，当前只接受 `1`；不存在嵌套 `schema`。
- 顶层未知字段直接报错，不忽略。
- 所有嵌套表拒绝未知字段，包括 `[components]`、`[provides]` 以及后续定义的 `[compat]` 内部字段。
- 缺少必填字段、类型不匹配、出现当前 Package 类型禁止的字段，均直接报错。
- 一个 `package.toml` 只描述一个 Package，不支持多 Package 数组。
- 校验错误必须包含文件路径、字段路径和具体原因，例如缺失、禁止或类型错误。
- Package 身份、组件登记、源码版本和构建行为是四类不同信息，即使参与同一次构建，也不混入同一份声明。

## 3. Package、Source、Recipe 的职责边界

目标是把 Package 的资源身份与组织关系从 Recipe 中分离，使扫描阶段只读取索引就能建立 Package 索引；Recipe 只在选定资源组合后描述如何构建。

### 3.1 三者职责划分

| 层 | 负责 | 不负责 |
|---|---|---|
| Package（`package.toml`） | 包类型、名称、产品系列、产品包 `id`、组件宿主逻辑产品 `product`、`extendable`、内置组件登记、Recipe 入口、兼容矩阵、依赖线约束、`provides` | 具体构建命令、configure 参数、feature 实现、依赖的实际构建参数 |
| Source（`source.toml`） | 源码版本线、具体版本、下载地址、SHA256、上游更新信息 | 构建能力、Package 之间的兼容关系、组件归属 |
| Recipe（`*.star`） | 选定目标的构建行为：`modes`、`prepare`、`tools`、`needs`、`features`、`configure`、`build`、`profile`、`domain`、`ignored`，以及 feature 的 `requires` 等构建条件 | Package 身份、产品系列列表、组件归属、全局兼容矩阵、源码索引 |

Recipe 不再维护 Package 身份和资源组织信息，以下内容迁入 Package 索引：

- 产品系列列表。
- `PRODUCT_LINES`、`PRODUCT_DEP_LINES`，统一为 `package.toml` 中按系列的 `deps` 约束。
- 声明依赖槽归属的 `PROVIDES`，迁入 `package.toml` 的 `[provides]`。
- 产品内置组件集合 `BUILTIN_EXTS`，迁入产品包的 `[components]`。

但构建行为不能因为名称相似而一起迁移。例如 PHP Recipe 中的 `BUILTIN_DISABLE` 描述的是 configure 关闭参数，属于构建行为，继续留在 Recipe。

### 3.2 Package 兼容约束与 Recipe 构建条件

两者回答的问题不同，不能互相替代：

- **Package 兼容约束**：某个组件能否用于某个产品系列，属于 `package.toml` 索引。例如 Swoole 6.3 支持哪些 PHP 系列、平台限制、依赖线约束；产品内置组件按系列声明依赖线约束；依赖包通过 `provides` 声明能填充的依赖槽。
- **Recipe 构建条件**：某个具体构建能力在当前组合下是否成立，属于 Recipe。例如 OpenSSL 扩展的 `argon2` feature 要求产品系列 8.4~8.6 且 OpenSSL 3.5；`domain` 支持哪些 SAPI 和线程模型；`modes` 支持 static/shared 中的哪些形态。

不能为了扫描阶段获得完整 Package 索引，就把 Recipe 中所有 `requires` 搬到 Package。

Recipe 声明阶段可以读取目标自身已固定的产品系列、自身版本线（如适用）、角色和平台等事实，并据此声明构建能力、参数模板和必要的行为分支；依赖绑定、依赖来源、最终选中的 Feature/mode/domain、最终 variant 等 Resolver 结果不进入声明阶段的 `ctx`，只能在 Rust 形成 `ResolvedTarget` 后用于对 `BuildDefinition` 中的声明行为求值。Recipe 不能自行声明产品系列集合、改写 Package 兼容关系或反向修改 Package 索引。

产品本身没有 `variant` 字段。PHP 的 SAPI、线程模型、静态或共享形态，都是“产品包 + Product Bundle + 用户参数”组合产生的构建结果；`variant` 只属于基础库或构建形态，例如 `static` / `shared`。

### 3.3 `ctx` 与 `self`

`ctx` 是只读上下文，但必须区分**声明阶段**和**最终行为阶段**。不为此引入多套 ctx 类型：两者使用同一只读字段模型，只按阶段限制可见字段。Recipe 只接收声明阶段的 ctx；最终行为阶段由 Rust 基于 `ResolvedTarget` 对 `BuildDefinition` 的声明行为求值，不把最终结果回传给 Recipe。

声明阶段允许访问的信息：

- Package 身份和 Recipe 角色（只读）。
- 当前目标的逻辑产品名 `product`、产品系列 `product_series`。
- 当前目标自身已选定的版本线/包线或产品版本，以及当前源码记录 `self` 的只读视图。
- 角色信息（如 Builtin Component、External Component、Dep、Tool），由 Package Index 决定。
- 平台和构建宿主事实（platform/host）。
- 当前目标自身在 Package/Source 索引中已固定的属性。

声明阶段禁止访问：

- 依赖槽绑定（`bindings`、`deps`）以及依赖 package、provider、版本线、来源、依赖 variant。
- 最终 Feature 集合、最终 mode、最终 domain 选择结果。
- 已解析的工具结果和最终构建前缀、工作目录。
- 全量 Package Index 查询、重新扫描目录或重新发现候选包的能力。
- 任何允许 Recipe 改写 Package 索引、身份或解析结果的接口。

最终行为阶段由 Rust 在内部增加解析结果和执行路径信息：最终组件/mode/Feature/domain 选择、依赖槽绑定、provider、来源、variant、已解析工具、`{prefix}`/`{tree}`/`{build}`/`{dep:...}` 等执行上下文。这些信息只用于对 `BuildDefinition` 的声明行为求值并生成 `Plan`，不暴露为可变对象供 Starlark 回写。

| 数据 | 声明阶段 ctx | 最终行为阶段 ctx |
|---|---|---|
| Package 身份 | 只读（角色、逻辑名、`id`、`product` 等） | 只读，来自 `ResolvedTarget`，禁止覆盖 |
| Series | 已选定的产品系列/宿主产品系列 | 提供 |
| Bundle 选择 | 只提供已确定的固定事实（选中的产品包/系列、自身版本线；不提供最终组件/Feature 组合） | 提供完整合并后的有效默认、用户显式覆盖及其来源 |
| 用户 Feature 选择 | 不提供（Recipe 声明能力，不依赖最终选择） | 提供原始表达式和求值后的最终 Feature 集合 |
| Recipe 声明 | 不适用（正在生成） | 作为 `ResolvedTarget` 的组成部分只读持有，不通过 ctx 修改 |
| 依赖槽 needs | 不提供解析后的绑定；Recipe 自己正在声明 needs | 提供激活需求的槽集合及合并后的槽绑定 |
| Provider 选择 | 禁止 | 提供（provider/package） |
| 依赖来源 | 禁止 | 提供最终 `managed` / `bundled` / `system` |
| 最终 Feature 集合 | 禁止 | 提供 |
| 构建参数 | 禁止（Recipe 只声明模板、条件和来源分支） | 由行为求值产生并展开到执行上下文，不交回 Starlark |

| 实体 | 声明阶段 | 最终行为阶段 |
|---|---|---|
| `self` | 只读源码记录视图；内置组件继承产品当前源码记录 | 同上，来自 `ResolvedTarget` 的当前源码记录 |
| `variant` | 不存在 | 仅作为 Dep/构建形态的 Resolver 结果存在；产品没有 `variant` |
| `modes` | Recipe 声明支持集合 | 提供 Resolver 选中的实际 mode |
| `features` | Recipe 声明能力与条件 | 提供最终选中的 Feature 集合 |
| `domain` | Recipe 声明构建领域和选项约束 | 提供最终选择结果 |
| `tools` | Recipe 声明工具需求 | 提供已解析工具 |
| `needs` | Recipe 声明依赖需求 | 提供已解析依赖绑定和来源 |

`ctx` 仍然不提供：`ctx["variant"]`（产品没有 `variant`，构建形态由产品包、Bundle 和用户参数共同解析）；整个 Package Index 的查询接口、重新扫描目录或重新发现候选包的能力；让 Recipe 重新判定兼容关系或身份冲突的能力。

`self` 表示当前选定的源码版本记录，即 `ctx["self"]`，包含当前源码线的 `line`、`version`、`url`、`sha256` 等信息：

- 产品、外部组件、依赖和需要源码的工具包，`self` 来自自身 Source Index 中当前选中的产物记录。
- 产品内置组件没有自己的 `source.toml` 版本线，版本跟随产品包；其 `self` 继承产品当前选中的源码记录，由只读角色信息标明它是产品内置组件，不单独维护源码版本。
- `self` 是 Rust 提供的只读源码记录，不是 Recipe 的返回值；Recipe 不再输出 `version` / `url` / `sha256` 等源码身份字段。

内置还是外部由 Package 归属决定，不再由产品 Recipe 的 `bundled` 推导。内置组件 Recipe 和外部组件 Recipe 原则上分开，不再用同一个 Recipe 根据 `is_bundled` 同时承担两套身份、来源和版本逻辑。`ctx` 中可以保留只读的角色分类，但不能用它重新判定 Package 身份、组件归属或版本来源。

### 3.4 扫描、声明与构建流程

```text
扫描 package.toml / source.toml / Bundle 声明
    |
    +-- Package Index：身份、角色、系列、内置组件登记、
    |                  [components].deps、[compat]、[provides]、Recipe 入口
    +-- Source Index：版本线、具体补丁、URL、SHA256
    +-- Bundle Index：Platform Bundle、Product Bundle
    |
    v
选择产品、系列、产品包 id、默认或显式 Bundle，合并用户显式选择
    |
    v
确定基础组合：选中的组件、组件/依赖的版本线选择输入、Bundle 默认
    |
    v
声明阶段：按 Package Index 入口加载需要的 Recipe（每个目标一次）
    - Product / Builtin Component / External Component：
      在所属包和产品系列确定后加载
    - Dep / Tool：
      在被依赖槽选中且自身版本线确定后按需加载
    - 传入声明 ctx（仅目标自身固定事实，不含依赖解析结果）
    - Recipe 返回完整 BuildDefinition
    |
    v
Rust 校验 BuildDefinition
    - 角色字段权限、结构、类型、跨引用、占位符语法
    - 此时不解析依赖槽绑定
    |
    v
基础依赖解析（Resolver）
    - 收集已加载目标的顶层 needs
    - 使用 Package Index 的 compat / deps / provides、Source Index、
      Bundle 默认、用户 pin、来源默认解析依赖槽
    - 确定 provider / package / version line / source
    - Dep 目标自身版本线确定后，按需加载其 Recipe（仍只执行一次）
    - 递归展开基础依赖闭包
    |
    v
Feature 求解
    - 用基础依赖的最终解析结果判断 requires.dep
    - 显式选择不满足：报错
    - Bundle 默认不满足：提示并丢弃
    - 得到最终 Feature 集合；不重新计算基础依赖闭包
    |
    v
条件依赖展开
    - 已激活 Feature 的 needs 加入依赖闭包
    - 解析新增依赖槽；按需加载新增 Dep/Tool Recipe
    - requires.dep 不得引用这些新引入的槽
    |
    v
形成 ResolvedTarget（Rust Core 管理，不可变）
    = Package 身份 + 角色
    + 当前 Source 记录
    + 最终选择（组件、mode、domain、Feature）
    + 依赖槽绑定（provider / package / line / source / variant）
    + 已解析工具
    + BuildDefinition
    |
    v
构造最终行为上下文，按 ResolvedTarget 求值 BuildDefinition 声明
    - Feature configure / disable、Need.configure 最终来源分支
    - Dep shared/static 变体、Flow 参数、占位符展开
    - 生成 configure / build / prepare / install / verify 行为
    |
    v
Plan
    |
    v
执行构建
```

各阶段职责：

- **扫描与建索引阶段**只使用 `package.toml`、`source.toml` 和 Bundle 声明，不执行 Star Recipe；检查 Package 结构、身份唯一性、组件归属、内置/外部登记和包级索引关系。
- **声明阶段**按 Package Index 的入口位置加载 Recipe，每个目标只求值一次。Recipe 只能读取声明 ctx（目标自身固定事实），返回完整 `BuildDefinition`；不能读取依赖绑定、最终 Feature 集合或最终构建路径。Rust 在此时校验角色字段权限、声明结构和跨引用。
- **基础依赖解析阶段**由 Resolver 消费 `BuildDefinition` 的顶层 `needs`、Package Index、Source Index、Bundle 和用户选择，解析 provider/package/line/source。Resolver 不依赖尚未形成的 Recipe 声明：依赖目标在其自身版本线确定后才加载 Recipe，形成该目标的 `BuildDefinition` 后继续展开其需求。
- **Feature 求解与条件依赖展开阶段**使用基础依赖的最终结果判断 `requires.dep`，确定最终 Feature 集合，再把激活 Feature 的 `needs` 加入闭包。该阶段是确定性的单向流程，不引入通用固定点求解器；规则见 §3.9.2。
- **ResolvedTarget 与行为求值阶段**由 Rust 组合不可变解析结果，再对 `BuildDefinition` 中声明的行为进行选择、展开和求值，生成 `Plan`。Recipe 不执行第二次。

扫描和校验分两层，不能混淆：

- **Package 级约束**在 Package Index / Resolver 阶段检查，例如包身份冲突、组件归属、兼容矩阵、依赖槽提供关系、依赖线约束。
- **Recipe 构建条件**在声明校验、Feature 求解或行为求值阶段检查，例如 `domain` 对 SAPI/线程模型的支持、`modes` 支持范围、Feature 的 `requires`、`bundled_disable` 与登记组件的对应关系。
- 失败时必须区分是 Package 索引层、Recipe 声明层、依赖解析层还是行为求值层不接受该组合。

### 3.5 迁移原则

1. Package 不执行构建逻辑，不成为第二套 Recipe。
2. Recipe 不定义 Package 身份、组件归属、全局兼容关系和源码索引。
3. Source 只管理源码版本与来源，不声明构建能力和包关系。
4. `ctx` 区分声明阶段与最终行为阶段且只读：声明阶段只提供目标自身已固定的事实，最终解析结果由 Rust 用于对 BuildDefinition 声明行为求值；`ctx` 不负责重新发现资源，Recipe 不能反向改变 Package 索引。
5. 不为了登记 Package 资源而强制创建空 Recipe；内置组件可以登记但没有独立 Recipe。
6. 不增加重复描述已有组织关系的配置；同一事实只在 Package、Source、Recipe 中的一层声明。
7. 迁移以完整可运行的依赖闭包为单位逐步推进，不要求一次性重构所有构建逻辑。

### 3.6 Recipe 角色与统一构建定义

Package 类型与 Recipe 角色不是同一个维度。一个 Product Package 可以同时拥有产品主 Recipe 和多个内置组件 Recipe，因此不能只根据 `kind = "product"` 决定 Recipe 的字段权限。

五种 Recipe 角色由 Package Index 和 Recipe 入口位置确定：

| Recipe 角色 | Package 来源 | 入口位置 |
|---|---|---|
| Product | Product Package | 顶层 `recipe` |
| Builtin Component | Product Package | `[components.<name>].recipe` |
| External Component | Component Package | 顶层 `recipe` |
| Dep | Dep Package | 顶层 `recipe` |
| Tool | Tool Package | 顶层 `recipe` |

Recipe 不能自行声明或修改角色。Recipe 角色、Package 身份和源码记录均由索引或 Rust Core 决定，不属于 `BuildDefinition`。

#### 3.6.1 对象模型与执行边界

```text
Recipe（每个目标一次求值，只读声明 ctx）
    |
    v
BuildDefinition（完整不可变声明）
    |
    | Rust 组合
    |
    +-- Package Index
    +-- Source Index
    +-- Resolver Result
    |
    v
ResolvedTarget（Rust Core 管理，不可变）
    |
    v
Behavior Evaluation（Rust 按 ResolvedTarget 求值声明行为）
    |
    v
Plan
```

- `Recipe` 只在声明阶段执行一次，返回完整的 `BuildDefinition`。不再因版本线解析、Feature 求解、variant 选择或第二遍 pins 重新执行 Recipe。
- `BuildDefinition` 是完整声明，不拆成“声明部分”和“行为部分”两个对象；包含构建能力、依赖需求、行为模板和描述/审计信息。`Recipe` 不需要执行两次，后续行为不是重新运行 Recipe，而是由 Rust 基于 `ResolvedTarget` 对其声明进行选择、展开和求值。
- `BuildDefinition` 不包含 Package 身份、源码记录、Resolver 结果、用户选择结果，也不包含已展开的最终参数或执行路径。
- `ResolvedTarget` 由 Rust Core 组合生成，包含 Package 身份和角色、当前源码记录、最终解析选择结果（组件、mode、domain、Feature、依赖槽绑定、provider、来源、variant、工具）和完成的 `BuildDefinition`。
- `ResolvedTarget` 由 Rust Core 管理，不把可变内部对象暴露给 Starlark；Recipe 不能覆盖或回写。
- `Plan` 是行为求值结果：最终 configure 参数、build Flow 命令、prepare/install/verify 步骤以及路径、前缀、输入和工具位置等；不进入 Starlark。

#### 3.6.2 字段归属

| 类别 | 信息 | 所有权 | 是否属于 BuildDefinition |
|---|---|---|---|
| Package 身份与角色 | `kind`、`name`、`id`、`product`、`series`、Recipe 角色、入口位置 | Rust / Package Index | 否 |
| 源码记录 | `line`、`version`、`url`、`sha256`、`self` 的来源 | Rust / Source Index / ResolvedTarget | 否 |
| 用户与 Bundle 选择 | 选中的组件集合、组件 mode、Feature 原始表达式、domain 选择、工具选择、依赖来源/版本线/变体偏好 | Resolver / ResolvedTarget | 否（只作为声明求值输入） |
| 解析结果 | 最终组件/mode/Feature/domain、依赖槽绑定、provider、package、line、source、variant、工具 | Rust / Resolver / ResolvedTarget | 否 |
| 构建能力 | components `modes`、`features`、Feature `requires`、`domain`、Product `profile.modes`、`toolchain`、Component `constraints`、Dep `build.shared`/`build.static` 能力 | Recipe | 是 |
| 依赖与工具需求 | 顶层 `needs`、Feature `needs`、`tools`、Feature `requires` 条件 | Recipe | 是 |
| 构建行为 | `prepare`、`configure`、`configure_options`、`disable`、`build` Flow、`Need.configure` 来源分支、Dep `rebuild`、Product `profile` 行为字段（`tools`、`runtime`、`post_install`、`verify`、`entry`、`env`、`register`、`backup`、`bundled_path` 等）、`domain` 条目行为字段、Tool `prebuilt`/`env`/`feature_checks`、Component `env`/`modules`/`ini`/`ini_lines`/`source_path` | Recipe | 是（以未展开声明/模板保存） |
| 描述与审计 | `desc`、`ignored`、`audit` | Recipe | 是（不参与构建行为） |
| 最终执行结果 | 最终 configure 参数、build/install 命令、展开后的路径、前缀、工具位置 | Rust / Behavior Evaluation / Plan | 否 |

`profile` 不能仅凭名称判断为描述性数据：其中的 `modes`、`post_install`、`runtime`、`verify`、`entry`、`env`、`tools` 等都是实际构建、安装或验证行为声明，必须归入 `BuildDefinition` 的行为部分；`desc`、`ignored`、`audit` 才是描述或审计信息。

#### 3.6.3 声明语义与字段清单

`BuildDefinition` 的完整字段范围按现有声明能力归纳为：

- **能力字段**：Product 的 `domain`、`toolchain`、`profile.modes`；Component 的 `modes`、`features`、`constraints`；Dep 的 `build.shared`/`build.static` 库形态能力。
- **依赖与工具需求**：顶层 `needs`、Feature `needs`、`tools`、Feature `requires`；Dep 角色在构造时自动补的 `make`/`ar`/`ranlib`/`sh` 基线工具需求仍属于 Dep 的工具需求声明。
- **行为字段**：`prepare`、`configure`、`configure_options`、`build` Flow（`autoconf` / `cmake` / `script`）、`Need.configure`、`disable`、Component/Tool `env`、Component `modules`/`ini`/`ini_lines`/`source_path`、Dep `rebuild`、Product `profile` 的构建/安装/运行/入口行为字段、Product `domain` 各条目的 `flags`/`disable_flags`/`artifacts`/`post_install`/`verify`/`verify_modules`/`entry`/`entry_template`/`config`、Tool `prebuilt`、Tool `feature_checks`。
- **审计与描述**：`desc`、`ignored`、`profile.audit`。

字段语义约束：

| 字段（类别） | Recipe 声明 | Resolver / 最终行为结果 |
|---|---|---|
| `modes` | 组件支持的模式 | Resolver 选中的实际 mode；默认值来自 Bundle/产品 profile 策略 |
| `features` | 支持的 Feature、条件、参数模板及 `requires` | 最终选中的 Feature 集合；Recipe 不能修改 |
| `domain` | 构建领域声明和选项约束 | 最终选择结果；不在 Recipe 声明默认值 |
| `tools` / `toolchain` | 构建工具需求、编译器档位需求 | 已解析工具、工具链探测结果 |
| `needs` | 依赖需求声明（slot + sources + 可选 configure） | 已解析依赖绑定、provider、来源 |
| `prepare` / `configure` / `build` | 构建行为模板与声明 | 按最终路径、前缀、variant、占位符展开后的执行步骤 |
| `profile` | Product 的挂载、安装、运行、验证、入口行为声明 | 行为求值后的安装/验证/入口计划 |
| `ignored` / `desc` / `audit` | 描述或审计信息 | 不参与构建行为 |
| `variant`（Dep） | 不在 Recipe 声明；能力由 `build.shared`/`build.static` 声明 | 最终 Resolver/Plan 选中的 shared/static；不是 Recipe 字段 |
| `dep_variants`（Bundle） | 不在 Recipe 声明；属于 Bundle 默认策略 | Resolver 按 link unit、约束和默认值得到最终 variant |
| `self` / `line` / `version` / `url` / `sha256` | Recipe 不声明、不返回 | Rust 提供的只读身份/源码记录 |

声明接口保留类型化构造函数 `product()`、`component()`、`dep()`、`tool_target()`（Tool Recipe 顶层入口构造函数；不与构建期工具需求 API `tool()` 冲突）。构造函数负责声明接口和早期参数检查；最终角色由 Rust 根据 Recipe 在 Package Index 中的入口位置确定，不能把构造函数名称当成角色的唯一依据。本轮不锁定 Starlark API 的具体语法。

无独立 Recipe 的内置组件继续保持：不生成 `BuildDefinition`，不创建空 Recipe，不创建占位构建节点，其配置和构建行为由产品主 Recipe 的 `BuildDefinition` 管理；其构建图细节留给后续组件构建专题。

### 3.7 构建能力字段权限

`modes`、`features`、`requires`、`domain` 在五种角色中的权限：

| 字段 | Product | Builtin Component | External Component | Dep | Tool |
|---|---|---|---|---|---|
| `modes` | 禁止 | 允许，非空 | 允许，非空 | 禁止 | 禁止 |
| `features` | 允许 | 允许 | 允许 | 允许 | 禁止 |
| 顶层 `requires` | 禁止 | 禁止 | 禁止 | 禁止 | 禁止 |
| Feature `requires` | 允许 | 允许 | 允许 | 允许，受限 | 禁止 |
| Domain `requires` | 允许 | 禁止 | 禁止 | 禁止 | 禁止 |
| `domain` | 允许 | 禁止 | 禁止 | 禁止 | 禁止 |

规则：

- **`modes`**：Component `modes` 表示组件怎样挂载到宿主产品；Dep `dep_variants` 表示依赖库自身的构建变体，两者不能混淆。`modes` 只声明支持范围，默认 mode 不在 `BuildDefinition` 中：Recipe 不声明 `default_mode`，默认值由 Bundle 或产品 profile 决定，最终选择由 Resolver 放入 `ctx`。
- **`features`**：Feature 定义是能力声明，不是默认配置。Recipe 只声明支持哪些 Feature；最终启用的集合由 Bundle 默认值和用户选择经 Resolver 产生，进入 `ctx`，Recipe 不能修改。Feature 不声明 `default` 或 `enabled`。
- **`requires`**：不设置顶层 `requires`，条件必须依附于 Feature 或 Domain 条目。Feature `requires` 是 Feature 的可用条件，不是 Package 全局兼容声明；某个 Feature 不可用不意味着整个 Package 不可用。显式选择不满足时报错；Bundle 默认不满足时提示并丢弃，且不重新计算基础依赖闭包。其中 `requires.dep` 判断基础依赖的最终 Resolved managed 绑定，key 必须属于目标顶层 `needs`，不允许 Feature 用自身 `needs` 引入依赖后再判断自身是否可用；完整规则见 §3.9.2。
- **`domain`**：Product 专属，声明产品构建领域和选项约束，例如 SAPI、线程模型以及 FrankenPHP 的产品构建输入；不负责默认选择，具体选择由 Bundle 和用户参数决定。

### 3.8 Feature 内部结构

Feature 使用统一的数据模型，但按 Recipe 角色限制字段权限。Tool 不支持 Feature，以下字段在 Tool 中全部禁止。

| Feature 字段 | Product | Builtin Component | External Component | Dep |
|---|---|---|---|---|
| `needs` | 允许 | 允许 | 允许 | 允许 |
| `configure` | 允许 | 允许 | 允许 | 允许 |
| `disable` | 允许 | 允许 | 允许 | 允许 |
| `configure_options` | 允许 | 禁止 | 禁止 | 禁止 |
| `requires` | 允许 | 允许 | 允许 | 允许，条件受限 |
| `artifacts` | 允许 | 禁止 | 禁止 | 禁止 |
| `verify` | 允许 | 禁止 | 禁止 | 禁止 |
| `desc` | 允许 | 允许 | 允许 | 允许 |

Builtin Component 与 External Component 的 Feature 权限完全一致；它们的差异由 Package 来源、宿主归属和源码关系决定，不另设两套 Feature 机制。

字段语义：

- `needs`：仅选中该 Feature 时额外增加的依赖需求。Feature `needs` 与顶层 `needs` 使用相同的 Need 结构（`slot` + `sources` + 可选 `configure`）；Feature 未选中时其 `needs` 不进入依赖闭包和有效来源交集，但组件自身的 `deps` 约束仍然有效。Feature `needs` 不能作为该 Feature 自身或用于其 `requires.dep` 判断的依赖引入来源。
- `configure`：启用 Feature 时追加的正向构建参数；不表示默认启用。
- `disable`：Feature 未启用时使用的负向参数，用来关闭上游默认开启的能力。
- `configure_options`：Product 专属的选项合并机制；组件和 Dep 需要追加参数时继续用普通 `configure`，不扩散选项合并能力。
- `requires`：Feature 可用条件，条件 key 按角色限制：

  | 条件 key | Product | Builtin Component | External Component | Dep |
  |---|---|---|---|---|
  | `product` | 允许 | 允许 | 允许 | 禁止 |
  | `dep` | 允许 | 允许 | 允许 | 禁止 |
  | `commands` | 允许 | 允许 | 允许 | 允许 |
  | `platform` | 允许 | 允许 | 允许 | 允许 |

  Product 的 `product` 表示当前产品系列；Component 的 `product` 表示宿主产品系列，`dep` 表示依赖槽对应的版本线；Dep 不知道消费方产品，不能声明消费方系列或消费方依赖线条件。`requires.dep` 的语义、依赖引入来源限制和显式/默认选择策略见 §3.9.2。

- `artifacts`：Product Feature 启用后并入产品产物的额外安装树相对路径。
- `verify`：Product Feature 启用后的安装结果验证项。
- `desc`：所有支持 Feature 的四种角色都可写的可读说明，仅用于展示，不参与构建、兼容判断或默认选择。

明确排除的 Feature 字段和语义：

- 不允许 Feature 声明 `default` / `enabled`；默认启用归 Bundle，最终选择归 Resolver。
- 不允许 Feature 内部声明 `modes`、`build`、`prepare`、`tools`、`profile`、`domain`。
- 不允许 Feature 声明 Package 身份或源码字段。
- 不允许 Feature 的 `requires` 引用其他 Feature。

`needs` 与 Package `deps` 是叠加关系，不是替代关系：

- `package.toml` 的 `[components.<name>.deps]` 是组件被纳入对应产品系列时的依赖线约束。
- Feature `needs` 是选中该 Feature 时才增加的依赖需求。
- `needs` 创建需求，`deps` 只约束已经出现的需求，不单独创建依赖节点。

### 3.9 `needs` 依赖需求模型

`needs` 只表达依赖需求；版本约束和最终解析分属另外两层：

| 层次 | 信息 | 归属 |
|---|---|---|
| 需求 | 当前目标需要哪个依赖槽，以及允许从哪些来源取得 | Recipe |
| 约束 | 某个产品系列下，该依赖槽允许哪些版本线 | Package Index |
| 解析结果 | 最终选择哪个 Package、provider、版本线、来源、变体 | Resolver → `ctx` |

规范化后的 Need 条目：

| 字段 | 语义 |
|---|---|
| `slot` | 逻辑依赖槽名，例如 `openssl`、`jpeg`、`zlib` |
| `sources` | Recipe 声明的允许来源集合，取值 `managed` / `bundled` / `system`，非空且不重复 |

约束：

- 版本线不进入 `needs`；Provider 和具体包名不进入 `needs`；最终来源由 Resolver 解析后进入 `ctx`。
- `sources` 只表达能力，不表达偏好或优先级；数组顺序不能解释为优先级。来源默认值属于 Bundle，用户参数可以显式指定来源，Resolver 验证选择是否在有效允许集合内并完成解析。
- 如果 Starlark API 保留裸字符串简写，只能作为语法糖，归一化后仍必须得到明确的 `slot` 和 `sources`。
- `needs` 的位置和权限：顶层 `needs` 和 Feature `needs` 对 Product、Builtin Component、External Component、Dep 允许；Tool 禁止库依赖和 Feature。
- `needs` 与 Package `deps` 叠加：`needs` 创建需求，`deps` 约束需求，不单独创建依赖节点。Feature 未选中时其 `needs` 不进入依赖闭包，但组件 `deps` 约束仍保留在组件上下文中，只在出现该槽需求时参与约束。
- 同一目标中顶层 `needs` 与多个被选中 Feature 的 `needs` 指向同一个槽时，合并为同一个依赖节点，不生成多个构建节点；各条声明都生效，不出现后一个覆盖前一个。
- 来源允许集合取交集，但交集只针对**同一个依赖解析上下文中的同一个逻辑槽**；不同目标之间不能把所有 `sources` 全局取交集，节点是否共享属于 Resolver 的依赖图问题。交集为空时解析失败。
- 同一个槽合并为一个依赖节点，不等于它的所有构建行为也自动合并；节点身份、来源约束、版本约束和消费方配置是不同维度。
- 顶层 `needs` 和 Feature `needs` 列表中不允许重复声明同一个槽。
- 顶层 `needs` 与 Feature `needs` 使用同一 Need 结构；Feature `needs` 只在对应 Feature 激活时参与有效需求和有效来源交集。

#### 3.9.1 `Need.configure` 行为

Need 条目在 `slot`、`sources` 之外可带可选的按来源区分的 `configure`，它是**依赖需求的消费端行为**，不是来源选择机制。

结构：

| 字段 | 语义 |
|---|---|
| `configure` | 可选；来源 → 字符串数组的参数映射；key 只能取 `managed`、`bundled`、`system` |

规则：

- `configure` 的每个 value 都是字符串数组，允许空数组，表示该来源不需要额外参数。
- 缺省归一化：省略 `configure` 等价于为 `sources` 中每个来源都贡献空数组；这是 Rust 内部规范化结果，不要求 Starlark 用户写出空分支。
- 显式声明 `configure` 时必须完整覆盖 `sources`：不能缺少某个声明来源，也不能出现未声明的来源。这样可以区分“有意声明空参数”与“遗漏来源”。
- 生效条件：拥有该 Need 的目标被选中；如果是 Feature 内的 Need，该 Feature 已激活；依赖来源解析已完成。
- 分支选择：只应用最终来源对应的分支；其他来源分支不传入 configure，也不参与当前构建。
- 最终来源由 Bundle 默认值、用户显式选择和 Resolver 决定，进入 `ctx`；Recipe 不决定最终来源。

同一槽存在多条 Need 时，合并依赖节点但保留各自参数贡献：

- 同一个目标中顶层 `needs` 与多个被选中 Feature 的 `needs` 指向同一槽时，有效来源集合取交集；最终来源对应每个活跃 Need 的匹配分支，各条贡献都追加到消费方构建参数中。
- 不互相覆盖、删除，也不由后声明者替换先声明者；内部不提前把多条贡献压平成无归属的字符串数组。
- 内部保留贡献归属，例如：

  ```text
  NeedContribution
      slot: openssl
      owner: base
      source: managed
      arguments: [...]

  NeedContribution
      slot: openssl
      owner: feature.curl
      source: managed
      arguments: [...]
  ```

- 统一参数装配阶段再处理顺序，不依赖目录或 Map 遍历顺序。
- 有效来源交集为空时，在参数展开前报解析错误；最终来源不在有效允许集合内时报错。
- Feature 未选中时，其 Need 不参与有效来源交集，其参数贡献不生效。

与其他字段和机制的关系：

- `Need.configure` 不参与 Product 专属的 `configure_options` 选项合并机制；它贡献的是原始参数列表。
- 多条 Need 的贡献是追加关系，不能删除或覆盖其他声明、Feature 自身 `configure`、`disable` 等产生的参数。
- 基础 `configure`、Feature `configure`、Need `configure`、`disable` 和 `configure_options` 的最终排列顺序由后续统一参数装配规则确定；Need 内部不提前决定顺序。
- 角色权限：Product、Builtin Component、External Component、Dep 允许；Tool 禁止，因为 Tool 不支持库依赖和 Feature。

占位符校验：

- 所有分支都执行静态语法检查，确保占位符格式合法。
- `{dep:<slot>}` 占位符只能出现在 `managed` 分支，因为它依赖托管构建产出的安装前缀；`bundled`、`system` 分支不能使用。
- 占位符校验按实际分支检查，且对所有已声明的分支都执行，即使某个 Feature 当前未选中，也不能把未激活分支当成免检区域。
- 其他占位符规则由统一占位符与构建行为专题负责。

#### 3.9.2 Feature `needs` 与 `requires.dep`

Feature 的 `needs` 和 `requires.dep` 属于不同层次：

- `needs` 是条件依赖需求：Feature 激活时创建依赖需求。
- `requires.dep` 是 Feature 可用性条件：判断基础依赖槽最终解析出的版本线是否满足要求。

规则：

1. **`requires.dep` 判断最终 Resolver 结果，不判断候选能力。**
   - 判断对象是基础依赖槽最终解析出的 managed 绑定的包线/逻辑线；
   - 不按“存在某个满足条件的候选 provider/版本线”判断；
   - 非 managed 来源（`bundled` / `system`）没有托管版本线绑定，应视为不可判定/不满足并给出明确原因。
2. **`requires.dep` 的 key 必须属于当前目标的基础 `needs`（顶层 `needs`）。**
   - 不允许引用同一 Feature 自己的 `needs`；
   - 不允许仅由其他 Feature 的 `needs` 引入；
   - 因此该依赖槽在 Feature 求解前已进入基础依赖解析，不依赖 Feature 激活状态。
3. **禁止 Feature 通过自己的 `needs` 引入依赖，再用 `requires.dep` 判断自身是否可用。**
   - 这类声明在校验阶段直接报错，不交给求解阶段处理；
   - 需要条件依赖时，应把依赖放入顶层 `needs`，由 Feature 控制其参数或额外行为，或拆分为不同职责的 Feature。
4. **`requires.dep` 是可用性条件，不是版本线约束输入。**
   - 不参与依赖槽的版本线求解；
   - 不会因为 Feature 选择而改变基础依赖的 provider/version line。
5. **显式选择的 Feature 不满足条件时立即报错。**
   - 错误需指出目标、Feature、不满足的条件、实际解析结果和选择来源（Bundle/state/CLI）；
   - 找不到 Feature 定义也直接报错。
6. **Bundle 默认 Feature 不满足条件时提示并丢弃，不重新计算基础依赖闭包。**
   - 被丢弃的 Feature 不是任何基础依赖槽的引入者；
   - 其 `needs` 从未进入依赖闭包；
   - 其余 Feature 的可用性只依赖基础依赖、产品系列、命令和平台，不依赖其他 Feature，因而可独立判定。
7. **执行顺序是单向的，不需要固定点求解器。**

   ```text
   顶层 needs（基础依赖需求）
       |
       v
   解析基础依赖（得到最终 provider / line / source）
       |
       v
   判断 Feature available（requires.dep 只读基础依赖结果）
       |
       v
   确定最终 Feature 集合（显式不满足报错；默认抛弃）
       |
       v
   展开激活 Feature 的 needs（只新增依赖需求，不反向影响 Feature 可用性）
       |
       v
   解析新增依赖槽并展开最终依赖闭包
   ```

不推荐的规则：

- 用“候选 provider/候选线存在满足条件”代替最终解析结果；
- 允许 Feature 自己的 `needs` 引入 `requires.dep` 判断的槽；
- 允许其他 Feature 的 `needs` 作为唯一引入来源，导致 Feature 之间隐式顺序依赖；
- 默认 Feature 丢弃后重跑整个依赖闭包，引入多次解析和结果振荡；
- 把 `requires.dep` 当作 Resolver 的版本线约束，导致 Feature 选择与版本线选择互相反馈、需要通用固定点求解。

## 4. source.toml 的边界

`source.toml` 是可选文件。

是否需要下载源码和是否支持在线升级，是两个不同的问题。

### 4.1 版本线结构

`source.toml` 的顶层按版本线组织，不重复写包名：

```toml
# packages/dep/openssl/source.toml

[versions."3.0"]
artifacts = [
  { version = "3.0.16", url = "https://.../openssl-3.0.16.tar.gz", sha256 = "..." },
]

[versions."3.5"]
artifacts = [
  { version = "3.5.4", url = "https://.../openssl-3.5.4.tar.gz", sha256 = "..." },
]

[upstream]
url = "https://api.github.com/repos/openssl/openssl/releases?per_page=100"
link = '...'
version = '...'
```

- `[versions]` 的 key 是版本线，不是具体补丁号。
- 每条版本线用 `artifacts` 数组保存补丁，每个补丁声明 `version` / `url` / `sha256`。
- 默认取数组内版本最大的补丁，与顺序无关；显式 `--version` / `--lock` 按版本精确取源码，缺失时报错。
- 旧补丁保留不删除，每条线的 `artifacts` 不能为空。

### 4.2 需要源码并支持在线升级

存在 `[upstream]` 表示整包支持在线更新。

- `[upstream]` 是包级别的一个规则，属于该包唯一的源码来源流，不按版本线分别写多套规则。
- 在线更新只更新已声明版本线内的补丁，不自动新增版本线。
- 新增版本线仍需同时处理 `package.toml` 的系列或兼容矩阵、`source.toml` 的新线以及对应 Star 构建规则。
- 是否支持在线更新由是否存在 `[upstream]` 决定，不由版本线数量决定。

### 4.3 需要源码但版本固定

不需要引入 `fixed = true` 或特殊的单版本语法。固定版本仍然是一条普通版本线，只是没有 `[upstream]`：

```toml
[versions."1.5"]
artifacts = [
  { version = "1.5", url = "https://.../libunistring-1.5.tar.xz", sha256 = "..." },
]
```

- 没有 `[upstream]` 的包不参与自动更新，版本和地址手工维护。
- 版本线和具体补丁号可以不同，例如 `[versions."7.88"]` 下只有补丁 `7.88.1`。
- 第一阶段不增加“同一包内部分版本线可更新、部分固定”的线级开关。

### 4.4 不需要独立下载源码

不需要源码的包可以没有 `source.toml`：

```text
some-tool/
    package.toml
    some-tool.star
```

例如宿主系统提供的工具，没有源码版本线。产品包的内置扩展也不单独写版本线，直接跟随产品包的源码版本和 `source.toml`；其 `self` 继承产品当前选中的源码记录，由只读角色信息区分它是内置组件。

### 4.5 版本线集合的校验

`source.toml` 的版本线集合必须与包的索引一致：

| 包类型 | `source.toml` 中 `[versions]` 的 key |
|---|---|
| 产品包 | 必须与 `package.toml` 的 `series` 完全一致 |
| 外部组件包 | 必须与 `package.toml` 中 `[compat]` 的 key 完全一致 |
| 依赖包、工具包 | 即该包自己的版本线集合；没有宿主系列矩阵 |
| 产品包的内置扩展 | 不单独写 `[versions]`，版本跟随产品包 |

- 产品包少了某个 `series` 对应的线、或多了未声明的线，都报错。
- 外部组件 `source.toml` 的版本线和 `[compat]` 必须一一对应。
- 依赖包和工具包没有宿主兼容矩阵，版本线直接由 `source.toml` 定义。

无源码 Product Package（例如当前实现中 FrankenPHP 这类由外部工具链获取源码的特殊构建产品）不适用上表产品行：它们没有可下载的源码版本线，版本记录和校验方式需要后续 Source/无源码产品专题确定。在规则确定前，不默认要求它们提供与 `series` 一致的 `source.toml` `[versions]`。

### 4.6 一个 Package 的源码来源边界

一个 Package 最多管理一条独立的软件源码来源流。

例如：

- PHP 本体及其内置扩展共用 PHP 源码来源，可以放在同一个产品包。
- Swoole 有自己的独立上游源码，应成为独立组件包。
- OpenSSL 有自己的独立上游源码，应成为独立依赖包。

一个 Package 可以包含多个 Recipe，但不能因为 Recipe 数量增加，就把多个独立软件的源码来源混合在一个 Source 中。

不同 Package 不共享可变的 Source 数据。在线更新只写入拥有对应版本数据的 Package。

## 5. Package 的版本组织原则

Package 不等于具体软件补丁版本，也不强制所有产品采用相同的版本系列拆分方式。

需要区分：

| 概念 | 示例 | 含义 |
|---|---|---|
| 软件身份 | PHP、Nginx、OpenSSL、Swoole | 这是什么软件 |
| 版本系列 | PHP 8.5、Nginx 1.30、OpenSSL 3.5 | 软件所属的版本线 |
| 具体补丁版本 | PHP 8.5.13、Nginx 1.30.2 | 实际下载和构建的版本 |
| Package | php-8.4-8.5、nginx、swoole | 资源组织和管理单位 |

**Package 的划分应当由构建资源的组织边界决定，而不是直接由软件版本系列决定。**

不同类型的软件可以采用不同的 Package 组织方式。

### 5.1 产品包：根据产品资源组织版本系列

产品包不强制一个版本系列对应一个 Package。

是否将多个系列放在同一个 Package，重点考虑：

- 产品构建定义是否能够合理共用。
- 产品内置扩展 Recipe 的集合是否一致。
- Profile、入口模板和其他包内辅助资源是否能够共用。
- 是否存在明显不同的源码来源或资源维护边界。

对于只存在构建参数、configure 参数或少量版本分支差异的情况，优先留在同一个 Package，通过 Recipe 描述版本差异。

对于产品内置扩展集合存在明显差异，需要不同的 Recipe 清单和辅助资源时，可以拆成不同的产品 Package。

不要为了减少文件数量，把实际上不同的产品资源强行放进同一个 Package；也不要因为版本系列名称不同，就机械地创建多个 Package。

### 5.2 PHP 产品包

PHP 是需要重点考虑内置扩展差异的产品。

不同 PHP 版本系列可能具有不同的内置扩展集合、扩展构建方式和产品源码组织。

因此 PHP 可以按照内置扩展资源的实际情况划分产品包。

例如，假设 PHP 8.4 和 8.5 的内置扩展资源集合一致：

```text
packages/
└── product/
    └── php-8.4-8.5/
        ├── package.toml
        ├── php.star
        ├── source.toml
        ├── _profile.star
        ├── entry.sh
        │
        └── ext/
            ├── ext-openssl.star
            ├── ext-curl.star
            └── ext-ffi.star
```

`package.toml`：

```toml
schema = 1

kind = "product"
name = "php"

series = ["8.4", "8.5"]
id = "php-8.4-8.5"

extendable = true

recipe = "php.star"

[components.openssl]
recipe = "ext/ext-openssl.star"

[components.curl]
recipe = "ext/ext-curl.star"

[components.ffi]
recipe = "ext/ext-ffi.star"
```

这个 Package 同时负责 PHP 8.4 和 PHP 8.5。

PHP 8.4.1、8.4.2、8.5.1、8.5.2 等具体源码版本由 Source 管理。

如果 PHP 8.6 的内置扩展集合或包内资源组织与前两个系列存在明显差异，则可以独立成为另一个 Package：

```text
packages/
└── product/
    └── php-8.6/
        ├── package.toml
        ├── php.star
        ├── source.toml
        ├── _profile.star
        ├── entry.sh
        └── ext/
            └── ...
```

这里需要注意：

- PHP 8.4 和 8.5 可以属于同一个 Package。
- PHP 8.6 可以拥有自己的 Package。
- 每个 Package 都有自己的源码版本数据。
- 内置扩展 Recipe 跟随所在产品包的版本系列。
- 不同 Package 不需要强制拥有相同的内置扩展清单。

以上仅用于说明资源组织原则，不提前锁定 PHP 各版本最终的扩展清单。

### 5.3 Nginx 产品包

Nginx 当前支持的 1.29、1.30、1.31 可以放在同一个产品 Package。

```text
packages/
└── product/
    └── nginx/
        ├── package.toml
        ├── nginx.star
        ├── source.toml
        ├── _profile.star
        └── entry.sh
```

`package.toml`：

```toml
schema = 1

kind = "product"
name = "nginx"

series = ["1.29", "1.30", "1.31"]
id = "nginx"

extendable = true

recipe = "nginx.star"
```

Nginx 的不同版本系列在同一个 Recipe 中管理。

如果某个系列存在构建参数或构建过程差异，继续使用现有 Starlark 版本声明方式处理。

只有当后续版本出现真正独立的资源组织边界时，才考虑进一步拆包。

不为了版本系列的独立性而提前创建多个相同的产品包。

### 5.4 依赖包：按软件身份组织

依赖库一般按照软件自身身份拆分。

例如：

```text
packages/
└── dep/
    ├── openssl/
    │   ├── package.toml
    │   ├── openssl.star
    │   └── source.toml
    │
    ├── pcre2/
    │   ├── package.toml
    │   ├── pcre2.star
    │   └── source.toml
    │
    └── libcurl/
        ├── package.toml
        ├── libcurl.star
        └── source.toml
```

OpenSSL 一个 Package 可以管理：

- 3.0
- 3.5
- 4.0

不同版本系列的构建差异在 OpenSSL Recipe 中声明，源码版本在 Source 中管理。

OpenSSL 不属于 Nginx，也不属于 PHP，可以被多个产品共同依赖。

### 5.5 组件包：按组件身份组织

外部组件按照所属宿主产品和组件身份组织。

例如：

```text
packages/
└── components/
    └── php/
        ├── redis/
        │   ├── package.toml
        │   ├── redis.star
        │   └── source.toml
        │
        └── swoole/
            ├── package.toml
            ├── swoole.star
            └── source.toml
```

同一个组件 Package 可以支持自己的多个版本系列，并通过 `package.toml` 的 `[compat]` 声明每条版本线兼容哪些宿主产品系列。

例如 Swoole 可以在同一个 Package 中管理 5.x、6.x。

新增 Swoole 版本时，不需要创建新的 Package。

### 5.6 工具包

工具包按照独立工具身份组织。

一个工具 Package 可以包含多个版本，但不因为产品使用了不同版本的工具，就为每个产品复制一份工具包。

工具的具体构建和版本关系仍由各自 Recipe、Source 管理。

## 6. 产品与外部扩展的关系

这是 Package 体系中需要明确的一项关系。

产品本体和外部扩展属于不同的 Package，但它们不是普通的依赖关系。

借鉴 Spack 的 Extension 设计：

- 宿主产品声明自己是否允许扩展。
- 外部扩展包主动声明自己扩展哪个产品。
- 扩展包自己负责源码、版本及构建规则。
- 扩展与产品的版本兼容关系由扩展 Recipe 声明。

Spack 对应的概念是宿主包的 `extendable = True` 和扩展包的 `extends("python")`。

phprt 借鉴这种关系表达，但不照搬 Spack 的安装目录、View 和运行环境集成行为。

### 6.1 宿主产品声明

PHP：

```toml
schema = 1

kind = "product"
name = "php"

series = ["8.4", "8.5"]
id = "php-8.4-8.5"

extendable = true

recipe = "php.star"

[components.openssl]
recipe = "ext/ext-openssl.star"

[components.curl]
recipe = "ext/ext-curl.star"
```

`extendable = true` 表示 PHP 可以接受独立组件 Package 的扩展。

产品不需要维护所有外部扩展的清单。

### 6.2 外部扩展主动声明

Swoole：

```toml
schema = 1

kind = "component"
name = "swoole"
product = "php"

recipe = "swoole.star"

# [compat] 必填；各版本线的宿主兼容范围见 6.3
[compat]
```

这里的 `product = "php"` 明确表达：

**Swoole 是 PHP 的扩展，而不是 PHP 的普通构建依赖。**

Swoole 自己管理：

- Swoole 源码和版本。
- Swoole 构建规则。
- 自身依赖。
- 构建参数及功能选择。

### 6.3 扩展兼容矩阵放在 package.toml

需要区别两个维度：

1. Swoole 自身支持哪些版本线。
2. 每条 Swoole 版本线支持哪些 PHP 系列。

`package.toml` 是扫描阶段读取的索引，不读取 Star。兼容矩阵在 `package.toml` 中按组件自身版本线声明：

```toml
schema = 1
kind = "component"
name = "swoole"
product = "php"

recipe = "swoole.star"

[compat."4.8"]
series = ["7.4", "8.0", "8.1", "8.2"]
platform = 'cfg(not(windows))'

[compat."4.8".deps]
openssl = ["1.1.1"]

[compat."5.1"]
series = ["8.0", "8.1", "8.2", "8.3"]
platform = 'cfg(not(windows))'

[compat."5.1".deps]
openssl = ["1.1.1", "3.0", "3.5"]

[compat."6.0"]
series = ["8.1", "8.2", "8.3", "8.4"]
platform = 'cfg(not(windows))'

[compat."6.0".deps]
openssl = ["1.1.1", "3.0", "3.5"]

[compat."6.2"]
series = ["8.4", "8.5"]
platform = 'cfg(not(windows))'

[compat."6.2".deps]
openssl = ["1.1.1", "3.0", "3.5", "4.0"]

[compat."6.3"]
series = ["8.2", "8.3", "8.4", "8.5"]

[compat."6.3".deps]
openssl = ["1.1.1", "3.0", "3.5", "4.0"]
```

含义：

- `compat` 的 key 是组件自己的版本线，必须与 `source.toml` 的版本线集合一致。
- `series` 是这条版本线支持的宿主产品系列；宿主逻辑产品名由 `product` 固定，不在每个格子里重复。
- `platform` 可选，是这条版本线的平台限制。
- `deps` 可选，是这条版本线对依赖槽允许的版本线。
- 兼容矩阵按自身版本线列出；反向的“某 PHP 系列有哪些可用 Swoole 线”由索引在内存中展开，不在文件中另写一份。

矩阵只声明允许的组合，不声明默认值；默认线仍写在 bundle。暂时没有任何 Swoole 版本线支持 PHP 8.6 时，PHP 8.6 没有 Swoole 候选，bundle 不能列出 Swoole，显式选择也必须报错。

Recipe 的 Star 中不再写 `LINES` 一类兼容声明，只保留选定版本线后的构建规则。

### 6.4 扩展关系不等于普通依赖

需要明确：

```text
swoole extends php
```

与：

```text
swoole depends_on openssl
```

具有不同的含义。

前者表达宿主扩展关系。

后者表达构建或运行依赖关系。

不能用普通依赖替代扩展关系，也不能因为声明了扩展关系，就认为它自动拥有所有构建依赖。

扩展最终如何安装和集成，仍然由现有 Recipe 的构建及产品集成规则决定。

### 6.5 Nginx 第三方模块

Nginx 的第三方模块也可以独立成为 Component Package。

例如：

```toml
schema = 1

kind = "component"
name = "lua-nginx-module"
product = "nginx"

recipe = "lua-nginx-module.star"

# [compat] 必填；兼容范围按组件版本线声明
[compat]
```

这里的 `product = "nginx"` 表达它属于 Nginx 的外部组件。

但是它与 PHP 运行时扩展的集成方式不同。

Nginx 模块可能通过：

- `--add-module`
- `--add-dynamic-module`

等方式参与 Nginx 构建。

具体采用静态集成还是动态模块，由组件 Recipe 和产品构建配置负责。

`product` 字段不负责决定这些构建细节。

## 7. 产品内置扩展与外部扩展

需要明确区分两种不同的扩展。

### 7.1 产品内置扩展

产品源码本身提供的扩展，属于产品 Package。

例如：

```text
php/
    package.toml
    php.star
    source.toml

    ext/
        ext-openssl.star
        ext-curl.star
        ext-ffi.star
```

这些扩展：

- 不需要独立的 Package。
- 不需要独立的 Source。
- 不拥有独立的软件补丁版本体系。
- 跟随产品包的版本系列。
- 可以拥有自己的 Component Recipe，也可以没有独立 Recipe，只作为产品集成组件登记。
- 可以在产品包内使用产品源码树进行构建。
- 全部内置扩展都登记在产品包的 `[components]` 中，与是否拥有独立 Recipe 无关；无独立 Recipe 的扩展由产品主 Recipe 的 configure/build 过程构建，不是未登记或未构建的资源。

PHP 不同系列的内置扩展集合可能不同，因此可以通过不同产品 Package 表达不同的内置资源集合。

### 7.2 外部扩展

外部上游项目提供的扩展应独立成为 Component Package。

例如：

```text
components/php/
    redis/
        package.toml
        redis.star
        source.toml

    swoole/
        package.toml
        swoole.star
        source.toml
```

这些扩展：

- 有自己的软件身份。
- 有自己的源码来源。
- 有自己的版本体系。
- 有自己的构建定义。
- 通过 `product` 声明扩展哪个逻辑产品。
- 可以被多个产品版本系列使用，只要兼容关系允许。
- 不再通过 `ctx["is_bundled"]` 与内置扩展共用同一个双角色 Recipe。

不能因为最终集成到 PHP，就将外部扩展的源码、版本和 Recipe 放回 PHP 产品包。

### 7.3 内置扩展的索引声明

内置扩展没有自己的版本线，版本跟随产品包。依赖线约束同样属于索引信息，写在产品包的 `package.toml` 中，不写在 Star 中。

原 `PRODUCT_LINES`（默认约束同名依赖）和 `PRODUCT_DEP_LINES`（约束指定依赖槽）统一为 `deps`：按产品系列和依赖槽列出允许的版本线。

示例（PHP 8.4 / 8.5 共用一个产品包）：

```toml
schema = 1
kind = "product"
name = "php"
series = ["8.4", "8.5"]
id = "php-8.4-8.5"
extendable = true

recipe = "php.star"

[components.openssl]
recipe = "ext/ext-openssl.star"

[components.openssl.deps."8.4"]
openssl = ["1.1.1", "3.0", "3.5"]

[components.openssl.deps."8.5"]
openssl = ["1.1.1", "3.0", "3.5", "4.0"]

[components.gd]
recipe = "ext/ext-gd.star"

[components.gd.deps."8.5"]
libpng = ["1.6"]
jpeg = ["3.1"]

# 没有独立 Component Recipe 的产品集成组件，仍必须登记
[components.bcmath]
```

规则：

- `[components]` 登记产品包的全部内置组件，包括没有独立 Component Recipe 的组件；`recipe` 可选，省略表示由产品主 Recipe 统一配置和构建。最小登记条目 `[components.ffi]` 合法。
- 产品包中声明的内置组件作用于该包 `series` 的全部系列；如果某个扩展只在部分系列存在，应拆成不同产品包。
- 内置组件的逻辑身份是 `(product, component)`，例如 `(php, openssl)`，不随产品包 `id` 或系列变化。产品包 `id` 与系列只表示该产品包在哪些系列中登记了这个逻辑组件。
- 同一个逻辑组件可以由多个 Product Package 定义分别登记；它们仍是同一个逻辑组件，不是多个组件身份。
- 某一系列没有写 `deps`，表示没有额外依赖线约束；写了某个依赖槽就按列出的版本线严格约束。`deps` 的系列约束只描述组件在特定产品系列中的依赖线，不参与组件身份计算；对有独立 Recipe 和无独立 Recipe 的内置组件都适用。
- 内置组件没有自己的 `source.toml` 版本线，使用产品版本，跟随产品包的 `source.toml`；其 `self` 继承产品当前选中的源码记录。
- `[components]` 只登记组件身份、归属和独立 Recipe 入口，不声明默认启用、默认关闭、支持的 `modes` 或其他构建参数；这些属于 Recipe 的 domain、feature 和 Bundle 默认值。
- `BUILTIN_DISABLE` 等 configure 关闭参数属于构建行为，继续留在产品 Recipe；`bundled_disable` 的 key 应是 `[components]` 中已登记组件的子集，在 Recipe 加载后校验。
- Star 只描述构建、feature、`needs`、`requires` 和 configure，不再声明 `PRODUCT_LINES` / `PRODUCT_DEP_LINES` / `BUILTIN_EXTS`。
- 包的 Recipe 清单由主 `recipe` 路径和登记了 `recipe` 的内置组件路径共同构成；未登记的 `.star` 文件不能被加载，没有独立 Recipe 的组件不需要创建空 Recipe。

## 8. Package 的身份和作用域

不同类型的 Package 具有不同的逻辑身份规则。

| 类型 | 逻辑身份 | Package 定义标识 | 版本组织 |
|---|---|---|---|
| Product | `name`（逻辑产品名，允许多个 Product Package 定义） | 全局唯一 `id` | 一个或多个系列 |
| Component | `(product, name)` | 全局唯一 `id` | 一个或多个自身版本系列 |
| Dep | `name` | 全局唯一 `id` | 一个或多个版本系列 |
| Tool | `name` | 全局唯一 `id` | 一个或多个版本系列 |

`id` 无论类型如何，在整个 Repository 内始终全局唯一。`id` 不能由目录名、文件名或 `name` 推导，也不表达产品变体、系列或构建能力。

### 8.1 产品包身份

一个逻辑产品可以有多个 Product Package 定义，由产品包的 `id` 区分。`id` 是某一份 Package 定义的标识，不是产品能力或变体；`name` 是逻辑产品名，可以在多个产品包定义间重复。

例如：

```text
PHP Package A:
    name = "php"
    series = ["8.4", "8.5"]
    id = "php-8.4-8.5"

PHP Package B:
    name = "php"
    series = ["8.6"]
    id = "php"

PHP Package C:
    name = "php"
    series = ["8.6"]
    id = "php-frankenphp"
```

规则：

- 每个 Product Package 定义的 `id` 必须全局唯一；同一个 `id` 不能在不同系列的两个产品包中重复使用。
- 同一逻辑产品 `name` 允许存在多个 Product Package 定义；不同定义覆盖相同系列也不构成冲突，只要 `id` 不同。
- Bundle 的 `package` 字段引用具体 Product Package 的 `id`，`product` 字段引用逻辑产品名 `name`；缺少 `package` 时不能根据 `product` 隐式选择某个产品包定义，找不到匹配定义直接报错。
- 产品包只声明自己支持的能力，例如 FrankenPHP 方向需要的 SAPI、线程模型和组件；Recipe 因此不需要写标准包中的全部分支。产品包能力由 Recipe、索引和领域声明决定，不由 `id` 字段或名称前缀自动推导。

目录名称变化不能改变产品版本的逻辑身份。

### 8.2 内置组件身份

产品包内登记的内置组件，其逻辑身份是：

```text
(product, component)
```

例如：

```text
(php, openssl)
```

`product` 是逻辑产品名，`component` 是 `[components]` 的表 key。这个身份不包含 Product Package 的 `id` 和产品系列，也不包含 `deps` 中的系列约束。

例如，标准 PHP 产品包与 FrankenPHP 方向的 PHP 产品包都登记 `openssl` 时，它们登记的是同一个逻辑组件 `(php, openssl)`，只是登记归属不同：

```text
Product Package A（id = php-8.4-8.5，series = 8.4/8.5）登记 openssl
    -> 表示 A 在 8.4、8.5 中包含 (php, openssl)

Product Package C（id = php-frankenphp，series = 8.6）登记 openssl
    -> 表示 C 在 8.6 中包含 (php, openssl)
```

规则：

- 逻辑身份 `(product, component)` 不随 Product Package 定义或系列变化。
- 登记归属由 Product Package 的 `id` 和 `series` 表示，说明该产品包在哪些系列中包含该组件。
- 同一个逻辑组件可以由多个 Product Package 定义分别登记，这不是组件身份冲突。
- 无论组件有没有独立 Component Recipe，只要登记在 `[components]` 中，就拥有对应的逻辑身份和登记归属。
- `deps` 中按系列列出的依赖线约束不参与组件身份计算。

### 8.3 外部组件身份

外部组件包按：

```text
(product, component name)
```

确定逻辑身份。例如：

```text
(php, swoole)
(php, redis)
(nginx, lua-nginx-module)
```

Product Package 换成不同的 `id`，不会改变 `(php, swoole)` 这个逻辑组件身份。具体某个外部组件能否用于某个产品包的某个系列，先由 `package.toml` 的 `[compat]` 声明；具体构建能力是否成立再由 Recipe 的构建条件校验。

同一个宿主逻辑产品下的同名外部组件不能出现多个 Package 定义。

### 8.4 依赖和工具身份

依赖包逻辑身份：

```text
(dep, name)
```

工具包逻辑身份：

```text
(tool, name)
```

两类 Package 当前都保持逻辑名称唯一，不引入同名多定义选择机制。不同版本系列仍然由同一个 Package 管理，除非后续实际资源边界要求另行定义拆分规则。

## 9. 内置扩展和外部扩展的冲突规则

产品包内置登记和外部组件包可能出现相同逻辑组件名称。

必须明确唯一来源。

例如，某个 PHP 产品包已经在某个系列登记内置 `openssl`，不能再由外部 PHP 扩展包在相同产品包和系列的组合中提供另一个相同逻辑身份的 `openssl` 目标。

规则：

- 内置组件与外部组件的逻辑身份都按 `(product, component)` 表示，不因 Product Package 的 `id` 或产品系列变化。
- 内置组件是否属于某产品包，以 `[components]` 的完整登记为准，不依赖组件是否有独立 Recipe。
- 同一个逻辑组件可以由多个 Product Package 定义分别登记，表示不同产品包在各自系列中包含它；这不是两个组件来源的冲突。
- 在选定具体 Product Package 和系列后，同一 `(product, component)` 不能同时由产品包内置登记和外部组件包提供两个来源。
- 外部组件可以通过兼容范围排除已由某个产品包内置实现的系列或产品包；具体兼容范围和产品包维度的约束由后续兼容规则定。
- 因为 `[components]` 在扫描阶段可读，内置登记与外部组件的同名冲突不依赖执行 Star 即可发现。
- 如果出现多个候选，直接报错。
- 如果没有候选，明确报出缺少的扩展提供者。
- Bundle 的默认组件选择和显式组件选择都不能静默解决身份冲突。

不建立隐式优先级，不让目录扫描顺序决定最终使用哪个扩展。

## 10. 公共配置和包内资源

Repository 包含 `packages/` 和 `bundles/` 两类资源；跨包共享配置不属于具体 Package。例如：

```text
repository/
    packages/
        defs.star
        images.toml
        toolchain.toml
        ...
    bundles/
        platform/
        product/
```

其职责：

| 资源 | 职责 |
|---|---|
| packages/defs.star | 公共 Starlark 构造函数 |
| packages/images.toml | 构建环境镜像 |
| packages/toolchain.toml | 工具链共享配置 |
| bundles/platform/ | Platform Bundle，平台环境默认配置 |
| bundles/product/ | Product Bundle，产品场景的入口和默认配置 |

包内资源：

```text
_profile.star
entry.sh
ext/
其他构建辅助文件
```

归各自 Package 所有。

包内所有相对路径以 Package 根目录为基准。

不从父目录推导共享文件，不通过相对路径引用其他 Package 的私有资源。

公共配置也不反向引用某个包的私有实现。

## 11. Bundle 与 Package 的关系

Bundle 是默认配置和入口，不拥有产品、扩展和依赖的构建定义。Package 声明能力范围，Bundle 选择或关联一个 Package 能力并给出一套默认配置；Package 不包含、不知道也不反向依赖 Bundle。

Bundle 只通过逻辑身份关联 Package，不引用物理目录路径。产品、组件、依赖和工具都按逻辑名解析；内置扩展和外部扩展之间的选择遵循前面的唯一身份规则。

### 11.1 两类 Bundle

| 类型 | 作用 | 是否关联产品 Package |
|---|---|---|
| Platform Bundle | 平台环境默认：toolchain/linker、跨产品共享依赖默认线、dep features、平台 target 默认 | 否 |
| Product Bundle | 产品场景默认：SAPI、线程模型、默认组件、组件 preset、产品依赖线、产品 feature 等 | 是，通过 `package` 关联具体产品 Package 的 `id` |

Repository 中 `packages/` 和 `bundles/` 并列；Bundle 文件平铺在对应目录下：

```text
bundles/
├── platform/
│   ├── fedora43.toml
│   └── debian13.toml
└── product/
    └── php/
        ├── php-8.6.toml
        ├── php-8.6-zts-fpm.toml
        ├── php-8.6-frankenphp.toml
        └── php-8.5.toml
```

### 11.2 Bundle 内容声明

Platform Bundle 示例：

```toml
# bundles/platform/fedora43.toml
name = "fedora43"
default = true

# toolchain / deps / dep_features / target 默认等
```

Product Bundle 示例：

```toml
# bundles/product/php/php-8.6.toml
product = "php"
series = "8.6"
package = "php"
name = "default"
default = true

# sapi / thread_safety / default_components / deps 等
```

```toml
# bundles/product/php/php-8.6-frankenphp.toml
product = "php"
series = "8.6"
package = "php-frankenphp"
name = "frankenphp"
default = false

# 只写 FrankenPHP 方向的默认组合
```

规则：

- 文件名只用于人阅读，Bundle 的身份由文件内容声明。
- Product Bundle 必须声明 `product`、`series`、`package`、`name`；`package` 引用具体 Product Package 的 `id`，`product` 引用逻辑产品名 `name`，两者语义不能混用。Platform Bundle 声明 `name`，不声明产品或产品包。
- `package` 必须在已加载的 Package 索引中找到对应的 Product Package 定义：类型为 `product`，`id` 等于 `package`，`name` 等于 `product`，且 `series` 包含 Bundle 的 `series`。引用非产品类型 Package、只匹配 `product` 但缺少或找不到 `package` 时直接报错；不能根据 `product` 隐式选择某个产品包定义。
- `name` 是方案名，供以后 CLI 显式选择；当前不设计 CLI 参数。
- `default = true` 是默认方案标记；省略或 `false` 表示非默认。
- 同一 `(product, series)` 的多个 `default = true` 不判断冲突，按 §11.3 的排序规则取第一个；其他同系列 Bundle 是非默认入口。
- 产品构建形态（SAPI、线程模型、静态/共享等）由所选产品包、Bundle 默认值和用户参数组合产生，不写入产品包身份，也不由 Bundle 的 `name` 代替。

### 11.3 默认 Bundle 的查找和选择

遍历顺序固定为：**按相对路径字典序排序后遍历**，不依赖文件系统 `readdir` 顺序。

Platform：

1. 遍历 `bundles/platform/`，逐个读取 Bundle 声明。
2. 遇到第一个 `default = true` 的 Platform Bundle，选中并停止平台方案遍历。
3. 多个 `default = true` 时不判断冲突，按排序后的第一个选中，后面的不再加载。
4. 找不到任何 `default = true`：平台默认层为空，只使用 Product Bundle 和用户显式配置。

Product：

1. 按 `(product, series)` 作用域分别查找；遍历 `bundles/product/` 下全部 Bundle 声明（目录层级只用于维护者组织，不参与匹配），逐个读取声明。
2. 按声明中的 `product` 和 `series` 过滤当前目标，再找其中第一个 `default = true` 的 Bundle。
3. 命中后停止该 `(product, series)` 作用域的遍历；非默认文件跳过，不加载、不合并。
4. 同系列多个 default 时不判断冲突，按相对路径字典序的第一个选中；路径排序仅作为并列 default 的确定性 tie-break，不表达 Bundle 语义。
5. 停止只针对当前 `(product, series)`，不影响同一产品的其他系列默认查找。
6. 当前系列找不到 default：默认安装无法确定方案，报错。

非默认 Bundle 当前只作为备选入口存在，不自动参与合并和校验；以后 CLI 支持显式选择时再按 `(product, series, name)` 或平台方案名选中。

### 11.4 叠加顺序

Platform Bundle、Product Bundle 和用户显式配置叠加时，优先级为：

```text
用户显式配置 > Product Bundle > Platform Bundle
```

- 同一张表按键合并；标量、列表按现有 Bundle 规则覆盖，不做隐式拼接。
- 平台 Bundle 中的依赖默认线只在所选产品 Package 的依赖图需要该槽时生效；Package 不支持的版本线、组件、SAPI、线程模型或 Feature 不能被 Bundle 强行打开。
- Package 级兼容矩阵和依赖线约束在 Resolver 阶段检查；`domain`、`modes`、feature 的 `requires` 等 Recipe 构建条件在声明校验、Feature 求解或行为求值阶段校验。
- 最终配置违反 Package 级约束或 Recipe 构建条件时都直接报错，并指出来自哪个 Bundle 或用户参数，以及是哪一层约束不接受该组合。

### 11.5 Bundle 与产品 Package 能力边界

- 通用产品包能力范围可以很大，支持多种 SAPI、线程模型、组件和依赖组合；对应可以按场景提供多个 Product Bundle 入口。
- 定制产品包可以只为特定目标实现少量路径，例如 `id = "php-frankenphp"` 的产品包；它的 Recipe 不需要写通用包中的全部分支，通常一个入口即可。
- 同一个产品包也可以被不同 Bundle 配置成不同的产品形态，例如 NTS 默认包和 ZTS fpm 方案；产品形态是组合结果，不是包内固定字段。
- Bundle 是默认配置和入口，不需要穷举或覆盖 Package 的所有组合；用户显式覆盖的配置仍由 Package/Recipe 能力检查。
- 新增、删除或重命名 Bundle 不改变 Package 身份和构建规则；一个 Package 可以被多个 Bundle 作为默认入口，一个 Bundle 只关联一个产品 Package 的 `id`。

## 12. 第一阶段：Nginx 与开发批次

第一阶段以 Nginx 完整迁移为最终目标：Nginx 1.29、1.30、1.31 及其完整依赖闭包全部通过 `packages/` 中的 Package 和 `bundles/` 中的 Bundle 完成加载、规划、构建、安装和组件增删。PHP、GreatSQL 不纳入第一阶段。

开发批次按现有代码的模块边界和数据流划分，不按方案章节机械切割。

### 12.1 第一阶段包组织范围

建议组织：

```text
packages/
│
├── product/
│   └── nginx/
│       ├── package.toml
│       ├── nginx.star
│       ├── source.toml
│       ├── _profile.star
│       └── entry.sh
│
├── components/
│   └── nginx/
│       ├── lua-nginx-module/
│       │   ├── package.toml
│       │   ├── lua-nginx-module.star
│       │   └── source.toml
│       │
│       └── ngx-brotli/
│           ├── package.toml
│           ├── ngx-brotli.star
│           └── source.toml
│
├── dep/
│   ├── openssl/
│   ├── pcre2/
│   ├── zlib/
│   ├── zlib-ng-compat/
│   ├── libxcrypt/
│   ├── luajit/
│   ├── brotli/
│   ├── lua-resty-core/
│   └── lua-resty-lrucache/
│
└── tools/
    ├── perl/
    └── patchelf/

bundles/
├── platform/...
└── product/nginx/...
```

Nginx 产品包统一管理：

- 1.29
- 1.30
- 1.31

第三方模块独立成为 Component Package。

Nginx 自带模块继续留在产品 Recipe，不全部拆成独立 Package。是否把其中的模块登记为 `[components]`，按它是否参与组件身份、外部模块冲突和 Bundle 选择判断；不把源码中存在的所有模块机械登记为组件。

LuaJIT 等基础库独立成为 Dep Package。

Lua 模块、lua-resty-core、lua-resty-lrucache 等资源按其实际独立源码和构建角色分别成为 Package，不因为共同参与 Lua 功能就混为一个包。

Nginx 闭包中实际引用到的 Tool Package（如 perl、patchelf）同步迁入 Package；`make`、`ar`、`ranlib`、`sh` 等宿主命令需求继续以工具需求存放。

不为了验证分包体系而同时引入大量新的 Nginx 功能。

### 12.2 开发批次划分

#### 批次 1：Package / Source / Bundle 索引与 Nginx 包接入

**目标**

让现有程序能够从 `packages/` 的 `package.toml`、`source.toml` 和 `bundles/` 识别并运行 Nginx 完整包集合，同时保持现有构建引擎和旧 `recipes/` 产品可用。

**工作范围**

- 实现 `package.toml`、`source.toml` 的解析、严格校验和扫描，建立 Package Index 与 Source Index；覆盖方案 4 已确认的 Package 身份、入口路径、`[components]`、`[provides]`、`[compat]` 和 Source 版本线/产物结构。实现时只补 Nginx 闭包所需的最小字段，不扩展方案外的语义。
- 实现新 Bundle 声明解析与默认选择：扫描 `bundles/platform/` 和 `bundles/product/`，按声明内容匹配 `product`、`series`、`package`、`name`、`default`，构造合并后的有效配置；`package` 引用 Product Package 的 `id`。复用现有 `Bundle`/`BundleLayers` 的消费方式，不再以旧三层目录格式作为新包路径。
- 将 Nginx 完整闭包迁入 `packages/` 新布局：Nginx Product Package（1.29/1.30/1.31 共用主 Recipe，读取已确定的 `product_series`）、`lua-nginx-module` 和 `ngx-brotli` 两个 External Component Package、`openssl`/`pcre2`/`zlib`/`zlib-ng-compat`/`libxcrypt`/`luajit`/`brotli`/`lua-resty-core`/`lua-resty-lrucache` 等 Dep Package，以及 Nginx 实际使用的 `perl`、`patchelf` 等 Tool Package。版本线、下载地址、SHA256 和上游段从旧 `catalog.toml` 说明迁入各自 `source.toml`，兼容/依赖线/提供关系从 Recipe 顶层常量迁入各自 `package.toml`。
- 调整目标加载路由：Product Package 在 Package Index 中存在的产品（当前即 Nginx）走新 Package/Source/Bundle 路径；未迁移产品继续走旧 `recipes/` 路径。新路径直接复用现有 `Recipe` 加载、`Target`、`bind::resolve`、`plan::resolve`、`render`、`flow`、`build` 流程，不新建第二套 Resolver 或 Builder。
- Nginx 主 Recipe 从三个系列文件合并为一个产品入口，按声明上下文中的 `product_series` 区分 1.29/1.30/1.31。本批 Recipe 内部仍使用现有 `Target` 构造函数和字段形状作为过渡，但入口、角色、包身份、源码版本/产物、版本线约束和提供关系的事实来源已经切换到 Package/Source Index；`Target` 中所需的身份/来源字段由 Rust 按索引校验或填充，旧 `LINES`/`PROVIDES`/`CATALOG` 顶层常量不再作为新包事实来源。批次 2 再把身份/来源字段从 Recipe 返回结构中移除。

**修改或接入的现有模块**

- 新增/集中 Package 与 Source 索引解析模块（如 `src/package.rs`），直接产出供现有流程消费的索引对象。
- `src/recipe.rs`：`load_meta`、`recipe_files`/入口分类、`RecipeMeta` 相关路径适配 Package Index；迁移包不再通过目录名决定角色和身份。
- `src/catalog.rs`：版本线/产物读取接入 Source Index；旧路径保留给未迁移产品。
- `src/bundle.rs`：接入新 Bundle 声明、查找、默认选择和有效配置合并。
- `src/bind.rs`：`resolve` 读取 Package Index 的 `[compat]`、`[components].deps`、`[provides]` 和 Product 依赖线约束，不再依赖新包的 Recipe 顶层兼容常量。
- `src/main.rs`：目标选择、仓库/包根目录定位、Nginx 走新路径、旧产品走旧路径；保持 CLI/state/lock 外部行为不变。
- `src/plan.rs`、`src/render.rs`、`src/flow/mod.rs`、`src/build.rs`：本批尽量不改逻辑，只接受新索引产出的数据。

**完成后具备的能力**

- `packages/` 中的 Nginx 闭包可被识别并选择，`package.toml`/`source.toml` 是这些包的唯一身份、入口、版本和兼容事实来源。
- Nginx 1.29/1.30/1.31 通过新 Bundle 默认选择运行现有流程，能够完成 `plan`/构建/安装路径（行为语义仍沿用现有 `Target` 实现）。
- Nginx 与旧 `recipes/` 之间没有同时加载的重复定义；PHP、GreatSQL 及未迁移产品继续走旧路径。

**本批明确不做**

- 不引入 `BuildDefinition`/`ResolvedTarget` 拆分和五角色字段权限重构（批次 2）。
- 不改 Feature/Need/requires 的新求解规则（批次 3）。
- 不改统一参数装配顺序、非默认 Bundle CLI、PHP/GreatSQL 迁移。

**依赖**

- 无前置批次。

---

#### 批次 2：统一 BuildDefinition 声明模型与 Recipe 单次加载

**目标**

将 Recipe 从当前的 `Target` 大结构体（混合身份、源码、声明、选择和注入字段）演进为完整不可变的 `BuildDefinition` + Rust 管理的 `ResolvedTarget`；Recipe 每个目标只求值一次，使用声明阶段 ctx，按五种角色校验字段权限。Nginx 的 Recipe 在本批迁移到新声明形式。

**工作范围**

- 在 `src/recipe.rs` 中拆出/演进当前 `Target`：`BuildDefinition` 保存能力、需求、行为模板、描述/审计；身份、源码、用户选择、解析结果和最终执行字段移出。`ResolvedTarget` 由 Rust 组合并持有；现有 `plan`/`render`/`flow`/`build` 通过不可变解析视图继续工作，不改变本批之外的行为语义。
- 移除迁移包的元数据阶段 Recipe 二次求值和 Product 空 ctx 合成调用：`load_meta`/`eval_meta` 仅服务旧路径；新 Package 入口按声明阶段加载一次，构造声明 ctx（仅角色、Package 身份、产品系列、自身版本线/源码记录、平台/host 等固定事实），禁止读取依赖绑定、最终 Feature 集合和最终构建路径。
- 按 Package Index 入口位置和 Package 类型确定五种 Recipe 角色（Product、Builtin Component、External Component、Dep、Tool），实现方案 4 的字段权限校验和顶层 `requires` 禁止规则；保留 `product()`、`component()`、`dep()`、`tool_target()` 类型化构造函数，`tool()` 继续作为构建期工具需求 API。
- Nginx 产品、外部组件、依赖和工具 Recipe 改为只声明构建能力、需求、行为模板和描述：不再返回 `kind`/`name`/`product`/`source`/`version`/`url`/`sha256` 等身份和源码字段；按声明 ctx 读取 `product_series`、自身版本线、host、角色；`profile` 作为行为声明保留。
- 调整 `src/main.rs` 的新路径加载顺序：Package/Source/Bundle 选择 → 声明加载 → Rust 校验 `BuildDefinition` → 进入现有解析/构建流程；同时保留旧 `recipes/` 路径的兼容加载。

**修改或接入的现有模块**

- `src/recipe.rs`：`Target` 拆分/演进为 `BuildDefinition`、`ResolvedTarget` 及解析视图；`eval_meta`/`load_meta`/`eval_target`/`load_targets`、`Target::validate`、`Registry::validate_refs`、`Selection`、`feature_available` 按新结构适配。
- `packages/defs.star` 及 Nginx Package 内 Star Recipe：更新声明接口与角色约束。
- `src/main.rs`：声明阶段加载与旧路径分流。
- `src/bind.rs`、`src/plan.rs`：读取 `ResolvedTarget` 视图，不改变解析策略。
- `src/render.rs`、`src/flow/mod.rs`、`src/build.rs`：最小适配新结构，保持现有 Nginx 可构建。

**完成后具备的能力**

- Nginx 所有目标 Recipe 按 Package Index 入口只加载/求值一次，产出完整 `BuildDefinition`；角色和字段权限校验生效。
- Recipe 不再声明或返回身份、源码字段，声明阶段不能访问依赖解析结果；现有 Nginx 构建路径在 `ResolvedTarget` 视图上继续工作。
- 五种角色的字段权限模型已接入实际 Recipe 加载流程，而不是只停留在类型层。

**本批明确不做**

- 不实现新的分阶段 Resolver、Feature `needs` 展开和 `requires.dep` 新规则（批次 3）。
- 不重写行为求值/Plan 的语义和安装流程（批次 4）。
- 不迁移 PHP 内置组件/外部组件；不新增方案外字段。

**依赖**

- 批次 1 完成。

---

#### 批次 3：分阶段 Resolver、Feature/Needs/Requires 与依赖来源

**目标**

用方案 4 的分阶段解析替换迁移包当前“先按元数据预绑定版本线、再加载完整 Recipe”的流程：基于 `BuildDefinition` 的顶层 `needs` 解析基础依赖，求解 Feature 可用性，再展开激活 Feature 的 `needs`；Recipe 不重复执行，不引入固定点求解器。Nginx 闭包的 Feature、依赖和来源规则接入该流程。

**工作范围**

- 在 `src/bind.rs`、`src/plan.rs`、`src/dep_source.rs` 中拆分解析阶段：
  1. 从已加载的 `BuildDefinition` 收集顶层基础 `needs`，结合 Package Index、Source Index、Bundle 和用户 pin/来源选择解析 provider、package、版本线、source；Dep 目标在自身版本线确定后按需加载其 Recipe（仍只一次），后继续展开其基础需求。
  2. 按基础依赖最终解析结果判断 Feature `requires`；`requires.dep` 检查最终 managed 绑定，不按候选能力判断；key 必须属于目标顶层 `needs`，禁止 Feature 用自己的 `needs` 引入依赖后再判断自身可用；显式选择不满足报错，Bundle 默认不满足提示并丢弃，且不重算基础依赖闭包。
  3. 对最终激活的 Feature 展开其 `needs`，解析新增槽并展开最终依赖闭包；原有 `Needs` 与 Package `deps` 约束继续叠加。
- 将 `Feature.needs` 扩展为与顶层一致的 `Need` 结构（`slot` + `sources` + 可选 `configure`）；实现 `Need.configure` 的缺省归一化、显式完整覆盖 `sources`、最终来源分支选择和多条 Need 的 `NeedContribution` 保留；接入 `dep_source.rs` 的来源能力交集与校验；具体参数最终排列暂不重构（批次 4/后续统一装配）。
- 统一 Feature 选择来源的不可用策略（Product/Component/Dep 的显式与默认路径），不再出现部分默认报错、部分默认丢弃的分裂实现；移除迁移包基于旧 `RecipeMeta` 的预绑定路径。
- Nginx 接入：Product 的 `xcrypt` feature（`needs` 引入 libxcrypt、`configure_options` 声明）、外部组件的 `needs`（lua-nginx-module 的 luajit/lua-resty-core/lua-resty-lrucache，ngx-brotli 的 brotli）、Product 的 `needs`（pcre2/openssl/zlib）及组件 `constraints` 依赖关系；确保 Nginx 不再依赖预绑定所有单线槽。
- 调整 `src/recipe.rs` 的 `Feature`/`Need` 类型、`Selection::parse`、`feature_available` 和 `src/bundle.rs` 的 preset/default 检查，使它们直接消费新的 BuildDefinition/ResolvedTarget 阶段结果。

**修改或接入的现有模块**

- `src/recipe.rs`：`Need`/`NeedSpec`/`Feature`/`Requires`、`Selection`、`feature_available`、声明校验。
- `src/bind.rs`：基础依赖解析、provides/compat/deps、Dep 按需加载、来源/版本线选择；替换旧的全槽预绑定。
- `src/plan.rs`：`resolve`、`children`、`eval_dep_features`、`with_dep_defaults`、`inputs` 接入分阶段解析和 Feature needs 展开。
- `src/dep_source.rs`：来源交集、Default/CLI 来源校验、`Need.configure` 分支贡献与 `NeedContribution` 保留。
- `src/bundle.rs`：bundle 默认 Feature/preset 的可用性策略统一。
- `src/main.rs`：去掉迁移包第一遍预绑定和换线重载 Recipe 的旧循环，改为阶段化解析与 `ResolvedTarget` 组装。
- Nginx Product/Component/Dep Recipe 与 Bundle：按新 Feature/Need 规则调整声明（保留已有功能与版本约束）。

**完成后具备的能力**

- Nginx 的依赖槽、provider、版本线、来源和 Feature 集合由分阶段 Resolver 从 BuildDefinition 与 Package/Source/Bundle 索引导出；顶层 needs 与 Feature needs 按新规则参与闭包，Feature 可用性规则统一。
- Nginx Recipe 不因依赖解析/Feature 求解重新执行；默认 Feature 丢弃不引发闭包振荡；`requires.dep` 不再存在自引用循环路径。
- `Need.configure` 按最终来源保留消费端贡献，为后续行为求值提供稳定输入。

**本批明确不做**

- 不重构 `render`/`flow`/`build` 的最终行为求值和 Plan 生成方式（批次 4）。
- 不实现统一参数装配顺序专题；不改 `[compat]` 外部组件与产品包 `id` 兼容维度等未确认语义。
- 不迁移 PHP/GreatSQL。

**依赖**

- 批次 2 完成。

---

#### 批次 4：基于 ResolvedTarget 的行为求值与 Plan / Build 接入

**目标**

完成方案 4 的行为求值落地：不再通过 `load_targets`、`apply_product_features` 等步骤修改 `Target` 来叠加用户/解析结果，而是由 Rust 基于 `ResolvedTarget` 对 `BuildDefinition` 中声明的行为进行选择、展开和求值，生成最终 `Plan` 并接入构建、安装、组件集成流程。Nginx 新旧路径在此批完成实际行为切换。

**工作范围**

- `src/render.rs`：`Ctx`、`expand`、`component_configure`、`product_configure_extra/flags/options`、`dep_configure` 改为读取 `ResolvedTarget` 的最终 Feature 集合、Need 来源分支、组件 mode、domain 选择、依赖前缀和输入；Feature `configure`/`disable` 选择逻辑统一，`NeedContribution` 按来源展开；保持现有已观察到的稳定参数顺序，不借本批重设统一装配顺序。
- `src/flow/mod.rs`、`src/build.rs`：Dep shared/static 能力按最终 `variant` 应用（`apply_build_type`/`apply_variant_build_dir`）、Flow 解释、`dep_build_commands`、`variant_requests`/`plan_dep_variant`、`node_ctx` 和构建计划全部走 `ResolvedTarget`；`constraints` 在最终 mode/variant 下校验；`rebuild`、`prepare`、组件 `env`/`modules`/`ini` 等行为按声明求值。
- `src/tools.rs`、`src/toolchain.rs`：构建期工具需求和 Tool BuildDefinition 解析接入 ResolvedTarget/Plan；宿主工具检查（如 perl feature checks）和构建工具（patchelf 等）在 Nginx 路径可用。
- `src/domain/*`、`src/sections.rs`：Product domain 声明、Bundle/用户最终选择、模式 flags/disable_flags、产物、配置项、安装后动作/verify/入口等按 `ResolvedTarget` 应用；Nginx `modules` 段和 `http_ssl`/`http_v2`/`http_stub_status` 继续工作。
- `src/actions.rs`、`src/marker.rs`、`src/build.rs` 安装/运行阶段：Product profile 的 `modes`（Nginx static/dynamic 模块集成）、`runtime.lib_dir`、`verify`、`env`、`entry`、组件产物收集（`modules/*.so`）、动态模块输出和安装后步骤从 ResolvedTarget 驱动；state/lock 记录保持与现有用户行为兼容。
- Nginx 行为接入：`initial install/plan` 中的基础 configure/`configure_options`（`--with-cc-opt`、`--with-ld-opt` 与 `xcrypt` 合并）、`libxcrypt` 默认 static 变体、`lua-nginx-module` 的 `dynamic` 约束（pcre2 variant 校验）、`ngx-brotli` 的 `prepare` 与 `LIBRARY_PATH`、`lua-nginx-module` 的 `LUAJIT_INC/LUAJIT_LIB`、外部组件 static/dynamic 模式与产物。
- 调整 `src/main.rs` 的安装/计划/更新/增删组件等入口，使 Nginx 完整走行为求值与 Plan 路径；旧 `recipes/` 产品仍走旧路径。

**修改或接入的现有模块**

- `src/render.rs`、`src/flow/mod.rs`、`src/build.rs`
- `src/tools.rs`、`src/toolchain.rs`
- `src/domain/nginx.rs`、`src/domain/mod.rs`、`src/sections.rs`
- `src/actions.rs`、`src/marker.rs`、`src/state.rs`（仅接入受影响字段，不改存储协议）
- `src/main.rs` 的 Nginx 执行路径
- Nginx Product/Component/Dep Recipe 与 Bundle：补齐行为声明接入所需字段

**完成后具备的能力**

- `phprt plan/install/graph/update/list` 等 Nginx 路径由 `ResolvedTarget` + BuildDefinition 行为求值驱动：Nginx 1.29/1.30/1.31 可构建并安装，外部组件 `lua-nginx-module`、`ngx-brotli` 可 static/dynamic 集成，`xcrypt` Feature、`libxcrypt` static 变体、依赖产物和模块产物正确进入 Plan 与安装结果。
- 行为求值不再修改 `BuildDefinition`/`Target` 声明数据；同一份 BuildDefinition 可被不同解析结果复用；Recipe 不执行第二次。

**本批明确不做**

- 不重设统一参数装配顺序（现有顺序接入，统一规则另行专题）。
- 不实现非默认 Platform/Product Bundle CLI 选择。
- 不迁移 PHP/GreatSQL，不引入 PHP 无独立 Recipe 内置组件的构建图实现。
- 不扩展 Source 在线升级/上游查询新行为。

**依赖**

- 批次 3 完成。

---

#### 批次 5：Nginx 完整迁移收口与旧路径隔离

**目标**

完成第一阶段收口：Nginx 的完整资源闭包在新 Package/Source/Bundle 体系内闭环运行，旧 `recipes/` 中的 Nginx 不再参与加载或解析；清理仅为 Nginx 过渡存在的适配分支，使后续 PHP 迁移可以直接复用同一套新流程。

**工作范围**

- 核对并补齐 Nginx 闭包全部资源：Product Package（1.29/1.30/1.31）、External Component Package（lua-nginx-module、ngx-brotli）、Dep Package（openssl、pcre2、zlib、zlib-ng-compat、libxcrypt、luajit、brotli、lua-resty-core、lua-resty-lrucache）、实际使用的 Tool Package（perl、patchelf 等）以及 Platform/Product Bundle；确保没有重复逻辑身份或同时存在的两套定义来源。
- `src/main.rs`、`src/recipe.rs`、`src/bundle.rs`、`src/bind.rs` 中清理只针对 Nginx 的过渡兼容分支：Nginx 目标不再走旧 `recipes/` 加载、旧目录扫描分类或旧元数据常量路径；未迁移产品（PHP、GreatSQL）继续走旧路径。
- 确保 Nginx 全命令路径切换完成：`list`、`graph`、`plan`、`install`、`update`、`add`/`remove` 外部组件、`audit` 及 Bundle 默认选择均使用新 Package/Source/Bundle + BuildDefinition/Resolver/Plan 流程；确认 `state`/`lock`/`scheme` 外部行为不回归。
- 整理 `packages/` 中 Nginx 闭包文件布局与索引登记，旧 `recipes/` 保留原样但不作为 Nginx 事实来源；补齐迁移过程中发现的最小必要声明（仅方案 4 已定义字段，不扩大设计）。
- 产出第一阶段的迁移边界说明：哪些共享旧模块仍被未迁移产品使用，下一阶段 PHP 可直接复用的入口、索引、Resolver、BuildDefinition 与行为求值接口。

**修改或接入的现有模块**

- `src/main.rs`、`src/recipe.rs`、`src/bundle.rs`、`src/bind.rs`（清理过渡分流和旧加载路径）
- `src/plan.rs`、`src/render.rs`、`src/build.rs`、`src/audit.rs`（确认 Nginx 全路径接入）
- `packages/`、`bundles/` 下的 Nginx 闭包与索引登记

**完成后具备的能力**

- Nginx 第一阶段迁移结束：Nginx 完整依赖闭包只从 `packages/`（`package.toml`/`source.toml`）和 `bundles/` 加载，所有 Nginx 命令可执行，构建/安装结果包含 Nginx 本体和实际启用的外部模块。
- 新流程与旧 `recipes/` 之间有清晰边界：Nginx 只走新路径，PHP/GreatSQL 不受影响且仍在旧路径，旧 `recipes/` 按方案保留。
- 新流程成为后续产品迁移的可用基础，而不是 Nginx 专用分支。

**本批明确不做**

- PHP、GreatSQL 迁移及 PHP 内置扩展/无 Recipe 内置组件实现。
- 非默认 Bundle CLI 选择、统一参数装配顺序专题、外部组件产品包 `id` 兼容维度、完整 Source 在线升级扩展等尚未定稿内容。

**依赖**

- 批次 4 完成。

### 12.3 批次依赖关系

```text
批次 1（索引与 Nginx 包接入）
    │
    ▼
批次 2（BuildDefinition 声明模型与单次加载）
    │
    ▼
批次 3（分阶段 Resolver、Feature/Need/Requires/来源）
    │
    ▼
批次 4（ResolvedTarget 行为求值与 Plan/Build 接入）
    │
    ▼
批次 5（Nginx 完整迁移收口与旧路径隔离）
```

每一批都直接接入现有 `main -> recipe/bundle/bind/plan -> render/flow/build` 数据流，不建立与现有流程并行的第二套框架；后续批次在前一批形成的实际路径上继续演进，不重新推翻前一批成果。

### 12.4 开发停止规则

每个批次完成后，Agent 停止当前批次，保留 Git 未提交修改，不自动提交、不进入下一批次；向用户报告：

- 本批实际修改的文件和接入的模块；
- 本批完成后实际具备的能力；
- 本批未完成或明确不做的内容；
- 下一批次目标；
- 若存在阻塞或需要用户判断的问题，说明原因和推荐方案。

遇到不影响当前批次的问题，不停止开发、不扩大讨论。遇到真实设计冲突时，结合现有代码给出明确推荐；只有无法合理判断时才询问用户。不需要为每批重新确认已经明确的设计。

### 12.5 第一阶段结束条件

满足以下条件即视为第一阶段结束，进入 PHP 阶段评估：

- Nginx 1.29、1.30、1.31 的 Product Package、External Component Package、Dep Package（含 provider `zlib-ng-compat`）、实际使用的 Tool Package 和相关 Bundle 全部位于 `packages/`/`bundles/` 新体系，且 Nginx 闭包内没有仍依赖旧 `recipes/` 的资源。
- Nginx 的 Recipe 按 Package Index 入口单次加载为完整 BuildDefinition；分阶段 Resolver、Feature/Need/Requires、依赖来源、ResolvedTarget 行为求值和 Plan 均在 Nginx 路径实际使用。
- Nginx 的产品构建、依赖构建、外部组件 static/dynamic 集成、Feature（如 `xcrypt`）、组件约束、产物安装和运行时布局通过新流程完成；`install` 后的 Nginx 及其模块可实际运行。
- Nginx 的 `list`、`graph`、`plan`、`install`、`update`、`add`/`remove` 和 `audit` 路径只使用新体系；PHP、GreatSQL 与本阶段不迁移的产品仍保持旧路径可用，旧 `recipes/` 原样保留。
- 没有 Nginx 专用的临时框架或过渡分支留在新主流程中；后续 PHP 迁移可复用本阶段形成的 Package/Source/Bundle、BuildDefinition、Resolver、ResolvedTarget 和 Plan 实现。

## 13. 第二阶段：PHP

Nginx 完成实际分包实践后，再迁移 PHP。

PHP 重点验证：

- 不同 PHP 系列可以根据内置扩展资源划分不同产品 Package。
- PHP 8.4 和 8.5 在资源集合一致时可以共用一个 Package。
- PHP 8.6 等内置扩展集合不同的系列可以独立成为 Package。
- 同一 PHP 系列可以有多个产品 Package，以不同 `id` 区分，例如标准 PHP 和只为 FrankenPHP 集成的 PHP；Bundle 通过 `package` 字段关联产品包 `id`。
- PHP 产品包 `[components]` 登记全部内置扩展，包括没有独立 Component Recipe 的扩展；无独立 Recipe 的扩展仍作为产品资源索引，并由产品主 Recipe 统一配置。
- 内置扩展继承所属产品 Package 的系列作用域，`BUILTIN_EXTS` 迁入 `[components]`，`BUILTIN_DISABLE` 等 configure 参数留在 Recipe。
- 内置组件的逻辑身份是 `(product, component)`，不随产品包 `id` 或系列变化；多个 PHP 产品包定义可以登记同一个逻辑组件。
- Swoole、Redis 等外部扩展独立成为 Component Package。
- 外部扩展声明 `product = "php"`。
- 一个外部扩展可以管理多个自身版本系列。
- 外部扩展通过 `package.toml` 的 `[compat]` 按自身版本线声明支持多个 PHP 系列。
- 内置扩展和外部扩展出现同名身份时必须明确报错，即使内置扩展没有独立 Recipe 也不能绕过扫描期冲突检查。
- 内置组件 Recipe 和外部组件 Recipe 不再通过同一个 `is_bundled` 双角色 Recipe 共用。
- 多个 PHP 产品 Package 可以共享 OpenSSL、libcurl 等依赖 Package。
- Product Bundle 按 `(product, series)` 查找默认方案，并通过 `package` 找到对应产品包 `id`；非默认方案留待后续显式选择。

PHP 阶段是验证产品包内部多 Recipe 组织和外部扩展关系的重要阶段。

## 14. 其他产品和后续演化

GreatSQL 和其他未来产品按照同样的原则组织。

不要求所有产品采用相同的内部结构。

产品本体负责自己的产品构建定义。

第三方组件负责自己的上游源码和构建定义。

依赖库负责自己的源码、版本和构建规则。

扩展关系明确表达宿主产品。

不同产品的版本组织方式可以不同：

- PHP 可以因为内置扩展集合差异拆成多个产品包。
- Nginx 可以让多个版本系列共用产品包。
- Swoole 可以在一个组件包中管理多个版本系列。
- OpenSSL 可以在一个依赖包中管理多个版本系列。

不为了未来可能出现的特殊情况提前建立复杂抽象。

遇到实际资源边界变化时，再调整 Package 组织。

## 15. 旧 recipes 的处理

旧 `recipes/` 保留原样。

它不作为新 Package 的事实来源。

新 Package 只通过 `package.toml` 识别。

迁移以完整可运行的依赖闭包为单位：

- 不只迁移产品本体而保留依赖在旧目录。
- 不让新旧目录对同一个逻辑身份同时提供定义。
- 不建立新 Package 对旧 Recipe 私有文件的长期依赖。
- 可以按产品逐步迁移，但不能长期形成两套事实来源。

第一阶段 Nginx 完成后，尚未迁移的产品仍然处于旧体系，不参与新 Package 的资源解析。

## 16. 本方案的核心原则

1. **Package 是资源边界，不是软件补丁版本边界。**

   一个 Package 可以管理一个或多个版本系列。

2. **产品包的系列分组由资源组织决定。**

   不强制一个产品系列对应一个 Package，也不要求一个软件只能有一个 Package。

3. **Package、Source、Recipe 各司其职。**

   包身份、归属、兼容矩阵、依赖线约束和 `provides` 归 `package.toml` 索引，源码版本和下载规则归 `source.toml`，构建规则和构建级条件归 star。扫描阶段只读索引完成包级检查；Recipe 在声明阶段加载，产出完整 BuildDefinition，Feature 求解和行为求值再校验 `domain`、`modes`、feature `requires` 等构建条件，不把 Recipe 的所有条件搬进索引。

4. **产品包含内置组件，独立 Recipe 可选。**

   内置组件属于产品资源，继承产品的系列作用域，并在 `[components]` 中完整登记。只有需要独立构建定义时才写 Component Recipe；没有独立 Recipe 的组件仍被索引和识别，不强制创建空 Recipe。内置组件 Recipe 与外部组件 Recipe 原则上分开，不保留双角色 Recipe。

5. **外部扩展独立成为 Component Package。**

   扩展包通过 `product` 字段声明宿主逻辑产品，自身管理源码、版本和构建规则。

6. **扩展关系与普通依赖关系分离。**

   `product` 字段表达组件所属的宿主逻辑产品，依赖声明表达实际构建或运行依赖；`extends` 不作为 `package.toml` 字段。

7. **Package 兼容关系与 Recipe 构建条件分开。**

   外部组件兼容矩阵、内置组件依赖线约束和 `provides` 在 `package.toml` 索引中声明；feature `requires`、`domain`、`modes` 等具体构建条件留在 Recipe。Star 不再维护全局兼容关系，索引和 Recipe 不重复描述同一约束。

8. **Source 按 Package 管理。**

   一个 Package 不混合多个独立源码来源。

9. **Package 定义标识和逻辑身份分开。**

   `id` 在整个 Repository 内全局唯一，用于标识某一份 Package 定义；Product 允许同一逻辑产品 `name` 存在多个定义，Component 逻辑身份 `(product, name)` 不依赖产品包 `id`，Dep 和 Tool 的逻辑名称唯一。Bundle 的默认选择按排序路径取第一个 `default`，不额外判断冲突。产品不声明 `variant`，静态/共享等变体只属于基础库和构建形态。

10. **目录和文件名不决定程序语义。**

    Package 身份由 `package.toml` 内容确定；Bundle 的产品、系列、产品包定义 `id`、方案名和默认标记也由文件内容声明；目录和文件名只负责组织和阅读。

11. **Bundle 是入口和默认配置。**

    Bundle 不定义 Package 能力，不拥有 Package；Platform Bundle 提供平台环境默认，Product Bundle 通过 `package` 关联产品 Package 的 `id`。Bundle 不需要穷举所有组合；通用或定制产品 Package 都可以通过对应入口使用。

12. **`ctx` 区分声明阶段与最终行为阶段，且只读。**

    `ctx` 是只读上下文。声明阶段只向 Recipe 提供目标自身已固定的身份、系列、自身版本线、角色、平台等事实，不提供依赖绑定、最终 Feature 集合、最终 variant 和构建路径；最终行为阶段由 Rust 基于 `ResolvedTarget` 对 BuildDefinition 的声明行为求值，不把最终结果回传给 Recipe，也不提供全量 Package Index 查询或重新发现候选的能力。`variant` 只属于基础库或构建形态，产品没有 `variant` 字段。

13. **Recipe 一次执行形成完整 BuildDefinition，解析与行为求值分离。**

    Recipe 角色由 Package Index 和 Recipe 入口位置确定；每个目标的 Recipe 只执行一次，返回完整不可变的 BuildDefinition（构建能力、需求、行为模板、描述/审计），身份、源码、用户选择和解析结果不属于 BuildDefinition。Resolver 消费 BuildDefinition 与 Package/Source 索引完成依赖解析，随后由 Rust 组合 Rust Core 管理的 ResolvedTarget，再按解析结果对声明行为求值生成 Plan。`needs` 只创建依赖需求，Package `deps` 只约束版本线；同槽多个 Need 合并依赖节点与保留各自消费端参数贡献相互独立；Need 的按来源 `configure` 是保留来源归属的消费端参数贡献，不决定来源选择，也不参与 `configure_options` 合并。

14. **Feature 可用性与依赖闭包是单向求解。**

    `requires.dep` 判断基础依赖的最终 Resolved managed 绑定，不判断候选能力；其 key 必须属于目标顶层 `needs`，不允许 Feature 通过自己的 `needs` 引入依赖后判断自身可用。显式 Feature 不满足条件时报错；Bundle 默认 Feature 不满足时提示并丢弃，不重新计算基础依赖闭包。该流程不使用通用固定点求解器。

15. **渐进式演化。**

    先用 Nginx 验证，再扩展 PHP 和其他产品，不提前建设复杂抽象；非默认 Bundle 的 CLI 选择方式留待后续开发。

## 17. 尚待确认的事项

以下内容仍属于后续设计讨论，不提前锁定具体字段规格：

- `[compat]` 内部字段结构，以及空 `[compat]` 表在兼容性校验中的具体处理。
- 产品级依赖线约束在 Product Package Schema 中的字段位置，以及 Product / Dep / Tool 的平台约束归属。
- 无源码 Product Package 的 `source.toml`、版本记录和校验规则。
- 默认 mode 由 Product Bundle 还是产品 profile 决定，以及两者冲突时的优先级；组件 `default_mode` 已确认不在 BuildDefinition 中。
- `profile` 内部字段的最终归属边界（尤其是 `profile.defaults` 与行为字段的拆分）。
- `prepare`、`tools`、`configure`、`build`、`profile`、`ignored` 等构建行为字段在五种 Recipe 角色中的最终字段级语义和权限细节。
- 统一参数装配顺序：基础 `configure`、Feature `configure`、Need `configure`、`disable` 和 `configure_options` 的排列与合并规则。
- `ctx` 最终字段名，以及内置组件 `self` 继承产品源码记录的具体表示方式。
- 内置组件没有独立 Recipe 时，产品主 Recipe 如何声明和校验其构建能力边界及进入构建图。
- `extendable` 在多个同名 Product Package 定义之间的一致性和兼容语义。
- 产品包系列分组时，内置扩展集合差异的具体判定边界。
- Nginx 自带模块是否或哪些需要登记为 `[components]`。
- Bundle 对内置扩展与外部扩展的匹配规则。
- 外部组件是否需要对特定产品包 `id` 增加兼容维度，以及产品包 `id` 与 Bundle `package` 字段的最终命名。
- 非默认 Platform / Product Bundle 的 CLI 选择方式（后续开发）。
- `dep_configure` 迁移到 `Need.configure` 的兼容期边界和逐项迁移清单。
- 内置组件 Recipe 与外部组件 Recipe 拆分迁移的具体边界。
- 迁移期新旧资源的切换边界。

这些问题围绕 Nginx 和 PHP 的实际分包经验继续讨论。

**本方案是持续演化的设计基础，不要求机械执行所有示例，也不提前锁定未来所有产品的 Package 结构。**

---

## 参考资料

Spack 官方文档：

- [Packaging Guide – Defining a Package](https://spack.readthedocs.io/en/latest/packaging_guide_creation.html)
- [Spack Extensions](https://spack.readthedocs.io/en/latest/packaging_guide_creation.html#extensions)
- [Spack Package API](https://spack.readthedocs.io/en/latest/package_api.html)

借鉴重点：

- 一个软件 Package 管理多个版本。
- 通过版本条件表达不同版本的构建差异。
- 宿主产品使用 `extendable` 声明扩展能力。
- 独立扩展包通过 `extends` 声明宿主产品；phprt 中对应字段为 Component Package 的 `product`。
- 扩展关系与普通依赖约束分别表达。
