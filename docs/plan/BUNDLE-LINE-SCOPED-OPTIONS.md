# Bundle 选项按版本线限定

状态：方案，未实现，仅作为讨论稿，不代表已经确定的 DSL。本文记录 Bundle 中版本线
与选项分开描述导致的问题，以及一个候选改法；语法、作用范围和迁移方式都还需要确认。

## 0. 现状为什么一直没改

当前 Bundle DSL 的写法是直白的：顶层 `swoole = "6.3"`、`[deps] liburing = "2.15"`、
provider 替换 `[deps] zlib = "zlib-ng-compat@2.3"`，再配 `[component_presets]`、
`[dep_features]`、`[dep_variants]`，用户基本看名字就知道在选什么。也正因为好理解，
这套 DSL 一直没有必要改。

但多版本 Star 和更细的 feature 拆分落地后，同一个组件 / 依赖槽下可选项的差异变大，
分开描述的选项开始频繁和最终选择失配：换一条线、换一个 provider 或只改一层覆盖，
旧选项仍留在稳定名字上。现在的问题已经不是“写法不够优雅”，而是继续不改会在正常
切版本 / 换 provider 时产生错误或错误套用配置。因此需要改，但**新方案必须保留当前
DSL 直白、用户容易理解的部分，不能为了结构严格而变得难读或难写**。

## 1. 当前问题

Bundle 里“选哪条版本线 / 哪个 provider 包”和“给这个组件或依赖槽配什么选项”写在
互不关联的位置：

| 配置 | 选择位置 | 选项位置 | 换线后遗留 |
| --- | --- | --- | --- |
| 组件自身 | 顶层 `swoole = "6.3"` | `[component_presets].swoole.features` / `deps`、`[default_components].swoole.features` / `deps` | 6.3 才有的 feature、mode 或转发给依赖的 feature 仍留着 |
| 组件默认模式 | 组件线对应 Star 的 `modes` | preset / `default_components` 的 `mode` | 新线不支持该 mode 时报错 |
| 依赖线 | `[deps] liburing = "2.15"` | `[dep_features] liburing`、`[dep_variants] liburing` | 选项按槽名挂，切到不支持该 feature / 变体的线时报错 |
| 依赖 provider | `[deps] zlib = "zlib-ng-compat@2.3"` | 产品 / 系列层 `[dep_features]` 按槽名，全局层按包名 | 槽级选项继续套到新 provider；全局选项按包名匹配，换包后不再命中 |
| 平台覆盖 | 上层最终选中的线或包 | `[target...]` 下的 `dep_features` / `dep_variants` | 跨层合并后仍可能出现旧线选项配新线 |

recipe（包括按版本线拆分的 Star）决定每条线有哪些 feature、需要哪些依赖、声明了哪些
build 变体；但 Bundle 的键只使用组件名、依赖槽名或包名，这些名字不会随版本线变化。
于是只要修改一处版本选择，原来挂在稳定名字上的选项就可能和新的能力集合不匹配。

典型例子：

- Bundle 默认 `swoole = "6.3"` 并开启了 `nghttp2` / `iouring` 等 feature，改用户方案
  或 Bundle 默认线到 `6.0` 后，旧 feature 在新的 Star 里不存在，plan 报错。
- `[dep_features] libzip` 或 `[dep_variants] libxcrypt` 按槽名写，改成另一条不支持
  该 feature 或变体的线，或者换 provider 包，选项不会自动失效。
- 平台层只覆盖依赖线，产品层按槽名写的依赖 feature / 变体在合并后仍被应用。

### 1.1 provider 替换也是同一类问题

`[deps]` 支持 provider 写法，例如：

```toml
[deps]
zlib = "zlib-ng-compat@2.3"
```

这里槽名仍是 `zlib`，实际选中的包却是 `zlib-ng-compat@2.3`。当前按槽名挂的
`[dep_features] zlib`、`[dep_variants] zlib` 不能区分“原来的 zlib 包”和
“zlib-ng-compat provider”：

- 同一槽从 `zlib = "1.3"` 换成 `zlib = "zlib-ng-compat@2.3"` 时，槽级 feature /
  变体继续生效，可能套到不支持它们的 provider 上；
- 全局 `[dep_features]` 按具体包名索引，`zlib` 的全局配置不会命中
  `zlib-ng-compat`，新 provider 又少了一份对应配置；
- 两条 provider 线声明的 feature、变体、产物可能不同，用户切换 provider 时不应该
  还需要自己记住哪些 feature 属于旧包。

所以方案不能只处理“同名包换版本线”，还必须把**槽 + 实际 provider 包 + 版本线**
作为完整身份来考虑 `zlib = "zlib-ng-compat@2.3"` 这类配置。

CLI / State 也有同类情况：State 中保留了某条线的 feature 集合，用户只改
`version:6.0` 时，旧 feature 仍会参与校验。

### 1.2 为什么不能直接忽略不支持的选项

feature 的语义差异很大：有的只是增强，有的带硬依赖或模块冲突，`dep_variants` 和
组件 `mode` 还直接决定构建形态与链接方式。静默丢弃会让产物能力悄悄变化。

需要解决的是：**布局上让选项跟随它所属的具体选择，切换版本线时不再沿用上一条线的
选项**；用户显式写了与当前选择不兼容的选项时，仍应明确报错。

## 2. 候选方案：选择留在原处，选项块按最终选择身份限定

候选方向是把 Bundle 配置拆成两类：

1. **选择**：仍在原来的位置写组件线、依赖线和 provider 包；
2. **选项**：移入按最终选择身份限定的独立配置块，不再按稳定的组件名 / 槽名直接挂。

示例（组件）：

```toml
swoole = "6.3"

[component_options.swoole."6.3"]
mode = "shared"
features = ["nghttp2", "iouring"]
deps = { liburing = ["..."] }
```

示例（依赖）：

```toml
[deps]
liburing = "2.15"

[dep_options.liburing."2.15"]
variant = "static"
features = ["..."]
```

换线后只读取匹配最终选择的块：

```toml
[deps]
liburing = "1.0"

[dep_options.liburing."1.0"]
variant = "shared"
features = ["..."]
```

`liburing = "2.15"` 时 `[dep_options.liburing."2.15"]` 生效；改成 `"1.0"` 后 2.15 的
块自动不再匹配。配置块键里的版本不是重复信息，而是这组选项的作用域。

换 provider 时键包含实际包名，避免同名槽把旧包选项套到新包：

```toml
[deps]
zlib = "zlib-ng-compat@2.3"

[dep_options.zlib."zlib-ng-compat@2.3"]
features = ["..."]
```

这里 `[deps] zlib = "zlib-ng-compat@2.3"` 的现有直观写法应尽量保留，不要求用户为了
换 provider 改写成一堆嵌套表。需要进一步考虑的是：provider 身份在选项块键里怎样写
才既准确又不啰嗦（例如长 `包@线` 字符串在 `[deps]` 和选项块各写一次是否可接受），
以及没有额外选项时是否完全不需要写选项块。

### 2.1 候选语义

- **先合并选择，再取选项**：三层 Bundle 合并后，先确定每个组件 / 依赖槽最终的
  `组件@线` 或 `槽 + 包@线`，只应用身份匹配的选项块。
- **无匹配块**：视为这条线没有额外 Bundle 选项；如果同一组件 / 槽存在只属于其他线
  的选项块，给出提示或 warning，避免用户误以为旧配置仍生效。
- **块内选项不兼容**：匹配到当前线，但 feature、mode 或 variant 在该线 recipe 中
  不存在 / 不支持时，在 plan 阶段报错，并列出当前线可用项。
- **校验全部已声明块**：不只校验最终选中的块。其他线块也要按对应 recipe 校验，
  尽早发现 Bundle 随 recipe 升级产生的失效配置。
- **recipe 只声明能力**：feature、依赖、约束、支持变体仍由 recipe 声明；**不在
  package / recipe 里定义 `minimal` / `full` 这类默认配置档**。哪些开关打开属于
  Bundle / CLI / State 的配置职责。
- **显式选项不静默裁剪**：CLI / State 显式指定的 feature 集合和 Bundle 中显式写在
  当前线块里的选项仍严格校验。

### 2.2 组件 preset 与默认组件

`component_presets` 和 `default_components` 也是 Bundle 配置，同样需要面对组件线变化。
候选做法是按线限定：

```toml
[component_presets.gd."6.3"]
features = ["jpeg", "webp", "freetype"]

[default_components]
gd = { ref = "component_presets.gd" }
```

组件当前选中 6.3 时读取 `[component_presets.gd."6.3"]`，切到 6.0 时只读取
`[component_presets.gd."6.0"]`（不存在则没有额外选项）。`ref` 只表示引用哪个 preset，
不携带版本线。

这部分的具体形态尚未确定：preset 是否可以跨线复用公共项、默认组件是否允许内联选项块、
以及没有对应线块时是空配置还是要求显式声明，都需要再定。

## 3. 需要继续讨论的点

以下问题没有结论，不能把本文当成最终设计：

1. **语法是否采用 `component_options` / `dep_options`**：块名、是否必须是子表、带点
   版本号的引号写法、provider 的键是全写 `包@线` 还是允许默认包简写。特别是
   `zlib = "zlib-ng-compat@2.3"` 这种现有选择写法已经直白易懂，新配置块不能把它变复杂；
   要评估键里重复写长 `包@线` 的可读性，以及是否能接受只在需要配置选项时才写块。
2. **按线选项块 vs 内联绑定对象**：内联写法更短，例如
   `liburing = { line = "2.15", variant = "static", features = [...] }`；但用户只改
   `line` 字段时选项仍在同一对象里，结构上不会自动失效。按线块能保证换线不继承旧选项，
   代价是版本字符串会在选择和选项块各出现一次。
3. **跨层覆盖**：上层换线后，下层旧线选项块怎样处理；是忽略、warning，还是把下层配置
   也限定到下层选择的线。平台层通常只想调整某些依赖选项，是否必须重复写线和 provider。
4. **组件向依赖转发的 feature**：`component_options` 里的 `deps` 同时依赖组件线和
   依赖线。是由 recipe 声明组件自身必需的依赖功能（只声明能力关系，不提供默认配置档），
   还是在 Bundle 里按双端身份建键，或者只做严格校验并给出可操作报错。
5. **跨轴约束**：feature 的 `requires.product` / `requires.dep` / `requires.platform` /
   `requires.commands` / `requires.thread_safety`，以及组件 `mode` 与链接方式的关系。
   按线限定只解决“自身版本线变化”，其他轴是否需要新的配置组织方式仍未定。
6. **CLI / State 语义**：只改 `version:` 未写 `feature:` 时，是重置为新线的 Bundle
   默认还是保留旧 State 选项；`...` 集合表达式基于哪条线的默认集合求值；是否要把
   “继承的默认选项”和“用户显式覆盖”在 State 中区分来源。
7. **校验时机**：未选中线块校验失败时是阻止所有操作，还是只在切到该线时报错；未使用
   的旧线块是 warning 还是错误。
8. **DSL 兼容与迁移**：直接替换现有 `[dep_features]` / `[dep_variants]` /
   `component_presets` 是否一次性迁移所有 Bundle 和文档，还是保留兼容层。兼容层容易
   产生两套优先级语义，需要单独评估。
9. **是否保留 `[dep_variants]` 作为跨槽策略**：变体究竟是跟随依赖线配置块，还是保留
   成一个全局 / 平台层的显式覆盖；若保留，如何避免显式覆盖和最终依赖线冲突后被误认为
   Bundle 写错。

## 4. 其他候选与不采用的方向

- **在 recipe 中定义 `minimal` / `full` 等配置档**：已否决。这会让 package 决定默认
  配置，超出 recipe 只声明能力的职责。
- **只改报错提示和迁移检查**：可以缓解，但不改变选项挂在稳定名字上的根因。
- **对不支持的 Bundle 默认 feature 自动丢弃**：只适用于明确标成“可选增强”的项，
  且需要单独语法；不能用于所有 feature，更不适用于 `mode` 和 `dep_variants`。
- **抽象 capability 名称**：能让 Bundle 表达“要 HTTP/2”等意图，但需要额外的能力
  词汇和映射，且解决不了变体 / 模式，暂不作为本方案前提。

## 5. 涉及范围与落地后同步

若后续采纳并实现，预计涉及：

- `src/bundle.rs`：Bundle 解析、三层合并、校验和默认值解析；
- `src/plan.rs` / `src/recipe.rs` / `src/package.rs`：按最终选择解析组件 / 依赖选项；
- CLI / State：改线时的选项继承或重置语义；
- `bundles/`：现有 Bundle 配置迁移；
- `docs/design/CONTRACT.md`、`docs/design/FEATURES.md`、`docs/manual/RECIPES.md`、
  `docs/manual/USER.md`、`docs/agents/EXAMPLES.md` 等现行文档；
- 测试：跨线切换、provider 切换（如 `zlib` 与 `zlib-ng-compat@线`）、跨层合并、
  未使用块、不兼容显式选项和 CLI/State 改线等场景。

新 DSL 的验收还要包含可读性约束：现有 `组件 = "线"`、`[deps] 槽 = "线"`、
`[deps] 槽 = "包@线"` 这类直白写法应保留，用户不需要理解额外概念就能完成版本线和
provider 选择。

本方案不改变 recipe 的能力声明方式，也不在 package 中引入默认构建配置。
