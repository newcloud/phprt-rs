# Bundle 统一选择范围选项 DSL

状态：方案，未实现。本文是设计讨论稿，文中的 DSL 结构仅为讨论示例，不代表最终确定的
DSL。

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

选择与选项应保持结构上的关联，但不能因此增加不必要的 DSL 复杂度。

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

本次设计需要统一覆盖四类对象。

### 3.1 Product Options

Product 自身的配置，例如：

- features
- 构建模式
- 与产品构建相关的其他选项

现有 SAPI、thread_safety 等独立配置轴需要保留其明确语义，不应为了统一而全部塞进 features。

Product Options 应绑定到 Product 的具体版本线。

### 3.2 Component Options

Component 的配置，例如：

- features
- mode
- 传递给依赖的配置

典型案例：Swoole。

当前 Swoole Recipe 分别声明 6.0、6.2、6.3。

6.0 与 6.3 的能力存在明显区别：

- 6.0 只声明 cares 等有限 feature。
- 6.3 增加 nghttp2、iouring、uring-socket、sqlite、pgsql、ssh2、ftp、brotli、zstd、sockets、mysqlnd、thread 等能力。
- thread 还要求 PHP 使用 ZTS。
- iouring 等 feature 有平台约束。

因此，Swoole 6.3 的 features 不能在用户切换到 6.0 后继续作为 6.0 的配置。

Component 的 Options 必须绑定到具体版本线。

### 3.3 Dependency Options

Dependency 的配置，例如：

- features
- variant
- static/shared 等构建选项

例如：

```toml
[deps]
liburing = "2.15"
```

如果为 liburing 2.15 配置 static variant，这个选项应该明确属于 liburing 2.15，而不是无条件属于 liburing 这个名称。

Dependency Options 也必须绑定到具体版本线。

同时需要保留现有依赖槽与实际 Package 的区别，不能破坏 Dependency Resolver 的 Provider 机制。

### 3.4 Provider Options

当依赖槽选择了不同 Provider 时，Options 必须关联到实际 Provider。

例如：

```toml
[deps]
zlib = "zlib-ng-compat@2.3"
```

此时不能将原本属于 zlib 的版本选项直接应用到 zlib-ng-compat。

Provider Options 应能明确表达：

- 依赖槽。
- 实际 Package。
- 实际 Package 的版本线。
- 对应的构建选项。

需要避免因为 Provider 替换导致原有 Options 被错误继承。

## 4. DSL 设计方向

当前可以考虑以下结构：

```toml
product = "php"
series = "8.6"

[product_options."8.6"]
features = ["..."]

[components]
swoole = "6.3"

[component_options.swoole."6.3"]
features = ["cares", "iouring", "pgsql"]

[deps]
liburing = "2.15"

[dep_options.liburing."2.15"]
variant = "static"
```

以上仅作为讨论示例，不代表最终确定的 DSL。

设计时需要考虑：

1. 是否使用统一的 options 命名规则。
2. Product、Component、Dependency 是否采用相同的结构组织方式。
3. 是否有必要区分 component_options、dep_options 等表。
4. Provider 的选项如何表达实际 Package 和版本线。
5. 如何避免重复书写版本号带来的阅读负担。
6. 如何保持没有版本相关选项时的 Bundle 简洁性。

不能为了形式上的统一而引入过多层级。

## 5. 选择与选项的解析顺序

必须明确 Bundle Options 的解析时机。

建议采用以下流程：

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
合并 Selection
       |
       v
确定最终 Product / Component / Dependency / Provider
       |
       v
确定各选择对象的版本线
       |
       v
解析与最终选择匹配的 Options
       |
       v
Recipe 能力与兼容性校验
       |
       v
Plan
```

重点：

- 不能先合并所有 Options，再决定最终版本。
- 不能让旧版本的 Options 因为名称相同而自动作用于新版本。
- 不能因为更换 Provider 而继续使用不属于该 Provider 的选项。
- 必须保留配置来源和覆盖关系，以便错误诊断。

## 6. 跨层覆盖规则

Platform Bundle 与 Product Bundle 仍然遵循现有优先级。

但是 Options 的合并必须建立在最终 Selection 上。

例如：

Platform Bundle：

```toml
[dep_options.liburing."2.15"]
variant = "shared"
```

Product Bundle：

```toml
[deps]
liburing = "2.15"

[dep_options.liburing."2.15"]
variant = "static"
```

最终选择 liburing 2.15 时，Product Bundle 的配置覆盖 Platform Bundle。

如果 Product Bundle 将版本改为 2.16，则 Platform Bundle 中属于 2.15 的 Options 不得继续生效。

需要明确以下情况：

- 上层修改版本线，下层旧版本配置如何处理。
- 上层修改 Provider，下层 Provider 配置如何处理。
- CLI 切换版本后，旧 Options 是否仍然有效。
- State 中用户显式配置与继承的 Bundle 默认配置如何区分。

原则是：不能静默将旧版本的显式配置转移到新版本。

## 7. 严格校验规则

### 7.1 不支持的 Options

如果 Options 不属于最终选择对象的能力范围，必须报错。

例如：

```toml
[components]
swoole = "6.0"

[component_options.swoole."6.0"]
features = ["iouring"]
```

由于 Swoole 6.0 不支持 iouring，必须在 Plan 阶段明确报错。

错误信息应指出：

- 具体对象。
- 具体版本线。
- 不支持的选项。
- 对应 Recipe 声明情况。

不能自动删除不支持的 feature。

### 7.2 未匹配的 Options

如果 Bundle 中存在某版本线的 Options，但最终没有选择该版本线，需要明确其处理规则。

需要讨论：

- 未使用的版本线配置是否 warning。
- 是否在配置加载时校验全部声明。
- 是否只校验最终选中的版本线。

不能让无效配置长期隐藏。

### 7.3 兼容约束

除 feature 外，还需要校验：

- mode。
- variant。
- platform。
- Product。
- thread_safety。
- 依赖转发。
- 其他 Recipe 声明的 requires 条件。

统一 Options DSL 不能只解决 features 的问题。

## 8. Component 到 Dependency 的配置转发

需要保留 Component 与 Dependency 的职责边界。

例如 Swoole 6.3 的 pgsql：

- Swoole 的 pgsql 是 Component feature。
- libpq 是 Dependency。
- libpq 自身可能有 variant 和其他构建选项。

启用 Swoole pgsql 不应该自动决定 libpq 的 static/shared。

同样，不能将 Component Options 与 Dependency Options 混成一个配置对象。

Recipe 声明依赖和功能关系，Bundle 明确决定具体选择与配置。

## 9. 默认配置规则

必须继续坚持：

- Recipe 只声明能力与约束。
- Bundle 决定默认选择和默认 Options。
- CLI 可以覆盖 Bundle 默认值。
- State 保存用户最终选择与显式配置。

不能因为某条版本线支持更多 feature，就自动启用这些 feature。

支持能力不等于默认配置。

也不要引入 minimal、full 等由 Recipe 隐式提供的默认配置档。

## 10. 不希望引入的复杂度

本次重构的一个重要目标是改善 Bundle 的可读性。

不能为了实现选择范围绑定而引入：

- 复杂的对象引用系统。
- 多层 Options 继承。
- 动态表达式求值。
- 复杂的条件配置 DSL。
- 隐式 feature 裁剪。
- 需要用户理解内部 Resolver 实现的配置语法。

避免让 Bundle 演变成一个普通用户难以理解的配置编程语言。

DSL 应该让用户直接看懂：

1. 安装什么。
2. 使用哪个版本。
3. 启用了什么功能。
4. 依赖使用什么版本和构建方式。

## 11. 验证案例

设计不能只通过语法示例判断，需要使用真实 Package 和 Bundle 验证。

### 案例一：Swoole 6.0 / 6.3

- PHP Bundle 选择 Swoole 6.3。
- 配置 iouring、pgsql、brotli。
- 切换到 Swoole 6.0。
- 确保 6.3 的 Options 不会错误继承。
- 如果显式配置仍然针对 6.0，则明确报错。

### 案例二：PHP Product Options

验证 Product 自身的 features、SAPI、thread_safety 等配置轴是否能保持清晰的语义和覆盖关系。

### 案例三：GD / libzip

验证 Component Options 与 Dependency Options 的关联是否清楚。

例如 GD 的 jpeg、webp、freetype，以及 zip 对 libzip encryption 的依赖功能。

### 案例四：Dependency 版本线

- 选择 liburing 2.15。
- 配置 static。
- 切换到 liburing 2.16。
- 验证旧版本配置不会自动应用。

### 案例五：Provider 替换

- zlib 槽选择默认 zlib。
- 切换到 zlib-ng-compat。
- 验证 Provider 专属 Options 不会混用。

### 案例六：跨层覆盖

验证 Platform、Product、CLI、State 在不同选择和 Options 下的覆盖行为。

## 12. 可能涉及的代码和文档

先根据当前仓库确认实际实现，不要直接假定旧代码结构仍然有效。

重点检查：

- Bundle TOML 解析。
- Bundle 合并逻辑。
- Selection 与 Provider 解析。
- Component / Dependency Options 解析。
- Plan 构建过程。
- Recipe 能力校验。
- CLI 参数覆盖。
- State 持久化与恢复。
- 现有 Bundle 配置和测试。

可能涉及 `src/bundle.rs`、`src/plan.rs`、`src/recipe.rs`、`src/package.rs` 及相关 CLI / State 实现，实际以当前代码为准。

## 13. 实施要求

本 Plan 首先是 DSL 设计与实现方案，不要求一次性完成所有未来能力。

建议按以下顺序推进：

1. 读取当前 Bundle、Recipe、Resolver、Plan 的实现。
2. 梳理现有 Selection 与 Options 的所有配置入口。
3. 确定统一 DSL 的结构和语义。
4. 使用 Swoole 6.0 / 6.3 验证设计。
5. 使用 Dependency、Provider、Product 验证设计。
6. 明确跨层覆盖和 CLI / State 行为。
7. 再修改 Rust 解析与校验逻辑。
8. 逐步迁移现有 Bundle，并补充测试。
9. 更新设计文档与示例。

不要在 DSL 尚未确定之前大规模修改所有 Bundle。

## 14. 最终设计目标

本次不是单纯给现有 Bundle 增加几个 options 表。

目标是建立一套能够长期适用于 Product、Component、Dependency、Provider 的统一配置规则。

核心要求：

**选择决定对象和版本线，Options 配置该选择，Recipe 声明能力，Rust Core 负责严格校验。**

DSL 的统一性体现在语义、归属和合并规则一致，而不是强迫所有对象使用完全相同的字段。

最终结果必须同时满足：

- 配置归属明确。
- 版本切换安全。
- Provider 替换安全。
- 多层 Bundle 合并可预测。
- CLI / State 行为一致。
- 普通用户容易阅读和理解。
- 不引入超过实际需求的 DSL 复杂度。
