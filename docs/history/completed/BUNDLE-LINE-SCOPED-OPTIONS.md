# Bundle 统一选择范围选项 DSL

状态：已完成（2026-12-20，本次提交）。仅作历史；现行行为见
[manual/RECIPES.md](../../manual/RECIPES.md)、[manual/USER.md](../../manual/USER.md)、
[design/CONTRACT.md](../../design/CONTRACT.md)、[design/SOLVER.md](../../design/SOLVER.md)、
[design/FEATURES.md](../../design/FEATURES.md) 和 [agents/EXAMPLES.md](../../agents/EXAMPLES.md)。

## 1. 目标

重构当前 Bundle 的选项组织方式，建立统一的 Selection-Scoped Options DSL。

当前 Bundle 中，版本选择与选项配置分散在不同位置。选项通常按照稳定的组件名或依赖槽名组织，没有明确绑定到具体版本线。

随着 Product、Component、Dependency 的 Recipe 逐渐增加版本差异，这种方式会导致不同版本之间的配置混用。

例如：

- Swoole 6.0 与 6.3 支持的 features 差异很大。
- 用户在 PHP Bundle 中选择 Swoole 6.3，并配置了 iouring、pgsql、brotli 等 features。
- 如果用户后来将版本修改为 6.0，原有配置仍然存在。
- 这些配置实际上属于 6.3，却在配置结构上仍然属于 swoole 这个稳定名称。

虽然 Recipe 可以在解析时发现不支持的 feature，但 Bundle 本身没有明确表达配置归属。

本 Plan 要解决的是整个 Bundle DSL 的配置归属问题，而不仅仅是 Component 的 features。

### 1.1 当前实现事实

实现时以当前代码为准，重点事实如下：

- 当前 Product Bundle 的 Header 字段（`product` / `series` / `package_name` / `tag`）、产品
  `features` 和组件默认线都写在**顶层裸键**（如 `swoole = "6.3"`），没有 `[product]` /
  `[components]` 表；新 DSL 将 Product Bundle 组织为 `[product]` 表（Header + 产品
  `features`）与 `[components]` 表（组件默认线），Platform Bundle Header 保持现状。
- bundled 组件（如 `gd`、`zip`、`openssl`）没有独立版本线，其能力随产品 Recipe 和产品
  系列变化；它们不能写在 `[components]` 默认版本线表中，只能出现在产品 Recipe、
  `[default_components]` 等位置。
- `[deps]` 的值支持裸线、`包@线` provider 写法，以及 `{ version, pin }`（`pin` 固定补丁
  版本，不等于版本线）。
- 还有 `[dep_sources]`（`managed` / `bundled` / `system`）、产品 domain 段（如 `[sapi]`、
  `[thread_safety]`）以及按平台匹配的 `[target.<表达式>...]` 表。
- 当前生产路径的 Bundle 层是 Platform Bundle + Product 系列 Bundle，再叠加 CLI 和
  State；代码中还保留测试用/兼容用的 `bundles/defaults.toml` 和
  `bundles/<产品>/defaults.toml` 加载入口，设计按生产路径实现。
- 当前 `[default_components]` 是文件最后一个表：TOML 表头之后的裸键都属于该表；实现新
  DSL 后继续要求它位于文件最后，Options 表放在它之前。
- 当前 Bundle 默认 feature 不可用时（`src/bundle.rs` 的 `build_spec`、
  `src/plan.rs` 的 `apply_default_feature`）是**告警并丢弃**；CLI / State 显式选择不可用
  才报错。`docs/design/CONTRACT.md` 中“产品 / 系列默认直接报错”的措辞与实际代码和
  测试不一致，实施时同步修正文档。
- 当前 `[dep_variants]` 的优先级是：CLI 显式 `variant:` > State 显式 variant >
  `--static` / `default_static` 静态意向 > Bundle `[dep_variants]` > link unit 自动推导；
  Bundle 的 `shared` 不会把 static 意向降级。

## 2. 核心设计原则

### 2.1 选项属于具体选择

Bundle 中的选项必须关联到具体的选择对象及其版本线。

选择对象包括：

- Product
- Component
- Dependency
- Dependency Provider

不能继续将所有选项无条件挂在稳定名称上。

### 2.2 Selection 与 Options 分离

Bundle 需要明确区分两个概念：

**Selection：决定使用什么。**

例如：

- 选择 PHP 8.6。
- 选择 Swoole 6.3。
- 选择 liburing 2.15。
- 选择 zlib-ng-compat 2.3 作为 zlib 的 Provider。

**Options：决定这个选择如何构建。**

例如：

- Product features。
- Component features、mode。
- Dependency features、variant。
- Provider 专属构建选项。

选择与选项在结构上关联，但不增加额外引用系统或动态表达式。

### 2.3 Recipe 与 Bundle 的职责不变

Recipe：

- 声明支持哪些 features。
- 声明支持哪些 modes、variants。
- 声明依赖关系。
- 声明版本、平台、Product 等兼容约束。
- 不负责决定用户默认启用什么。

Bundle：

- 选择具体 Product、Component、Dependency 和 Provider。
- 为选择配置 Options。
- 提供产品默认构建组合。

Rust Core：

- 负责选择合并。
- 解析最终选择对象。
- 解析匹配的 Options。
- 执行 Recipe 能力及兼容性校验。
- 对不合法配置给出明确错误。

不通过 Recipe 隐式生成默认配置，也不通过 Rust 硬编码产品默认 feature 集合。

## 3. 统一 DSL 的覆盖范围

本次设计统一覆盖四类对象。

### 3.1 Product Options

Product 自身的配置包括：

- `features`：产品 feature 集合。
- 产品 domain 段：如 PHP 的 `[sapi]`、`[thread_safety]`，nginx 的 `[modules]`。
- 与产品构建相关的其他现有字段。

SAPI、thread_safety 等独立配置轴保留其明确语义，不塞进 `features`。

**Product Options 的作用域就是所在 Product Bundle 文件本身**：`[product]` 表固定
`product`、`series`、`package_name`、`tag` 并承载产品 `features`，不同系列 / 不同 tag
加载不同文件，切换 Product 不会在同一文件中残留旧系列选项。因此不新增
`[product_options.<线>]` 表，也不在选项中重复写产品版本线。

Product Bundle 的 Product 部分写成：

```toml
[product]
product = "php"
series = "8.6"
package_name = "php-8.6"
tag = "default"

# Product Options：产品 feature；沿用现有顶层 features / domain 表语义
features = ["xdebug"]
```

说明：

- `[product]` 必须存在，只允许 Header 字段 `product` / `series` / `package_name` / `tag`
  和 Product Options 字段 `features`；未知字段、缺少 Header 字段或重复表声明报错。
- `features` 是产品默认 feature 集合，沿用现有 Product Bundle `features` 和 CLI / State
  `--feature` / `feature:[...]` 的集合语义，不塞进 `component_options`。
- `[sapi]`、`[thread_safety]` / `[modules]` 等产品 domain 表保持现有顶层表写法，不嵌套进
  `[product]`，继续由 `[target...]` 按白名单覆盖产品 domain 默认值。
- 由于 `[product]` 是 TOML 表，组件默认线不能再写在文件顶层裸键中，统一放入
  `[components]` 表（如 `swoole = "6.3"`）；组件线值仍支持字符串和 `{ version, pin }`。
- 现有 Product Bundle 顶层 Header / `features` / 组件裸键迁移到 `[product]` 和
  `[components]`；Platform Bundle 仍使用现有顶层 `name` / `default` Header 和表字段。

### 3.2 Component Options

Component 的配置包括：

- `features`：组件自己的编译开关。
- `mode`：构建 / 链接形态。
- `deps`：转给依赖的 feature。

Component Options 必须绑定到具体版本线，写法：

```toml
[components]
swoole = "6.3"

[component_options.swoole."6.3"]
mode = "shared"
features = ["cares", "iouring", "pgsql"]
deps = { liburing = ["..."] }
```

作用域键规则：

- **有独立版本线的外部组件**：键是 Recipe 版本线（如 `"6.3"`）。
- **bundled 组件**（gd、zip、openssl 等）：没有独立组件版本线，能力由当前产品系列
  Recipe 决定；作用域键固定为当前 Bundle 的 `series`（如 `gd` 下的 `"8.6"`）。bundled
  组件块的作用域与 Bundle 的 `series` 不一致时直接报错。
- 同一个组件在同一份 Bundle 中可以有多个版本线块，但只有与最终选中的组件线匹配的块生效。
- 换组件版本线时，旧线块不匹配、不生效，不会把 6.3 的 features 套到 6.0。

典型案例：Swoole 6.0 / 6.3。

- 6.0 只声明 cares 等有限 feature。
- 6.3 增加 nghttp2、iouring、uring-socket、sqlite、pgsql、ssh2、ftp、brotli、zstd、
  sockets、mysqlnd、thread 等能力。
- thread 要求 PHP 使用 ZTS。
- iouring 等 feature 有平台约束。

6.3 的块在选中 6.0 后不生效；如果 Bundle 显式写了
`[component_options.swoole."6.0"] features = ["iouring"]`，则在 Plan 阶段报错。

### 3.3 Dependency Options

Dependency 的配置包括：

- `features`：依赖自己的编译开关。
- `variant`：`shared` / `static` 构建变体。

写法：

```toml
[deps]
liburing = "2.15"

[dep_options.liburing."2.15"]
variant = "static"
features = ["..."]
```

作用域键规则：

- 键由**依赖槽**和**最终解析出的 Provider 包线**组成：
  - 实际包名等于依赖槽名时，允许省略包名，写成 `"2.15"`（等价于
    `"liburing@2.15"`）；
  - 实际包名与槽名不同时，必须写成 `"<包名>@<包线>"`，例如
    `liburing."liburing@2.15"`、`zlib."zlib-ng-compat@2.3"`；
  - 匹配始终依据求解后的 `(slot, package, package_line)`，不是 `[deps]` 原始字符串。
- 依赖槽的逻辑线（`PROVIDES` 中用于约束求交的线，如 zlib 的 `1.3`）只参与约束和兼容性
  校验，不用于 `dep_options` 键；Options 属于实际 Provider Recipe 的包线。
- 依赖来源 `[dep_sources]` 是 Selection 的一部分，保持现有解析链
  （CLI > State > Bundle）：来源为 `bundled` / `system` 时该槽不选线、不加载 dep Recipe，
  对应 `dep_options` 不生效也不报“缺少能力”错误。
- `pin` 只固定补丁版本，不进入作用域键；修改 `pin` 不使同线 Options 失效。

### 3.4 Provider Options

当依赖槽选择了不同 Provider 时，Options 属于实际 Provider Package，不按槽名无条件继承：

```toml
[deps]
zlib = "zlib-ng-compat@2.3"

[dep_options.zlib."zlib-ng-compat@2.3"]
features = ["..."]
```

- 槽名仍是 `zlib`，逻辑约束仍按 `zlib 1.3` 求交。
- Options 键是 `zlib-ng-compat@2.3`；原本属于默认 zlib 包的块（如
  `[dep_options.zlib."1.3"]`）不会应用到这个 Provider。
- Provider 默认包的块和不同名 Provider 的块互不匹配。
- Provider 包自身可能有多个 `PROVIDES` 逻辑线，但 Options 只匹配它的 Recipe 包线。

Provider Options 不设独立顶层表，统一写在 `[dep_options.<槽>.<包@线>]` 中。

### 3.5 选择身份与作用域键汇总

| 对象 | Selection | Options 作用域键 | 说明 |
| --- | --- | --- | --- |
| Product | 安装目标（含 tag）+ 系列，由 Product Bundle `[product]` 表确定 | 文件级，无额外线块 | `[product].features` 与顶层 domain 表即 Options |
| 外部 Component | 组件名 + Recipe 版本线（`[components]` 表） | `[component_options.<组件>."<组件线>"]` | 选择在 `[components]` 写 `组件 = "线"` |
| bundled Component | 产品 Recipe 中的 bundled 组件 | `[component_options.<组件>."<产品系列>"]` | 无独立组件线，键必须等于 Bundle `series` |
| Dependency | 槽 + 解析后的 `package + package_line` | `[dep_options.<槽>."<包@包线>"]`；同名包可简写 `"<包线>"` | 逻辑线只用于约束 |
| Provider | 槽 + 实际 Provider Package + 包线 | 同 `[dep_options.<槽>."<包@包线>"]` | 与默认包块互不匹配 |
| 依赖来源 / pin | 槽 + `managed/bundled/system`、`version + pin` | 不进入 Options 作用域键 | 来源非 managed 时不应用 Options |

## 4. DSL 设计

### 4.1 标准写法

```toml
[product]
product = "php"
series = "8.6"
package_name = "php-8.6"
tag = "default"

# Product Options：产品 feature；domain 表 [sapi] / [thread_safety] 仍在顶层
features = ["xdebug"]

# Selection：组件默认版本线放在 [components]
[components]
swoole = "6.3"

[deps]
liburing = "2.15"
zlib = "zlib-ng-compat@2.3"

# Options：组件按版本线限定
[component_options.swoole."6.3"]
mode = "shared"
features = ["cares", "iouring", "pgsql"]
deps = { liburing = ["..."] }

# bundled Component 按产品系列限定
[component_options.gd."8.6"]
features = ["jpeg", "webp", "freetype"]

# Options：依赖按槽 + 实际包线限定
[dep_options.liburing."2.15"]
variant = "static"
features = ["..."]

# Options：Provider 专属配置
[dep_options.zlib."zlib-ng-compat@2.3"]
features = ["..."]

# 产品 domain 保持顶层表
[sapi]
default = ["cli"]

[thread_safety]
default = "nts"

# default_components 继续位于文件最后
[default_components]
openssl = {}
```

### 4.2 字段与集合语义

**`[product]`**

Product Bundle 的 Header 与产品选项表，必须存在。

允许字段：

- `product`、`series`、`package_name`、`tag`：必需 Header 字段。
- `features`：产品默认 feature 集合；沿用现有 Product Bundle / CLI / State 的产品 feature
  语义。

不允许其他未知字段；缺少必需 Header 字段或 `[product]` 表重复声明报错。

**`[components]`**

组件默认版本线，key 是组件名，value 是版本线（如 `swoole = "6.3"`）或包含
`version` / `pin` 的表。只允许有独立版本线的外部组件；bundled 组件不能写在这里。
组件默认线只选择版本，不在其中写 mode / features / deps。

**`[component_options.<组件>."<作用域>"]`**

允许字段：

- `features`：组件自己的 feature 集合。
- `mode`：组件构建模式。
- `deps`：`{ 依赖槽 = ["依赖 feature", ...] }`，组件向依赖转发的显式配置。

**`[dep_options.<槽>."<作用域>"]`**

允许字段：

- `features`：依赖自己的 feature 集合。
- `variant`：`shared` 或 `static`。

不允许其他未知字段，写错直接报错。

**`features` 的集合表达式**

`component_options.features` 和 `dep_options.features` 沿用现有集合表达式语义，跨层合并时
后层以前层结果为 base：

- 不写 `features`：本层不修改，沿用前层。
- `features = ["a", "b"]`（不含 `...`）：替换前层集合。
- `features = ["...", "a", "-b"]`：在 base 上增加 `a`、删除 `b`。
- `features = []`：显式空集合，清空前层默认。
- `-name` 表示显式关闭；同一表达式同时开关同名 feature 直接报错。

**`mode` 和 `variant`**

标量字段，后层覆盖前层；未写时沿用前层，前层也没有时按现有推导规则确定。

**`deps` 转发**

- 按依赖槽合并：后层只覆盖它写出的依赖槽，未写出的槽继承前层。
- 同一依赖槽写新列表时替换前层该槽的列表；写空列表 `[]` 表示清掉该槽转发。
- 列表元素只接受 feature 名，不支持 `...` 表达式。
- 转发的目标槽必须存在于最终选择；槽不存在、依赖名或 feature 名不在对应 Recipe 中时报错。

### 4.3 文件布局

Product Bundle：

- 使用表结构组织：`[product]` 必须存在并位于其他表之前，承载 Header 和产品 `features`。
- 组件默认线写入 `[components]`，依赖默认线写入 `[deps]`，产品 domain 写入 `[sapi]` /
  `[thread_safety]` / `[modules]` 等现有顶层表；文件中不再允许产品 Header、`features` 或
  组件默认线使用顶层裸键。
- 新增的 `[component_options...]` / `[dep_options...]` / `[target...]` 等表放在
  `[default_components]` 之前。
- `[default_components]` 继续必须是文件最后一个表。
- 表内版本号带点时使用引号（TOML 要求），如 `"6.3"`、`"2.15"`、
  `"zlib-ng-compat@2.3"`。

Platform Bundle 保持现有布局：顶层 `name` / `default` Header，后接 `[toolchain]`、
`[deps]`、`[dep_sources]`、`[dep_options]`、`[target...]` 等表。

### 4.4 旧表的处置

以下旧写法由新 DSL 取代，解析器不再支持并给出迁移错误：

- Product Bundle 顶层 `product` / `series` / `package_name` / `tag` / `features` →
  `[product]` 表。
- Product Bundle 顶层组件默认线（如 `swoole = "6.3"`）→ `[components]` 表。
- `[dep_features]` → `[dep_options.<槽>."<包@线>"] features = [...]`
- `[dep_variants]` → `[dep_options.<槽>."<包@线>"] variant = "..."`
- `[component_presets]` → `[component_options.<组件>."<作用域>"]`
- `[default_components]` 里的 `mode` / `features` / `deps` / `ref` → 选项移入
  `[component_options.<组件>."<作用域>"]`；`[default_components]` 只保留默认安装集合，
  条目写成 `name = {}`。

现有 Bundle 在同一实现变更中迁移，不保留两套语义的兼容层。原本想跨多条线生效的
`[dep_features]` / `[dep_variants]` / `[component_presets]` 配置，迁移时按实际支持的每条
`包@线` / 组件线 / 产品系列分别写作用域块，不使用通配符或动态表达式。

## 5. 选择与选项的解析顺序

Recipe 的 feature 可能通过 `needs` / `dep_configure` 引入新的依赖槽，因此按多阶段求解：

```text
Platform Bundle
       +
Product Bundle
       +
CLI
       +
State
       |
       v
合并 Selection，按优先级确定组件线、依赖槽、Provider 和版本线
  优先级：CLI 显式 > State 显式 > Product Bundle > Platform Bundle > 自动绑定
       |
       v
按当前最终选择身份匹配并合并 Options
  Platform 块 -> Product 块 -> State 显式 -> CLI 显式
       |
       v
展开 feature / needs，发现新增依赖槽或依赖线
       |
       +---- 有新的槽、Provider 或线变化 ----> 回到上一步重新解析
       |
       v
Recipe 能力与兼容性校验
       |
       v
Plan
```

规则：

- 不能先合并所有 Options，再决定最终版本。
- 不能让旧版本的 Options 因为名称相同而自动作用于新版本。
- 不能因为更换 Provider 而继续使用不属于该 Provider 的选项。
- 依赖来源、pin、Provider、逻辑线拆分等 Selection 信息在 Options 匹配前确定。
- 所有合并结果保留来源（Platform / Product 文件、State、CLI），用于错误信息和诊断。

### 5.1 迭代状态、收敛条件与循环诊断

多阶段求解固定以下输入：Platform Bundle、Product Bundle、CLI、State 中的 Selection
请求，以及当前平台上下文。每次迭代维护一个确定性的求解状态 `S`：

- `bindings`：每个依赖槽 / 组件的最终绑定（组件线；槽的 package、package line、Provider、
  逻辑线；来源 managed / bundled / system）。
- `effective_options`：按当前 `bindings` 匹配并完成跨层合并后的组件 / 依赖 Options
  （features、mode、variant、deps 转发）。
- `targets`：当前激活的 Product、Component、Dependency 目标及其 Recipe 版本 / 线。
- `closure`：每个激活目标的 feature 闭包，以及 feature `needs` 展开后产生的依赖槽和约束。

每轮按固定顺序执行：

1. 根据 Selection 请求、组件 / 产品约束、已激活目标和来源，重新解析或校验 `bindings`。
   Bundle / CLI / State 写明的线、Provider 和来源是硬要求；冲突直接报错，不自动改选。
2. 用当前 `bindings` 匹配各对象的 Options 作用域，合并 Platform -> Product -> State 显式 ->
   CLI 显式，得到 `effective_options`。
3. 展开激活目标和 feature 闭包；处理 feature `needs` / `dep_configure` 新增的依赖槽和
   依赖约束，加载对应目标。
4. 比较新一轮状态 `S'` 与 `S`。

需要重新迭代（不能用上一轮结果直接结束）的条件：

- 新增了依赖槽，或删除了不再需要的槽；
- 任意槽 / 组件的 package、package line、Provider、逻辑线或来源发生变化；
- 新增了激活的 Component / Dependency 目标；
- feature 闭包变化导致新的 `requires` / `needs` / 约束出现；
- 作用域重新匹配导致 `effective_options`、mode 或 variant 变化。

**收敛判据**：连续一轮迭代后 `bindings`、激活目标集合、`effective_options`、`closure`
（含全部激活目标的 feature 集合与产生的依赖槽）均不再变化。仅检查“没有新增依赖槽”不够，
因为 Options 变化也可能导致 feature 或变体重新求值。

**循环诊断**：每轮保存状态摘要（按固定顺序规范化 `bindings`、目标集合、Options 和
feature 闭包后做哈希 / 比较）。若出现曾经出现过的状态且尚未收敛，立即报错，不无限循环；
错误列出循环中发生变化的槽、组件、线和来源，并给出触发链（例如
`component feature X needs dep Y -> dep Y 绑定 Provider@line -> 匹配 dep_options -> 新增 feature X`）。
冲突约束、未知作用域和 Recipe 校验失败在产生时立即报错，不进入下一轮。

## 6. 跨层覆盖规则

效果优先级固定为：

```text
CLI 显式 > State 显式 > Product Bundle > Platform Bundle > Recipe 自动推导
```

Bundle 内层之间是 Product 覆盖 Platform；同一作用域块按 §4.2 做字段级合并：

- 标量 `mode` / `variant`：后层覆盖。
- `features`：以后层表达式在前层结果上求值（`...` 扩展、无 `...` 替换、`[]` 显式空、
  `-name` 关闭）。
- `deps`：按依赖槽合并；同一槽后层列表覆盖前层列表，`[]` 清除该槽。
- 复合集合在多个 tier 中的冲突按现有规则处理，保留各自来源用于报错。

**换线 / 换 Provider**

- 最终选择确定后只取作用域匹配的块。上层把版本线从 2.15 改为 2.16，Platform / Product
  中属于 2.15 的 Options 不生效，不报错、不提示未使用；2.16 有匹配块时应用 2.16 块，
  没有匹配块时该对象没有额外 Options。
- 换 Provider 同理：旧 Provider 块不生效，新 Provider 块按自身作用域生效。
- 未匹配块的语法、作用域格式、对象/线引用错误在 Bundle 加载/校验阶段仍然报错，不因未选中
  被隐藏。

**Platform 与 Product 字段边界**

- Platform Bundle 允许顶层 `[toolchain]`、`[deps]`、`[dep_sources]`、`[dep_options]` 和
  `[target...]` 下的 `deps` / `dep_options`；不允许组件线、产品 `features`、
  `[component_options]`、`[default_components]`、domain。
- Product Bundle 允许 `[product]`（Header + 产品 `features`）、`[components]`、`[deps]`、
  `[dep_sources]`、`[dep_options]`、`[component_options]`、产品 domain、`[target...]` 和
  文件最后的 `[default_components]`。
- `[target...]` 允许覆盖 Selection 和 Options 的字段与对应层支持的字段一致；同一个命中的
  平台表内部按现有规则合并，平台表覆盖基础表，条件未命中的表不参与合并但仍做结构校验。

**State 与 CLI**

- State 保存显式 Options，并记录所属作用域（组件线 / 依赖 `包@线`）。Bundle 默认 Options
  不写入 State，每次求解按最终选择重新取匹配块。旧 State 迁移产生的 `migrated` 快照按
  §9.1 单独处理：只在原作用域生效，不算用户显式配置。
- 组件 / 依赖线变化且 CLI 没有给新 Options 时，旧作用域的 State 显式 Options 与
  `migrated` 快照都不匹配、不生效；新线按新线的 Bundle 默认生效。成功同步后清理旧作用域块。
- CLI 显式 Options 绑定到本次解析出的作用域；没有作用域概念的 CLI 参数在解析出最终线后
  归入对应作用域。
- `[dep_sources]` 保持 CLI > State > Bundle；来源非 `managed` 时不应用该槽 `dep_options`。
- `pin` 不进入作用域；只影响具体补丁解析。

## 7. 严格校验规则

### 7.1 不支持的 Options

**选项名不存在**（feature / mode / variant 未在匹配的 Recipe 中声明）：配置错误，无论来自
Bundle 默认还是 CLI / State，始终报错。

**选项名存在但当前条件不满足**（`requires.product` / `requires.dep` /
`requires.platform` / `requires.commands` / `requires.thread_safety`）：

- CLI / State 显式 Options：在 Plan 阶段报错，并说明是哪一条 `requires` 不满足。
- Bundle 默认 Options：延续现有政策，告警并丢弃该 feature，不引入它的 `needs`；不自动
  生成其他选项，也不静默删除显式配置。
- 标量 mode / variant 在 Recipe 中声明但当前解析不合法（例如目标链接方式冲突）：按现有
  约束规则报错，并说明来源。

**作用域不匹配**（选了另一条线、另一个 Provider，或依赖来源非 `managed`）：不应用该块，
不属于“配置了不支持的能力”。

错误信息必须指出：

- 具体对象。
- 具体版本线；Provider 场景指出槽、包名、包线。
- 不支持的选项。
- 对应 Recipe 声明情况或可用选项列表。
- 配置来源（Bundle 文件与表名 / CLI / State）。

不能自动删除显式不支持的 feature。

### 7.2 未匹配的 Options 与校验时机

- Bundle 解析阶段校验所有声明块的结构：Product Bundle 必须有 `[product]` 表且其
  Header 字段完整、未知字段报错，组件默认线必须位于 `[components]`；表名、字段名、作用域
  格式、对象名、依赖槽、Provider 包与包线是否存在、bundled 组件作用域是否等于当前系列、
  TOML 布局。
- 这些结构校验不要求为未选中的槽加载未使用 Recipe；非 `managed` 来源的依赖仍按现有规则
  不加载 dep Recipe。
- Plan 阶段对最终匹配并生效的块做严格 Recipe 能力与兼容性校验。
- 未匹配块不生效，也不逐个输出 warning；避免平台层为多个产品系列 / 多个 Provider 写块时
  产生噪音。但未匹配块不能长期缺少能力校验：实现中必须提供“离选校验”入口，由
  `phprt audit` 和测试套件承担：
  - 遍历 Platform Bundle 与全部 Product Bundle 中所有
    `component_options` / `dep_options` 块（包括当前未选中线、未选中 Provider 和
    `[target...]` 条件未命中的块）；
  - 按块的作用域直接找到对应 Recipe（组件线 / bundled 组件所属产品系列 /
    Provider `package@line`），不依赖它们进入当前 Plan 闭包；
  - 校验对象存在、Recipe 线 / Provider `PROVIDES` 对应槽正确、feature / mode / variant 名
    存在、组件 `deps` 转发的目标槽和 feature 可达、`requires` 中引用的声明合法；
  - 环境相关条件（当前平台、命令是否存在、thread_safety 当前值）只做声明结构校验，不在
    离选校验中判断“当前环境是否可用”，由激活时的 Plan 做严格校验；
  - 离选校验失败时指出 Bundle 文件、表名、作用域和对应 Recipe 的可用项。所有 in-tree
    Bundle 的离选校验必须通过。
- `[target...]` 条件未命中的块同样纳入上述离选校验，不参与合并。

### 7.3 兼容约束

除 feature 外，还必须校验：

- mode。
- variant。
- platform。
- Product。
- thread_safety。
- 依赖转发。
- 其他 Recipe 声明的 requires 条件。

统一 Options DSL 不能只解决 features 的问题。

## 8. Component 到 Dependency 的配置转发

保留 Component 与 Dependency 的职责边界：

- 组件固有、必需的依赖能力关系写在 Recipe 的 `dep_configure` / feature `needs` 中，例如
  Swoole 的 pgsql feature 声明需要 libpq。这类关系不需要 Bundle 重复维护。
- Bundle 的 `[component_options.<组件>."<线>"] deps = { 槽 = ["feature"] }` 只表达显式
  部署配置，作用域跟随组件线，不决定依赖自己的 variant。
- 启用 Swoole pgsql 不自动决定 libpq 的 static/shared；libpq 的 variant 来自
  `[dep_options.libpq."<作用域>"] variant`、CLI / State 或 link unit 推导。
- 转发的依赖 feature 在最终依赖槽、Provider 和包线确定后校验：
  - feature 名不在目标 Recipe 中：报错，并指出组件块与目标 Provider / 包线；
  - feature 名存在但条件不满足：CLI / State 显式转发报错；Bundle 默认转发告警并丢弃
    （与 §7.1 一致）；
  - 依赖槽更换 Provider / 包线后，转发列表针对新的最终依赖重新校验，不沿用旧 Provider 的
    能力结论。

## 9. 默认配置规则

必须继续坚持：

- Recipe 只声明能力与约束。
- Bundle 决定默认选择和默认 Options。
- CLI 可以覆盖 Bundle 默认值。
- State 保存用户最终选择与显式配置。

不能因为某条版本线支持更多 feature，就自动启用这些 feature。

支持能力不等于默认配置。

不引入 minimal、full 等由 Recipe 隐式提供的默认配置档。

### 9.1 State 与 CLI 的具体语义

- State 的组件显式 Options 记录来源（用户显式）、作用域（组件线与显式 `mode` /
  `features` / `deps`）；依赖显式意图记录 `source`、作用域（`package@package_line`）及
  显式 `variant` / `features`。
- Bundle 默认 Options 不写入 State；`sync_selection` 不再把 Bundle 解析结果烘焙进 State。
- **旧 `state.json` 迁移不能假设已有值都是用户显式配置。** 旧格式没有保存“显式 vs
  Bundle 继承”的来源信息（例如旧的组件 `mode` / `features`、依赖 `features` 可能来自
  当时的 Bundle 默认，却已写进 State）。迁移规则：
  - 把旧格式中当前选中对象的已解析值附加到其当时的组件线 / 依赖 `package@package_line`
    作用域，标记为 `migrated` 快照，而不是标记为用户显式 Options；
  - 在作用域未变化时，`migrated` 快照作为匹配该作用域的兼容配置生效，优先级高于当前
    Bundle 默认、低于用户新的显式 State Options 和 CLI 显式 Options，保证升级本身不改变
    原有构建结果；
  - 它不作为用户显式配置参与后续版本切换：组件线、依赖 Provider / 包线或产品系列变化后，
    作用域不匹配则不生效，成功同步后清理旧快照，按新作用域匹配 Bundle 默认；
  - 用户显式写入新 Options 或执行 `--reset` / `--reinstall --reset` 时，覆盖或清除
    `migrated` 快照；`show` / 诊断信息需要能标出该配置来自旧 State 迁移，避免被误认为
    用户当前显式配置；
  - 若迁移后的快照在当前作用域已不合法（Recipe 能力随升级变化），按 §7.1 给出明确错误
    和来源（`migrated`），提示用户修改 Options 或重置，不静默把它当作仍有效。
- CLI / State 的 `feature:[...]` 集合表达式保持现有 `...` 语法：
  - `...` 以最终作用域下低优先级层（Bundle + 已合并的 State 显式）的集合为 base；
  - 没有 `...` 替换低优先级集合；
  - `[]` 显式空；`-name` 关闭。
- 只改 `version:` 且不写新 Options 时，旧作用域显式 Options 不生效，新线使用新线匹配的
  Bundle Options；如果用户显式写了与新线不匹配的 Options，则按 §7.1 报错。
- 既有 `mode` 规则保持：CLI 显式 `mode:` > `--static` 意图推导；Bundle 默认 mode 可被
  `--static` 意图覆盖；State 显式 mode 的作用域不匹配时不生效。
- 既有 variant 规则保持：CLI 显式 variant > State 显式 variant（仅匹配当前作用域）>
  `--static` / `default_static` 静态意向 > 匹配的 Bundle `dep_options.variant` > link unit
  自动推导；Bundle 默认 `shared` 不把 static 意向降级。
- `[default_components]` 只在首次初始化方案（`active = false`）时 seed 默认安装集合；
  `component_options` 作为组件被选中时的默认 Options，不决定组件是否默认安装。

## 10. 不引入的复杂度

本次重构的重要目标是保持 Bundle 可读性，不引入：

- 复杂的对象引用系统。
- 多层 Options 继承。
- 动态表达式求值。
- 复杂的条件配置 DSL。
- 隐式 feature 裁剪。
- 需要用户理解内部 Resolver 实现的配置语法。
- 跨线通配符或隐式默认转移。

DSL 必须让用户直接看懂：

1. 安装什么。
2. 使用哪个版本。
3. 启用了什么功能。
4. 依赖使用什么版本和构建方式。

现有的 `组件 = "线"`、`[deps] 槽 = "线"`、`[deps] 槽 = "包@线"` 写法保持不变；
Provider 选项统一放在 `[dep_options.<槽>."<包@线>"]`，不需要额外引用或索引表。

## 11. 验证案例

设计不能只通过语法示例判断，需要使用真实 Package 和 Bundle 验证。

### 案例一：Swoole 6.0 / 6.3

- PHP Bundle 选择 Swoole 6.3，配置 `[component_options.swoole."6.3"]` 的 iouring、pgsql、
  brotli。
- 切换到 Swoole 6.0，确保 6.3 的块不生效、State 中 6.3 显式 Options 不继承。
- 在 `[component_options.swoole."6.0"]` 显式写 iouring 时明确报错并列出 6.0 可用 feature。

### 案例二：PHP Product Options

验证 `[product]` 表中的 Header 与产品 `features`、顶层 `[sapi]` / `[thread_safety]` 等
domain 配置轴和 `[target...]` 覆盖保持清晰语义。验证 `php` / `php-full-ext` /
`php-zts-embed` 等共享系列的不同安装目标通过不同 Product Bundle 文件隔离，产品选项不会
跨文件混用。验证 `[components]` 中的组件默认线（含 `{ version, pin }`）按现有优先级
参与选择，且没有 `[product]`、缺少 Header 字段或把组件线写回顶层裸键时明确报错。

### 案例三：GD / libzip

- bundled 组件 `gd` / `zip` 使用 `[component_options.<组件>."8.6"]`（作用域等于 Bundle
  series）。
- `zip` 的 `deps = { libzip = ["encryption"] }` 按最终 libzip Provider / 包线校验。
- 切换 libzip 版本线或 Provider 后，验证转发 feature 重新校验且旧线配置不继承。
- GD 的 jpeg、webp、freetype 组件 feature 与依赖选择分别生效。

### 案例四：Dependency 版本线

- 选择 liburing 2.15，配置 `[dep_options.liburing."2.15"] variant = "static"`。
- 切换到另一条线（用测试 fixture 增加第二条测试线，或换成仓库中已有多条线的依赖；不依赖
  当前不存在的 liburing 2.16），验证 2.15 的块不生效、新线按自身块或默认处理。

### 案例五：Provider 替换

- zlib 槽选择默认 zlib 并配置作用域块。
- 切换到 `zlib = "zlib-ng-compat@2.3"`，验证默认包的 `[dep_options.zlib."1.3"]` 不套到
  provider 上，只有 `[dep_options.zlib."zlib-ng-compat@2.3"]` 生效。
- 验证消费者逻辑线约束仍按 zlib 1.3 求交，Options 按 `zlib-ng-compat@2.3` 校验。

### 案例六：跨层与 target 覆盖

- Platform 写 2.15 / 2.16 或不同 Provider 的块，Product 选择其一，验证只匹配最终作用域。
- 同线 Platform / Product 的 `features` 用 `...` / 替换 / `[]` / `-name` 合并，`mode` /
  `variant` 覆盖，`deps` 按槽合并。
- `[target...]` 命中时覆盖 Selection / Options，未命中时不参与但结构错误仍报错。
- 验证 Platform Bundle 字段边界和新开放 `[dep_options]` / target 字段。

### 案例七：来源、State、CLI、pin、variant

- `[dep_sources]` 为 `bundled` / `system` 时不应用 `dep_options`，不因缺少能力报错。
- State 已有旧线显式 Options，仅执行 `version:6.0` 时旧块不继承，新线默认生效；成功同步后
  旧作用域块被清理。
- 旧 `state.json` 升级：`migrated` 快照在同一作用域下保持原有效配置，高于 Bundle 默认、
  低于新的显式配置；切换组件线 / Provider 后快照不继承并被清理；`show` 能标明来源。
- 多阶段求解：feature `needs` 新增依赖槽后重新匹配 Options；构造循环用例确认报错并给出
  触发链。
- 离选校验：人为让未选中的作用域块引用不存在的 feature / mode / variant，`phprt audit`
  与测试能报错，而不是只在切到该线时才发现。
- CLI `feature:[...]` 的 `...` base、替换、`[]` 与 Bundle Options 的衔接正确。
- 修改 `pin` 不使同线 Options 失效。
- `--static` 与 Bundle variant、CLI / State 显式 variant 的优先级与现有规则一致。

### 案例八：旧 DSL 迁移与拒绝

- 旧 `[dep_features]` / `[dep_variants]` / `[component_presets]` 或
  `[default_components]` 内联选项被解析器拒绝，错误指出迁移到哪个新表。
- 现有 in-tree Bundle 全部迁移后通过 `python3 scripts/check-bundles.py` 与各产品系列
  plan / audit 测试。

## 12. 涉及的代码和文档

先根据当前仓库确认实际实现；实现重点修改：

- `src/bundle.rs`：Bundle TOML 解析、`ProductBundleHeader` 改为读取 `[product]` 表、
  `[components]` / `[product].features` 解析、`ProductBundle` / `TargetTable` / `Merged`、
  三层合并、`component_options` / `dep_options` / `default_components` 解析、作用域校验、
  Product Bundle 表布局和旧顶层写法拒绝、字段白名单（生产路径 `load_package_selected`；
  测试入口 `BundleLayers::load` 同步或明确处理）。
- `src/plan.rs`：依赖 feature 默认、默认 feature 可用性策略、闭包求解与 Options 迭代。
- `src/recipe.rs`：`Selection` / `ComponentSpec` / `DepIntent`、feature `requires`、`needs`、
  `dep_configure`、provider 逻辑线与包线解析辅助。
- `src/package.rs`：Product / Component / Dependency 线选择、`PROVIDES` 与 Provider 匹配。
- `src/state.rs`：`ComponentState` / `DepState` 作用域化、`effective_selection`、
  `sync_selection`、`set_deps`、`as_selection`、旧状态迁移。
- `src/spec.rs`：`FeatureExpr` 解析、`eval`、`compose`（保持现有 `...` / `[]` / `-name`
  语义）。
- `src/main.rs`：CLI `--component` / `--dep` / `--feature` / `--static` 参数与 state 合并。
- `bundles/`：Platform Bundle 与所有 Product Bundle 迁移到新 DSL（Product Bundle Header /
  产品 `features` 移入 `[product]`，组件默认线移入 `[components]`，旧选项表迁移到
  `component_options` / `dep_options`）；`packages/` 中需要与 Options / target / Provider
  验证相关的 recipe 只按实际需求检查，不改变 Recipe 默认配置职责。
- 文档同步：`docs/design/CONTRACT.md`、`docs/design/SOLVER.md`、`docs/design/FEATURES.md`、
  `docs/manual/RECIPES.md`、`docs/manual/USER.md`、`docs/agents/EXAMPLES.md`；同时修正
  CONTRACT 中默认 feature 不可用策略与代码不一致的描述。
- 测试：跨线切换、Provider 切换、bundled 组件作用域、Product 多 tag、跨层合并、target
  条件表、dep_sources、未使用块校验、不兼容显式选项、CLI / State 改线、旧 State 迁移、
  `pin` / variant 优先级等。

## 13. 开发阶段

开发按 7 个阶段推进。阶段 2–4 可在分支上逐步提交，但旧 DSL 与新 DSL 双路径只作为开发
过渡，阶段 5 完成迁移后必须删除旧解析 / 旧语义路径，最终不保留双模型。

### 阶段 1：行为基线与验收夹具

目标：在改实现前固定当前可观察行为，保证后续迁移能发现意外差异。

工作内容：

- 在现有 `tests/static_plan.rs`、`tests/recipe_smoke.rs`、`src/state.rs` 测试基础上，补一组
  代表性行为基线（语义断言或稳定字段快照，不绑定无关版本号）：
  - PHP 默认 Bundle、`php-full-ext` / `php-zts-embed` 等目标；
  - Swoole 6.0 / 6.3 及其 feature 集合；
  - bundled GD / zip / libzip 的 preset、`dep_features` 行为；
  - `[target...]` 条件覆盖（如 jpeg SIMD）；
  - Provider（`zlib = "zlib-ng-compat@2.3"`）与逻辑线约束；
  - CLI `--component` / `--dep` / `--feature` / `--static` 和 variant 优先级；
  - State 保存、恢复、改线时旧选项的现状行为。
- 不改生产代码。

退出标准：现有测试与新增基线测试全部通过，后续阶段可直接复跑对比。

### 阶段 2：作用域模型、Options 合并引擎与新 DSL 解析

目标：先建立可直接测试的数据模型和解析层，不接入求解器。

工作内容：

- 新增内部选项模块（如 `src/options.rs`）：
  - `OptionScope` / 作用域键解析与匹配：组件线、bundled 产品系列、依赖槽 +
    `package@package_line`（同名包简写规则）、逻辑线隔离。
  - `ComponentOptions` / `DepOptions` / 带来源的 scoped 配置类型。
  - 纯函数合并引擎：`features` 的替换 / `...` / `-name` / `[]` 语义、`mode` / `variant` 标量
    覆盖、`deps` 按槽合并、来源记录。
- 扩展 `src/bundle.rs` 解析：
  - Product Bundle 的 `[product]` 表（Header 字段 + `features`）与 `[components]` 组件
    默认线表；
  - `[component_options]` / `[dep_options]`；
  - `[target...]` 下的 Options 覆盖结构；
  - 新的 `[default_components]`（只保留默认安装集合）；
  - 表布局、未知字段、Header 完整性、作用域格式、bundled 组件系列键等静态结构校验。
- 阶段 2–4 过渡期保留旧表解析到旧字段，让现有 Bundle 和测试继续走旧流程；新增
  fixture 覆盖新 DSL 的合法 / 非法写法。

退出标准：新模型与合并引擎单元测试通过；解析器对合法 / 非法新 DSL、作用域错误、表布局
错误、旧字段组合的测试通过；现有测试不退化。

### 阶段 3：Plan 多阶段求解与 Options 生效

目标：让新 DSL 的 Options 在真实求解流程中按作用域生效。

工作内容：

- 在 `src/plan.rs` / `src/recipe.rs` / `src/package.rs` / `src/main.rs` 接入：
  - 固定输入 Selection 的优先级合并（CLI > State > Product > Platform > 自动绑定）；
  - 按最终绑定匹配 Options，计算 `effective_options`；
  - 按 §5.1 实现 `bindings` / `effective_options` / `targets` / `closure` 的迭代求解；
  - 收敛判断、状态摘要循环检测、循环触发链与来源诊断；
  - feature `needs` / `dep_configure` 新引入依赖槽后重新匹配 Options；
  - Bundle 默认与显式 Options 的错误策略（未知名称始终报错；requires 不满足时显式报错、
    Bundle 默认告警丢弃）；
  - `dep_sources`、`pin`、逻辑线 / Provider 包线、mode / variant 的既有优先级规则；
  - 组件 `deps` 转发在最终依赖 Provider / 包线上的校验。
- 用合成新 DSL Bundle fixture 覆盖 Swoole 6.0 / 6.3、bundled GD / libzip、Provider、
   多线依赖、target 覆盖、多阶段求解与循环用例。

退出标准：新 DSL 集成测试通过，覆盖上述案例和循环报错；旧 Bundle 流程保持可用。

### 阶段 4：State 作用域化、旧状态迁移与 CLI 语义

目标：解决版本切换安全和升级不改变用户意图的问题。

工作内容：

- 调整 `src/state.rs`、`src/spec.rs`、`src/main.rs`：
  - State 显式 Options 带作用域和来源保存；Bundle 默认不写入 State；
  - 旧 State 迁移为 `migrated` 快照：同作用域生效、优先级低于新显式 State / CLI、高于
    Bundle 默认；换线 / 换 Provider 后不继承并清理；`--reset` /
    `--reinstall --reset` 清除；
  - State schema 版本升级与旧 JSON fixture 迁移测试；
  - 保留 `ComponentState` “没有显式 Options”与“显式空集合 `[]`”的区别；
  - CLI `feature:[...]` 的 base、`...` / 替换 / `[]` 与 Bundle Options 的合成；
  - 仅改 `version:` 时旧作用域显式 Options / `migrated` 快照不生效，新线使用新线默认；
  - mode / variant 与 `--static`、显式 variant、link unit 推导的优先级。
- 测试覆盖：旧状态 fixtures、`show` 标出 `migrated` 来源、改线清理、显式空集合、
  default_components seed 只初始化未激活方案。

退出标准：State / CLI 测试通过；旧 JSON 能无损升级且同一作用域结果不变，改线后不继承旧
作用域配置。

### 阶段 5：迁移现有 Bundle 并删除旧 DSL 路径

目标：完成运行时切换，不保留双语义。

工作内容：

- 迁移 `bundles/platform/*.toml` 与全部 `bundles/product/**/*.toml`：
  - Product Bundle 顶层 Header / 产品 `features` → `[product]`；
  - Product Bundle 顶层组件默认线 → `[components]`；
  - `[dep_features]` → `[dep_options.<槽>."<包@线>"]`（原跨线默认逐线展开）；
  - `[dep_variants]` → `[dep_options.<槽>."<包@线>"] variant`；
  - `[component_presets]` 与 `[default_components]` 内联选项 / `ref` →
    `[component_options.<组件>."<作用域>"]`；`[default_components]` 条目改为 `name = {}`；
  - target 下的旧表达式迁移到新 options 结构。
- 删除旧表解析字段和旧运行路径；遇到旧表给出明确迁移错误。
- 更新 `scripts/check-bundles.py` 适配新 DSL 结构与布局检查。
- 与阶段 1 基线逐项对比，确认行为变化仅来自本 Plan 中明确修改的语义。

退出标准：仓库中不再有旧表写法；新解析器拒绝旧 DSL 并指出迁移目标；`check-bundles.py`、
现有工作区测试和基线对比通过。

### 阶段 6：离选校验、audit 与错误诊断

目标：保证未选中的作用域块不会长期隐藏错误。

工作内容：

- 实现 §7.2 的离选校验器：
  - 遍历 Platform / Product Bundle 的全部 `component_options` / `dep_options` 块；
  - 按作用域加载对应 Recipe 校验对象、Provider `PROVIDES`、feature / mode / variant 名、
    `deps` 转发可达性、`requires` 声明结构；
  - 环境条件只做结构校验，不误判当前平台可用性；
  - 条件未命中的 `[target...]` 块同样校验。
- 接入 `phprt audit`（或 audit 的 Bundle 校验路径）与测试套件，不依赖当前安装选择。
- 完善错误信息：对象、作用域 / Provider 包线、Recipe 可用项、配置来源（文件 / 表 / CLI /
  State / `migrated`）、循环触发链。
- 增加负向测试：未选中的块引用不存在的 feature / mode / variant、错误 Provider 槽、
  失效转发等必须在离选校验中报错。

退出标准：所有 in-tree Bundle 通过离选校验；注入的未使用坏块能被 audit / 测试发现并给出
可操作错误。

### 阶段 7：文档同步与完整验收

目标：让代码、文档、脚本和验证记录一致。

工作内容：

- 更新 `docs/design/CONTRACT.md`、`docs/design/SOLVER.md`、`docs/design/FEATURES.md`、
  `docs/manual/RECIPES.md`、`docs/manual/USER.md`、`docs/agents/EXAMPLES.md` 等现行文档；
  修正 CONTRACT 中默认 feature 不可用策略与实现不一致的描述。
- 跑完整验收：
  - `cargo fmt --all -- --check`
  - `cargo clippy --workspace --all-targets -- -D warnings`
  - `cargo test --workspace`
  - 需要时跑慢测试及 `cargo test --workspace -- --include-ignored`
  - `python3 scripts/check-docs.py check`
  - `python3 scripts/check-bundles.py`
- 按 `AGENTS.md` 把验证脚本和一句话记录落到
  `tests/ci/history/<时间戳>-<主题>/`；确认没有无关 Bundle / Recipe 改动。

退出标准：以上检查全部通过，工作区干净，实施记录可追溯。

## 14. 测试方案

测试按“纯函数单元测试 → 解析与静态校验 → 求解与 Plan 集成 → State / CLI → 离选校验与
全量 Bundle → 回归与完整验收”分层。每条 DSL 规则至少有一个正向用例和一个负向用例；错误
路径断言错误信息包含对象、作用域 / Provider 包线、配置来源和可用项，而不是只断言“失败”。

### 14.1 测试分层

| 层级 | 位置 | 覆盖内容 |
| --- | --- | --- |
| 选项模型 / 合并纯函数 | `src/options.rs` 单元测试（或实际模块内测试） | 作用域键解析与匹配、Provider 包线、同名包简写、`FeatureExpr` 合并、`deps` 合并、来源与优先级 |
| 解析 / 结构校验 | `src/bundle.rs` 单元测试 + 新 fixture | `[product]` / `[components]`、新表字段、表布局、旧表 / 旧顶层写法拒绝、target 结构、bundled 组件系列作用域、非法作用域 / 字段 / 重复项 |
| 求解与 Plan 集成 | 新增集成测试（如 `tests/bundle_options.rs`）+ 现有 `tests/static_plan.rs` | 多阶段求解、Options 生效、Provider / 线切换、requires / needs、错误策略、循环诊断、target 覆盖 |
| State / CLI | `src/state.rs`、`src/main.rs` 测试 + 旧 JSON fixture | 显式 Options 作用域化、`migrated` 快照、改线清理、显式空、CLI 集合表达式、variant / `--static`、默认组件 seed |
| 离选校验与审计 | 集成测试 + `src/audit.rs` / 校验器测试 | 未选中作用域块、未命中 target 块、失效 Provider / feature / mode / variant / 转发，全部 in-tree Bundle 扫描 |
| 回归与验收 | 全套 `cargo test`、慢测试、脚本 | 阶段 1 基线对比、文档 / Bundle 布局检查、真实 Bundle 与 Recipe 验证 |

### 14.2 核心用例矩阵

**Product Bundle 布局**

- 合法 `[product]`：Header 字段完整、`features` 合法时解析成功；`[components]` 中组件线
  字符串和 `{ version, pin }` 形式都能正确参与选择。
- 非法布局：缺少 `[product]`、Header 缺字段、`[product]` 出现未知字段、产品 Header /
  `features` / 组件线仍写顶层裸键、bundled 组件写入 `[components]`、重复表声明等必须
  报错并给出迁移提示。
- Product domain 表（`[sapi]` / `[thread_safety]` 等）保持顶层写法，target 覆盖继续生效；
  `[default_components]` 仍要求位于文件最后。

**作用域与 Provider**

- 外部组件：`[component_options.swoole."6.3"]` 匹配 6.3；切换到 6.0 后 6.3 块不生效，
  6.0 自己的块生效；6.0 块写 `iouring` 报错并列出 6.0 可用 feature。
- bundled 组件：`[component_options.gd."8.6"]` 匹配产品系列 8.6；作用域写错系列在解析 /
  结构校验时报错；切换 Product Bundle 文件时使用各自文件内的块。
- 依赖：`[dep_options.liburing."2.15"]` 与 `"liburing@2.15"` 等价；同名包省略包名规则；
  选择另一条线后旧块不生效。
- Provider：`zlib = "zlib-ng-compat@2.3"` 时只匹配
  `[dep_options.zlib."zlib-ng-compat@2.3"]`；默认包 `[dep_options.zlib."1.3"]` 不生效；
  消费者逻辑线约束仍按 1.3 求交，Options 按 Provider 包线 2.3 校验。
- 多线依赖：不依赖仓库中不存在的 liburing 2.16；使用测试 fixture 的第二条线或仓库中已有
  多条线的依赖，验证旧线块不继承。

**合并与层级**

- Platform / Product 同作用域：`variant` / `mode` 覆盖；`features` 的不含 `...` 替换、
  `...` 扩展、`-name` 关闭、`[]` 显式空；`deps` 按槽合并、`[]` 清除槽、未写槽继承。
- 优先级：CLI > State > Product > Platform；同层多个命中的 target 表按现有规则合并，
  标量冲突报错并带来源。
- `[target...]`：条件命中时覆盖 `deps` / `dep_options` / `component_options` /
  `default_components` / domain；未命中时不参与合并，但其结构 / 作用域错误仍在离选校验报错。
- Platform 字段白名单：允许的 `dep_options` 可写，禁止的组件线 / product features /
  `component_options` / `default_components` / domain 报错。

**需求、错误与约束**

- 未知 feature / mode / variant 名：来自 Bundle 默认、CLI、State、`migrated` 快照都报错。
- 已声明但 `requires` 不满足（product / dep / platform / commands / thread_safety）：CLI /
  State 显式报错并说明哪条条件；Bundle 默认告警并丢弃且不引入 `needs`。
- 组件 `deps` 转发：目标槽 / feature 不存在报错；依赖换 Provider / 线后按新依赖重新校验；
  Bundle 默认转发条件不满足告警丢弃，显式转发报错。
- `[dep_sources]` 为 `bundled` / `system`：不应用 `dep_options`、不因缺少能力报错；不为了
  校验强行加载 dep Recipe。
- `pin` 只影响补丁，不改变 Options 作用域匹配；`--static`、State 显式 variant、Bundle
  variant、link unit 自动推导的优先级与现有契约一致。
- 多阶段求解：feature `needs` 引入新依赖槽后 Options 重新匹配；构造 A needs B、B options
  再引入 A 的循环用例，断言报错并输出触发链；冲突的硬绑定直接报错，不自动换线。

**State / CLI**

- 旧 JSON fixture 升级为 `migrated` 快照：同作用域下有效结果与升级前一致；新的显式
  CLI / State Options 覆盖它；`show` 输出能区分 `migrated` 与用户显式配置。
- 改组件线 / 依赖 Provider / 包线 / 产品系列后，旧作用域显式 Options 和 `migrated`
  快照不生效，成功同步后清理；新线使用匹配的 Bundle Options。
- 已有 State 的显式空集合 `[]` 不被 `component_options` 重新填充；没有 State 时
  `[default_components]` 只在 `active = false` 首次 seed。
- CLI `feature:[...]` 的 `...` base、替换、`[]`、`-name` 与 Bundle / State 的合成；
  仅 `version:` 改线、`--component` 加组件、`--dep` 换 Provider 的完整流程。
- State 保存 / 恢复后 `scheme` / 方案指纹保持稳定；默认 Bundle Options 不写入 State；
  `--reset` / `--reinstall --reset` 清除 `migrated` 快照。

### 14.3 离选校验与全量 Bundle

- 自动测试遍历仓库全部 Platform Bundle 与 Product Bundle，对每个
  `component_options` / `dep_options` 块（包括未选中线、未选中 Provider、未命中 target
  条件的块）执行离选校验，断言全部通过。
- 负向测试在临时 Bundle fixture 中注入：不存在的 feature / mode / variant、错误
  Provider `PROVIDES` 槽、不存在的依赖槽或转发 feature、非法 `requires` 声明；断言
  `phprt audit` 和测试入口能发现错误，错误指出 Bundle 文件、表、作用域和对应 Recipe
  可用项。
- target 条件未命中的坏块同样必须被离选校验发现；环境条件（平台 / 命令 / thread_safety）
  只校验声明结构，不在离选校验中误报当前环境不可用。

### 14.4 基线与回归

- 阶段 1 的基线用例在阶段 5 迁移前后各跑一次，使用语义断言对比 plan 中的组件 / 依赖 /
  feature / mode / variant / 来源等稳定字段；只允许本 Plan 明确修改的语义产生差异。
- 保留现有 `tests/recipe_smoke.rs` 的 `every_product_series_plans` 和
  `tests/static_plan.rs` 约束校验等慢测试，跑完整验收时使用
  `cargo test --workspace -- --include-ignored`。
- 新增 `phprt audit` / 校验器测试，确保真实 Bundle 和 Recipe 的 Options 与当前系列一致。

### 14.5 测试数据、隔离和执行命令

- 新 DSL 解析、求解、Provider、多线、循环、离选校验的测试使用临时 fixture 目录 / 内存
  Bundle，不污染仓库 Bundle；旧 State 迁移使用固定的旧 JSON fixture 或临时文件。
- 依赖当前平台的条件测试使用固定 `PlatformContext` / cfg fixture，避免结果依赖开发机
  平台、是否安装某命令或网络状态；需要真实命令的检查只放在已有慢测试 / 手工验收中。
- 阶段门禁命令：
  - 日常开发：`cargo test --workspace`，按新增测试目标定向运行；
  - 阶段 5 迁移后与最终验收：`cargo test --workspace -- --include-ignored`；
  - 全部阶段完成后：`cargo fmt --all -- --check`、
    `cargo clippy --workspace --all-targets -- -D warnings`、
    `cargo test --workspace`、`python3 scripts/check-docs.py check`、
    `python3 scripts/check-bundles.py`、`git diff --check`。
- 按 `AGENTS.md` 将验证脚本和一句话记录保存到
  `tests/ci/history/<时间戳>-<主题>/`（`test.sh` + `note.md`）。

### 14.6 测试验收标准

- 每条新增 DSL 规则、作用域键、Provider 规则、跨层合并规则、错误策略和迁移规则都有对应
  正 / 负向测试。
- 现有测试不因重构被删除或弱化；阶段 5 后旧表拒绝、离选校验和所有 in-tree Bundle 检查
  通过。
- 测试失败时能直接指出违反的规则与配置来源；循环、Provider 错配、`migrated` 失效等
  复杂错误都有断言触发链或来源字段的测试用例。

## 15. 最终设计目标

本次不是单纯给现有 Bundle 增加几个 options 表。

目标是建立一套能够长期适用于 Product、Component、Dependency、Provider 的统一配置规则。

核心要求：

**选择决定对象和版本线，Options 配置该选择，Recipe 声明能力，Rust Core 负责严格校验。**

DSL 的统一性体现在语义、归属和合并规则一致，而不是强迫所有对象使用完全相同的字段。

长期用户体验目标是：用户只需要声明想安装什么、选择什么版本、希望启用什么功能，系统根据
Recipe 中的约束自动完成组合与验证。复杂性留在内部解析与校验层，用户面对的是直观的选择和
配置，不需要理解 Resolver 的内部概念。

最终结果必须同时满足：

- 配置归属明确。
- 版本切换安全。
- Provider 替换安全。
- 多层 Bundle 合并可预测。
- CLI / State 行为一致。
- 普通用户容易阅读和理解。
- 不引入超过实际需求的 DSL 复杂度。

## 16. 已定稿的设计决策

1. **作用域键**：Product Options 由 Product Bundle 的 `[product]` 表和文件固定作用域；
   外部组件用 `[component_options.<组件>."<组件线>"]`；bundled 组件用产品系列
   `[component_options.<组件>."<系列>"]`；依赖 / Provider 用
   `[dep_options.<槽>."<包@包线>"]`，同名包允许省略包名，逻辑线只用于约束。
2. **Provider 安全**：匹配基于最终解析出的 `(slot, package, package_line)`，默认包与
   不同名 Provider 块互不匹配；`zlib = "zlib-ng-compat@2.3"` 的 Options 只能命中
   `zlib-ng-compat@2.3`。
3. **Selection 写法**：Product Bundle 使用 `[product]` 表承载 Header 与产品 `features`，
   用 `[components]` 表承载组件默认线（`组件 = "线"` / `{ version, pin }`），用 `[deps]`
   承载依赖默认线（`槽 = "线"` / `槽 = "包@线"` / `{ version, pin }`）；组件 / 依赖选择
   保持直白，不再使用产品 Header / features / 组件线顶层裸键，不引入重复的产品线块。
4. **统一 Options 表**：组件和依赖的所有选项分别集中在 `component_options` /
   `dep_options`；移除 `[dep_features]`、`[dep_variants]`、`[component_presets]`，
   `[default_components]` 只保留默认安装集合且继续位于文件最后。
5. **跨层合并**：优先级 CLI > State > Product > Platform；同作用域按字段合并，标量覆盖，
   `features` 使用现有 `...` / `-name` / `[]` 集合表达式，`deps` 按依赖槽合并并以列表覆盖。
6. **错误策略**：未知 feature / mode / variant 名始终报错；已声明但 requires 不满足时，
   显式 CLI / State 报错，Bundle 默认告警并丢弃；未匹配作用域块不生效且不告警。所有声明块
   做结构与作用域校验，匹配块做严格能力校验。
7. **解析顺序**：先合并 Selection、确定 Provider / 线，再匹配 Options；feature `needs`
   新增依赖槽时迭代求解直到稳定并检测循环。
8. **State / CLI**：State 保存带作用域的显式 Options，Bundle 默认不写入；旧 State 的
   未知来源值保存为 `migrated` 快照而不是假定为用户显式；改线后旧作用域显式 Options 与
   快照都不继承并在同步后清理；`...` 以低优先级合并结果为 base；`pin` 不进入作用域。
9. **来源、variant、转发**：`dep_sources` 保持 Selection 语义，非 managed 不应用 Options；
   variant 保持现有优先级与 `--static` 规则；组件固定依赖关系属于 Recipe，Bundle 的
   `component_options.deps` 是显式转发并在最终依赖作用域上严格校验。
10. **迁移**：现有 Bundle 一次性迁移到新 DSL；旧表直接拒绝并给出迁移提示；验收包含
    Swoole 6.0 / 6.3、bundled GD / libzip、多线依赖、Provider、跨层 / target、State / CLI、
    旧表拒绝和完整测试验收。
