# phprt 平台条件与默认配置方案

状态：方案，未实现。落地后按第 10 节同步现行文档；代码与本文冲突时以代码实际行为为准。

## 1. 目标与边界

平台条件只解决三件事：

1. **声明需求**：`recipes/defaults.toml` 和 `recipes/bundles/<产品>/<系列>.toml`
   说明“当前平台默认要什么”。
2. **声明能力**：Recipe 说明“自己支持什么平台”。
3. **统一判断**：Resolver 用同一份平台上下文检查需求是否满足能力。

约束：

- 平台表达式统一用 Cargo 的 `cfg(...)` 和 target triple，不设计 phprt 自己的 DSL。
- 引入 Rust 官方 `cargo-platform`，只复用它解析和匹配，不自己维护语法。
- 全程序只有一份 `PlatformContext`，Bundle、defaults、Recipe、Resolver 共用。
- 不在平台不匹配时静默跳过用户明确选择的组件、版本线或 Feature。
- 第一版只支持本机/同 triple 构建；交叉编译另做。

## 2. PlatformContext

### 2.1 来源

用 `build.rs` 读取 Cargo 为当前构建目标提供的：

- `TARGET`：目标 triple，如 `x86_64-unknown-linux-gnu`。
- `CARGO_CFG_TARGET_*`：`arch` / `os` / `family` / `env` / `vendor` /
  `endian` / `pointer_width`。
- `CARGO_CFG_UNIX` / `CARGO_CFG_WINDOWS`：裸 cfg 名。

生成 phprt 自己的平台上下文，运行时不需要安装 Rust，也不执行 `rustc` 探测。

`--image` 场景下，这个上下文描述的是 phprt 的构建目标，不是容器里的发行版。
第一版要求 `--image` 与宿主同 triple（当前镜像都是 Debian，满足）；以后支持
Alpine / musl 时再从镜像取 `target_env`，不能假装现在的值是对的。

### 2.2 表达式白名单

`cargo-platform` 只负责解析，不校验 key 是否有效。必须自己检查：

允许的 key：

```text
target_arch
target_os
target_family
target_env
target_vendor
target_endian
target_pointer_width
```

允许的裸名：

```text
unix
windows
```

拒绝：

```text
test
debug_assertions
proc_macro
feature
target_feature
panic
target_has_atomic
其他未知名字
```

原因：这些值描述的是编译 phprt 自己的过程，不是目标平台；放进去会得到
“看起来匹配、实际永远 false”的配置。

`[target.<triple>]` 使用 `cargo_platform::Platform::Name`，只做精确 triple 匹配。
不完整或拼错的 triple 不会匹配，加载期给出提示。

### 2.3 错误信息

平台错误至少包含：

- 当前 target triple 和匹配用的 cfg；
- 出错的 Recipe / Bundle / defaults 文件；
- 原始平台表达式；
- 涉及版本线或 Feature 时，带上名称。

示例：

```text
component:swoole 不支持当前平台 x86_64-unknown-linux-gnu：
PLATFORM = cfg(target_os = "macos")
```

## 3. 全局默认配置 recipes/defaults.toml

### 3.1 文件位置和范围

新增可选文件：

```text
recipes/defaults.toml
```

只放**产品无关**的依赖 Feature 默认值。支持：

- 顶层 `[dep_features]`：所有平台默认启用。
- `[target.<triple>]` / `[target.'cfg(...)']` 下的 `dep_features`。

不允许其他段。未知段、未知 key 直接报错。文件不存在时按空配置处理。

示例：

```toml
# 所有平台默认启用
[dep_features]
# 包名 -> Feature 列表

# x86/x86_64 默认启用
[target.'cfg(any(target_arch = "x86", target_arch = "x86_64"))'.dep_features]
libjpeg-turbo = ["simd"]
```

注意：

- key 是**具体包名**（`libjpeg-turbo`），不是依赖槽名（`jpeg`）。
- 只对已经进入最终依赖图的依赖生效；不会因为写了默认值就自动引入依赖。
- 包名在加载期按 Recipe 元数据校验；Feature 名要等依赖绑定后才能校验。
- 默认 Feature 是推荐值，不可用时 warning 并跳过（见第 6 节）。

## 4. Bundle 的平台条件

### 4.1 支持的 section

第一版 `[target...]` 下只支持：

- `deps`
- `dep_features`
- `default_components`
- 产品 domain 段，如 `[target.'cfg(...)'.sapi]`、`[target.'cfg(...)'.thread_safety]`

暂不支持：

- 顶层组件版本线（如 `swoole = "6.2"`）
- `features`
- `component_presets`
- `product`

这些字段需要平台差异时，等有实际需求再单独设计合并规则。

示例：

```toml
product = "php"

[deps]
jpeg = "libjpeg-turbo@3.1"

[dep_features]
jpeg = ["simd"]

[sapi]
default = ["cli"]

[thread_safety]
default = "nts"

# Linux 上额外加 fpm；其他平台只有 cli
[target.'cfg(target_os = "linux")'.sapi]
default = ["fpm"]

# Linux 上默认给依赖转 simd
[target.'cfg(target_os = "linux")'.dep_features]
jpeg = ["simd"]
```

Bundle 的 `[dep_features]` key 是**依赖槽名**，和 `[deps]` 一致；defaults.toml
的 key 是具体包名。应用时用 bindings 把包名映射到槽。

### 4.2 合并规则

`[target...]` 表先全部解析和校验，再只把匹配当前平台的表合并进基础配置。

合并采用**加法并集**，不采用“后面的覆盖前面的”：

| 类型 | 规则 |
| --- | --- |
| 集合（Feature 列表、`sapi` 的 `default`） | 并集、去重；基础值在前 |
| Map（`deps`、`dep_features`、`default_components`） | 按 key 合并 |
| 标量（`mode`、`thread_safety.default`、`deps.<slot>` 的值） | 缺失时取唯一值；多个匹配表给出不同值时冲突 |
| `default_components.<name>` | 按字段合并；`features` / `deps` 并集，`mode` / `ref` 标量冲突 |
| domain 表 | 递归：表按 key 合并，数组并集，标量同值 OK、不同值冲突 |

多个 target 表同时命中时：

- 不依赖 TOML 声明顺序；
- 冲突错误要列出所有涉及的平台表达式；
- 数组并集按“基础值 + 命中的 target 表按表达式字符串排序”生成，保证可复现。

冲突示例：

```text
bundles/php/8.5.toml:
[target.'cfg(unix)'].thread_safety.default = "zts"
与
[target.'cfg(target_os = "linux")'].thread_safety.default = "nts"
冲突
```

### 4.3 加载期必须校验全部 target 表

不匹配的表也要校验，只是不参与合并。否则 Windows 专用表里的拼写错误在
Linux CI 上永远发现不了。

要校验：

- 平台表达式语法和 key 白名单；
- section 名：只允许 `deps` / `dep_features` / `default_components` / 产品
  domain 段；
- `deps` 的 key 是存在的依赖槽；
- `dep_features` 的 key 是存在的依赖槽，Feature 名非空；
- `default_components` 的名字是当前产品的组件，且仍满足“默认组件必须是
  bundled 组件”的现有规则；
- `default_components` 的 `ref` 指向顶层的 `component_presets.<同名组件>`；
- `ref` 和 `features` / `deps` 不能同时写；
- domain 段名在产品 recipe 的 `TARGET.domain` 里存在。

产品 domain 段名从产品 Recipe 的 `TARGET.domain` 读取，作为 Bundle 加载期的
白名单；非匹配的 target 表也用它校验。

### 4.4 解析细节

- `target` 是保留字，解析时不能落入产品 domain 的兜底分支。
- 顶层 `[default_components]` 的“必须放在文件最后”改成：
  “顶层裸组件线必须在第一个表头之前；`[default_components]` 后面可以跟
  `[target...]` 表。”
- `[targets]` 仍按旧规则提示改名为 `[sapi]`；平台条件用 `[target.'cfg(...)']`。
- 合并完成后再执行 `ref` 校验，避免 target 表引用顶层 preset 时误报。

## 5. Recipe 声明平台能力

### 5.1 三个层次

| 声明位置 | 作用范围 |
| --- | --- |
| 顶层 `PLATFORM` | 整个 Recipe |
| `LINES.<line>.platform` | 指定版本线 |
| `Feature.requires.platform` | 指定 Feature |

示例：

```python
PLATFORM = 'cfg(target_os = "linux")'

LINES = {
    "1.0": {
        "product": ["8.5"],
        "platform": 'cfg(target_os = "linux")',
    },
    "2.0": {
        "product": ["8.5"],
        "platform": 'cfg(any(target_os = "linux", target_os = "macos"))',
    },
}

features = {
    "simd": feature(
        configure = ["--enable-simd"],
        requires = {
            "platform": 'cfg(any(target_arch = "x86", target_arch = "x86_64"))',
        },
    ),
}
```

规则：

- 继续使用 `TARGET = target` 指向构建函数；平台条件固定叫 `PLATFORM`。
- `PLATFORM` 只写在确实需要整个 Recipe 限制时；不要把同一个条件重复写进
  每条 `LINES`。
- `LINES.<line>.platform` 只在版本线有差异时使用。
- dep Feature 的 `requires` 只允许 `commands` 和 `platform`；不得因此开放
  `product` / `dep`。
- component Feature 的 `requires` 允许 `product` / `dep` / `commands` / `platform`。
- product Feature 仍不支持 `requires`。

### 5.2 检查位置

- 产品 `PLATFORM`：产品 Recipe 加载时立即检查；产品永远在最终图里。
- 组件 / 依赖 `PLATFORM`：只在最终依赖图的节点上检查。不能在 `load_targets`
  或 `Target::validate` 里检查，因为被绑定但未被引用的依赖也会被加载。
- 工具 `PLATFORM`：在工具实际被解析使用时检查，不能在加载所有工具时检查。
- Feature 的 `requires.platform`：`feature_available` 统一检查。

### 5.3 版本线选择

`bind::resolve` 选线时区分来源：

1. **自动选线**：`Source::Single` / `Source::Auto`
   - 先排除当前平台不支持的版本线，再从剩余候选里求交。
   - `Source::Single` 的唯一线平台不匹配时，按“该组件在当前平台不可用”处理：
     未被选中则跳过；被组件选择引用时再报错。
2. **明确选线**：CLI、state、Bundle `[deps]` / 顶层组件线
   - 选了平台不支持的线，直接报错，不能自动改线。

涉及函数：

- `slot_lines`
- `allowed_lines`
- `package_line_for`
- `bind::resolve`

错误示例：

```text
component:swoole 的版本线 2.0 只支持 cfg(target_os = "macos")，
当前平台是 x86_64-unknown-linux-gnu
```

## 6. 默认 Feature 的来源和 sticky

### 6.1 三个来源

| 来源 | 性质 | 不可用时 |
| --- | --- | --- |
| `recipes/defaults.toml` | 全局推荐 | warning，跳过 |
| Bundle `[dep_features]` | 系列明确要求 | 报错 |
| CLI / state | 用户明确选择 | 报错 |

Bundle `[default_components]` / `[component_presets]` 里的**组件 Feature**
保持现有行为：不存在或不可用时 warning 并丢弃。本节只改变依赖 Feature
（`[dep_features]` 和 defaults.toml）的处理。

### 6.2 应用规则

- 只对已经进入依赖图的依赖生效。
- 全局默认和 Bundle `[dep_features]` 按集合合并、去重。
- 同一个 Feature 同时来自全局默认和 Bundle：Bundle 的明确要求优先决定
  错误策略；不可用时按 Bundle 报错。
- 依赖槽通过 bindings 的 `package` 字段映射到具体包，再匹配 defaults.toml 的
  包名。一个包填多个槽时，对每个新槽都生效。

### 6.3 sticky

- 首次安装：defaults.toml 和 Bundle 默认 Feature 参与解析，结果写入
  `state.deps.<slot>.features`。
- 已有依赖：以 `state.deps` 为准，不再重新应用 defaults / Bundle 默认。
- 新增依赖：该槽不在 `state.deps` 里，属于首次解析，应用当前 defaults 和
  Bundle 默认。
- `--reset`：清空 `state.deps` 后重新计算。
- `--reinstall`：不是 reset，不重新计算默认值。
- `state.json` 不记录平台字段；平台只在首次解析 / `--reset` 时参与选默认值。

实现上在 `reg_features` 里按“槽是否已在 `state.deps`”分流：

```text
sel.features(reg)                 # 组件 dep: 明确选择
+ 产品 recipe 的 deps
+ state.deps（已有依赖）
+ defaults.toml（仅新依赖，warning/skip）
+ bundle [dep_features]（仅新依赖，error）
```

### 6.4 scheme 导出

`marker::render_scheme` 目前只导出 `ComponentSpec.deps`，不带
`state.deps.features`。落地时至少把 state 里的依赖 Feature 合并到消费该
依赖的组件 `dep:` 列表（只覆盖组件 `dep_configure` 里声明的依赖）。

纯 `needs` 引入、没有组件 `dep_configure` 的依赖，第一版在文档里说明：
由目标机器的 defaults.toml / Bundle 重新计算，不保证跨机器完全一致。

## 7. 代码改动清单

### 7.1 平台模块

- `Cargo.toml`：加入 `cargo-platform`；补 `rust-version`。
- 新增 `build.rs`：生成 target triple 和 cfg 列表。
- 新增 `src/platform.rs`：
  - `PlatformContext`；
  - 表达式解析、key 白名单、匹配；
  - 统一的错误信息。
- `Registry` 增加 `platform: PlatformContext`；`Registry::from_targets` 使用宿主
  上下文，`load_targets` 写入实际上下文。

### 7.2 defaults.toml

- 新增 `src/defaults.rs`：
  - 读取 `recipes/defaults.toml`（不存在时为空）；
  - 解析顶层和 target 表；
  - 包名按 `RecipeMeta` 校验；
  - 非匹配 target 表也做结构校验。
- `main.rs` 加载 defaults，并把结果传给 `reg_features`。

### 7.3 Bundle

- `src/bundle.rs`：
  - 增加 `dep_features`；
  - 解析 `[target...]`，保留所有 target 表用于校验；
  - 合并规则：集合并集、Map 合并、标量冲突；
  - 保留 `target` 保留字，禁止落入 domain；
  - 合并后再校验 `ref`；
  - 增加 domain 段名白名单校验。
- `Buildenv::seed_default_components` 和 `main.rs` 统一用同一个
  “按平台过滤后的 Bundle”。

### 7.4 Recipe

- `src/recipe.rs`：
  - `eval_meta()` 读取顶层 `PLATFORM`；
  - `MetaRaw` / `RecipeMeta` 增加平台字段；
  - `LineMeta` 增加 `platform`；`parse_lines()` 单独处理 `platform`；
  - `Requires` 增加 `platform`；
  - `Target` 增加由 loader 注入的平台字段；
  - dep Feature 校验允许 `requires.platform`；
  - `feature_available` 检查 `requires.platform`；
  - `Registry` 携带 `PlatformContext`。
- `RecipeMeta` 增加产品 domain 段名，供 Bundle 校验使用。

### 7.5 选线和求解

- `src/bind.rs`：`resolve`、`slot_lines`、`allowed_lines`、`package_line_for`
  接收平台上下文；按第 5.3 节处理自动选线和明确选线。
- `src/plan.rs`：在 `visit` 里检查节点 Recipe 的 `PLATFORM`，只检查最终图。
- 工具解析处检查工具 Recipe 的 `PLATFORM`。

### 7.6 默认 Feature 和 state

- `src/main.rs`：`reg_features` 接收 defaults 和 Bundle `dep_features`；
  按 `state.deps` 是否存在分流；warning / error 区分来源。
- `src/state.rs`：不需要新增字段；`merged_features` 继续只增不减。
- `src/marker.rs`：scheme 导出合并 `state.deps.features`（覆盖组件
  `dep_configure` 能表达的依赖）。

### 7.7 audit

- `src/audit.rs`：`feature_available` 自动带上平台判断；
  `describe_requires` 展示 `platform`；
  必要时报告 defaults.toml 里未生效的包 / Feature。

## 8. 测试

单元测试：

- `cfg(...)` 语法、key 白名单、裸 `unix` / `windows`、named triple。
- target 表：匹配合并、多表并集、标量冲突、数组去重、Map 合并。
- 非匹配 target 表仍然校验错误。
- `target` 不被当作 domain。
- `default_components` 的 `ref` 在合并后校验。
- defaults.toml 包名校验、缺少文件、target 过滤。
- sticky：已有 `state.deps` 不吃新默认；新槽吃默认；`--reset` 重新计算。
- 版本线：自动过滤平台不支持的线；明确选择报错；`Single` 跳过。
- Recipe `PLATFORM` 只检查最终图；未使用的依赖不报错。
- 工具 `PLATFORM` 只在实际使用时检查。
- warning / error 的来源区分。

集成测试：

- 宿主 x86_64 Linux 上 `cargo run -- install php@8.5` 仍能通过；
- 用测试用 `PlatformContext` 模拟 aarch64，验证 defaults 过滤和 `simd` 行为；
- `cargo run -- audit php@8.5` 通过；
- `cargo run -- plan php@8.5 --json` 输出不因平台字段变化而破坏。

## 9. 验收

```bash
cargo fmt --all
cargo test --workspace
cargo clippy --workspace --all-targets -- -D warnings
cargo build --workspace --release

cargo run -- audit php@8.5
cargo run -- install php@8.5
cargo run -- list php@8.5 --installed
cargo run -- plan php@8.5 --json
```

另外验证：

- `defaults.toml` 在 x86_64 上给 `libjpeg-turbo` 加 `simd`；
- 去掉 `[dep_features]` 后已有项目不因默认值变化重编；
- `--reset` 后重新应用默认值；
- 非匹配 target 表写错 section 时加载失败。

## 10. 落地后同步的文档

- `docs/design/CONTRACT.md`：Bundle 字段、target 表、合并规则、`dep_features`。
- `docs/design/FEATURES.md`：默认值来源、全局 defaults 和系列 Bundle 的分工、
   capability 与 policy 的边界、warning / error 规则。
- `docs/design/ADD-RECIPE.md`：`PLATFORM`、`LINES.platform`、
  `requires.platform`、defaults.toml。
- `docs/design/DESIGN.md`：平台模块、数据流、模块职责。
- `docs/design/PRODUCT.md`：domain 段的平台默认值。
- `docs/manual/USER.md`：默认 Feature、`--reset` 行为、平台错误信息。
- `docs/manual/RECIPES.md`：Recipe 平台声明和常见写法。
- `docs/agents/PLAYBOOK.md` / `docs/agents/VALIDATION.md`：用户 agent 修改
  recipes 时的平台条件和验收。
- 完成后把本文移到 `docs/history/completed/`，并更新 `docs/README.md` 索引。
