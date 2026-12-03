# phprt 全局 Bundle 与平台条件方案

状态：方案，未实现。本次只修改 Plan，不实现代码，不扩展 SPEC DSL、State sticky
或 scheme 导出。落地后按第 11 节同步现行文档；代码与本文冲突时以代码实际行为为准。

## 1. 目标与范围

本次解决三个问题：

1. **全局 Bundle**：定义跨产品、跨系列共享的默认配置，明确它和产品系列 Bundle
   的分工、合并顺序、重复声明规则。
2. **平台上下文**：区分 Target Platform 和 OS Environment，用同一份上下文完成
   Bundle、版本线、Recipe、Resolver 的平台判断。
3. **平台条件**：继续用 Cargo 风格 `cfg(...)` 表达条件，用 `cargo-platform`
   解析和匹配，不自己设计 DSL。

本次不做：

- 不实现 State sticky、`state.deps.features` 持久化、`--reset` / `--reinstall`
  的默认值行为。
- 不修改 State 数据结构，不记录平台快照。
- 不导出 scheme 依赖 Feature。
- 不做交叉编译、容器发行版探测、版本范围比较。
- 不引入新的依赖管理机制或 SPEC DSL。

## 2. 文件组织：全局 Bundle 与产品系列 Bundle

### 2.1 唯一文件组织

只保留两层 Bundle：

| 层 | 文件 | 作用 |
| --- | --- | --- |
| 全局 Bundle | `recipes/defaults.toml` | 跨产品、跨系列共享的依赖默认值 |
| 产品系列 Bundle | `recipes/bundles/<产品>/<系列>.toml` | 单个产品系列的完整默认策略 |

决定：**`recipes/defaults.toml` 就是全局 Bundle，不再新增第二套全局默认文件或
`src/defaults.rs`。**

理由：

- 它已经是唯一的全局层；再建 `bundles/_global.toml` 或另一套 defaults 机制只会
  产生功能重叠。
- 文件已经按“全局默认”命名，保留路径可以避免无意义的改名和引用迁移。
- 本次要做的是把它的**职责和配置范围定义完整**，不是只换名字。

### 2.2 两层职责

| 层 | 负责 | 不负责 |
| --- | --- | --- |
| 全局 Bundle | `deps`、`dep_features`，以及它们的平台条件 | 产品身份、组件版本线、产品 Feature、组件预设、默认组件、产品 domain |
| 产品系列 Bundle | 组件版本线、产品 `features`、`deps` 覆盖、`dep_features`、`component_presets`、`default_components`、产品 domain 默认值，以及这些字段允许的平台条件 | 跨产品共享的全局默认 |

关键边界：

- 组件、默认组件、产品 Feature、domain 都是产品维度的，不能放进全局 Bundle。
  否则每个产品都要先过滤一遍“这个名字在当前产品里存不存在”，会重新变成一套
  隐式的产品配置机制。
- 全局 Bundle 只处理**依赖维度**的默认值，这是真正跨产品共享的部分。

### 2.3 全局 Bundle 支持的配置

`recipes/defaults.toml` 只允许：

- `[deps]`：依赖槽 -> 默认版本线，值支持 `线` 或 `包@线`。
- `[dep_features]`：具体包名 -> 默认 Feature 列表。
- `[target.<triple>]` / `[target.'cfg(...)']` 下的 `deps` 和 `dep_features`。

不允许：

- `product`
- 顶层组件版本线（如 `swoole = "6.2"`）
- `features`
- `component_presets`
- `default_components`
- 产品 domain 段（`sapi`、`thread_safety`、`modules` 等）

语义：

- `[deps]` 是**候选默认线**，只在当前产品的依赖图已经需要这个槽时生效；
  不会因为全局写了某个槽就把它引入依赖图。
- `[dep_features]` 只对已经绑定的依赖生效，不会自动引入依赖。
- 全局 `[deps]` 的 key 是依赖槽名；`[dep_features]` 的 key 是具体包名。
  两者职责不同，索引方式也不同，文档和错误信息必须写清楚。
- 全局 Bundle 缺失时按空配置处理：不报错、不警告，产品系列 Bundle 可以独立工作。

示例：

```toml
# 全局依赖默认线；只有当前产品需要这个槽时才使用
[deps]
openssl = "3.5"

# 全局依赖 Feature；只对已经绑定的包生效
[dep_features]
libjpeg-turbo = ["simd"]

# Fedora 上给依赖加默认 Feature
[target.'cfg(all(target_os = "linux", distro = "fedora"))'.dep_features]
libjpeg-turbo = ["simd"]
```

### 2.4 产品系列 Bundle 支持的配置

保留现有字段，并增加 `dep_features`：

- 顶层：有独立版本线的组件 -> 默认线。
- `features`：产品 Feature 默认值。
- `[deps]`：依赖槽 -> 默认线。
- `[dep_features]`：依赖槽 -> 默认 Feature；key 和 `[deps]` 一致。
- `[component_presets]`、`[default_components]`。
- 产品 domain 段，如 `[sapi]`、`[thread_safety]`、`[modules]`。

`[target...]` 只允许作用于：

- `deps`
- `dep_features`
- `default_components`
- 产品 domain 段

暂不允许作用于：

- 顶层组件版本线
- `features`
- `component_presets`
- `product`

## 3. 合并顺序与规则

### 3.1 层顺序

```text
1. 全局 Bundle 基础配置
2. 全局 Bundle 中匹配当前平台的条件表
3. 产品系列 Bundle 基础配置
4. 产品系列 Bundle 中匹配当前平台的条件表
5. EffectiveBundle
```

后层覆盖前层的标量和 Map；集合始终并集。平台条件只在各自层内生效。

### 3.2 字段规则

| 配置 | 同层：基础 + 平台 | 同层：多个匹配平台表 | 跨层：全局 -> 系列 |
| --- | --- | --- | --- |
| `deps.<槽>` | 平台值覆盖基础值 | 不同值冲突 | 系列覆盖全局 |
| `dep_features` | 并集 | 并集 | 并集 |
| `default_components.<组件>` | 按字段合并 | 标量冲突，集合并集 | 只允许系列 |
| `sapi` / `modules` 的 `default` | 并集 | 并集 | 只允许系列 |
| `thread_safety.default` | 平台值覆盖基础值 | 不同值冲突 | 只允许系列 |

补充：

- 不依赖 TOML 声明顺序。
- 同一层内多个平台条件同时命中时，集合去重合并；标量出现多个不同值时报错，
  错误必须列出每个值来自哪个平台表达式。
- 跨层重复声明时，产品系列是产品自己的权威配置：
  - `deps`：系列值覆盖全局值；即使全局平台表更具体，也以系列为准。
  - `dep_features`：并集；如果同一 Feature 同时来自全局和系列，错误策略按
    系列“明确要求”处理（见第 7 节）。
  - 其他字段：全局 Bundle 不允许声明，因此不存在跨层冲突。

### 3.3 全局 `deps` 的生效时机

全局 `[deps]` 是候选默认线，不是“给所有产品加槽”。实现规则：

- 只有当前产品的依赖图已经需要该槽时才考虑全局默认。
- 产品系列 Bundle、CLI、state 已指定该槽时，全局值不参与。
- 全局值必须满足当前产品 / 组件对这条槽的兼容约束；不满足时报错，并在错误里
  指出“来自全局 Bundle”，要求在产品系列 Bundle 覆盖或修正全局默认。
- 全局 Bundle 里写了当前产品不用的槽时，校验槽名存在即可，不绑定、不报错。

这样全局 Bundle 可以共享 OpenSSL 等常见依赖的默认线，同时不会把 PHP 专用的
依赖槽带到 nginx 的依赖图里。

### 3.4 `default_components` 的字段合并

只在产品系列 Bundle 内使用。基础项和平台项同名时：

- `ref`：
  - 两边都没写：不设置。
  - 只有一边写：采用写的值。
  - 两边都写且不同：冲突。
- `mode`：
  - 平台值覆盖基础值。
  - 多个匹配平台表给出不同值：冲突。
- `features`：并集。
- `deps`：按依赖名合并，每个依赖的 Feature 列表并集。
- 合并后仍执行现有规则：`ref` 不能和 `features` / `deps` 同时出现；
  `ref` 必须指向 `component_presets.<同名组件>`。

### 3.5 Domain 的字段合并

Domain 是产品专属能力，不做通用递归合并。合并语义由 domain 模块按字段声明。

第一版只定义现有 Bundle 字段：

- `sapi.default`：列表并集。
- `modules.default`：列表并集。
- `thread_safety.default`：平台值覆盖基础值；多个匹配平台表不同值冲突。

规则：

- 只有 domain 模块声明“允许平台覆盖”的字段才能出现在 target 表。
- 未声明合并语义的字段不开放平台覆盖，避免默认递归把数组、标量或嵌套表
  合错。
- 以后 domain 增加新字段时，必须在对应 domain 模块里明确：基础值、平台值、
  多个匹配平台值分别怎么处理，再允许写进 Bundle。
- Domain 段名必须来自产品 Recipe 的 `TARGET.domain`；非匹配的 target 表也要校验。

### 3.6 解析和校验

- `target` 是保留字，不能落入产品 domain 的兜底分支。
- 顶层 `[default_components]` 的“必须放在文件最后”改成：
  “顶层裸组件线必须在第一个表头之前；`[default_components]` 后面可以跟
  `[target...]` 表。”
- 所有 `[target...]` 表都要解析和校验，即使当前平台不匹配。不匹配的表只跳过合并，
  不能跳过语法、section、key、ref、domain 段名校验。
- 合并完成后再校验 `ref`，避免 target 表引用顶层 preset 时误报。
- `[targets]` 仍按旧规则提示改名为 `[sapi]`；平台条件用 `[target.'cfg(...)']`。

## 4. 平台上下文

平台信息分两层，不能混用。

### 4.1 Target Platform

来源：`build.rs` 读取 Cargo 为当前构建目标提供的：

- `TARGET`：目标 triple，如 `x86_64-unknown-linux-gnu`。
- `CARGO_CFG_TARGET_ARCH` / `OS` / `FAMILY` / `ENV` / `VENDOR` /
  `ENDIAN` / `POINTER_WIDTH`。
- `CARGO_CFG_UNIX` / `CARGO_CFG_WINDOWS`。

用于判断：

- 架构
- 操作系统
- ABI / env
- unix / windows
- endian / pointer width

`[target.<triple>]` 使用 `cargo_platform::Platform::Name`，只做精确 triple 匹配。

### 4.2 OS Environment

来源：`/etc/os-release`。识别：

- `ID` -> distribution ID，如 `fedora`、`debian`、`ubuntu`。
- `VERSION_ID` -> 发行版版本，如 `43`、`12`。
- `ID_LIKE` -> 兼容家族 token，如 `rhel`、`debian`。

使用方式：

- 复用 `src/host_commands.rs` 已有的 `/etc/os-release` 读取和解析基础；
  建议抽出共享的 `OsRelease` 读取函数，`host_commands` 继续负责包管理器识别，
  platform 负责发行版身份。
- **不能把包管理器类型当作发行版身份。** `Pm::Apt` 不等于 `debian` 或 `ubuntu`；
  `Pm::Dnf` 不等于 `fedora`。发行版条件只读 `ID` / `VERSION_ID` / `ID_LIKE`。
- `ID_LIKE` 按 token 匹配，不做字符串包含匹配。

条件键：

```text
distro          = ID
distro_version  = VERSION_ID
distro_like     = ID_LIKE 的一个 token
```

这些是 phprt 在 Bundle 作用域扩展的 `cfg` 键，仍然使用 `cargo-platform` 的
`cfg(...)` 语法，不是另一套 DSL。

限制：

- `VERSION_ID` 只做字符串相等，不支持 `>=` / `<` 等范围比较。需要范围时另做，
  不要假装 `cargo-platform` 支持。
- `/etc/os-release` 缺失或 `ID` 为空时，如果配置使用了发行版条件，直接报错，
  不能把“识别不出”当成“不匹配”继续走基础配置。
- 条件用到 `distro_version` 或 `distro_like`，但 `VERSION_ID` / `ID_LIKE` 缺失时，
  同样报错，不能静默不匹配。
- `--image` / `--instance` 场景下，第一版不读取容器发行版。只要 Bundle 或全局
  Bundle 使用了发行版条件，就明确报错：当前构建环境不支持发行版条件。没有发行版
  条件时，Target Platform 条件仍然可用。
- 以后从容器获取发行版信息后，再把 OS Environment 接进 OCI 流程；不能先用宿主
  发行版代替容器发行版匹配。

### 4.3 条件作用域

| 作用域 | 允许的键 |
| --- | --- |
| Recipe（`PLATFORM`、`LINES.platform`、`requires.platform`） | Target Platform 键 + `unix` / `windows` |
| 全局 Bundle / 产品系列 Bundle 的 `[target...]` | Target Platform 键 + `unix` / `windows` + `distro` / `distro_version` / `distro_like` |

Recipe 只声明上游软件的平台能力，不声明发行版差异。发行版差异放在 Bundle 默认值、
依赖线或现有 `ctx["host"]` 里，避免 Recipe 变成发行版配置文件。

允许的 Target Platform 键：

```text
target_arch
target_os
target_family
target_env
target_vendor
target_endian
target_pointer_width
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

`cargo-platform` 只负责语法，key 白名单由 phprt 检查。

### 4.4 创建和传递

- `main` 在解析出 `recipes` 路径后、加载 Bundle 前创建唯一一份 `PlatformContext`。
- `PlatformContext` 包含：
  - `target`：triple + cfg 列表；
  - `env`：发行版 ID / VERSION_ID / ID_LIKE / 是否识别成功。
- 构建环境是宿主还是 OCI 由 Bundle 加载参数单独传入，只用来限制发行版条件；
  不参与 Target Platform 判断。
- 同一份上下文传给 Bundle 加载、`bind::resolve`、`recipe::load_targets`、
  `plan::resolve`、`feature_available`。
- `buildenv::maybe_forward` 和 `run_body` 使用同一份上下文；容器内重新执行的进程
  重新创建自己的上下文，但不得用宿主发行版代替容器发行版。
- 不允许各模块自己读 `/etc/os-release`、自己跑 `uname`、自己猜 arch。

## 5. Recipe 平台能力与检查时机

保留三层声明：

| 声明位置 | 作用范围 |
| --- | --- |
| 顶层 `PLATFORM` | 整个 Recipe |
| `LINES.<line>.platform` | 指定版本线 |
| `Feature.requires.platform` | 指定 Feature |

检查时机：

| 对象 | 时机 |
| --- | --- |
| 产品 Recipe `PLATFORM` | 产品 Recipe 加载阶段；产品是最终根节点 |
| 组件 / 依赖 Recipe `PLATFORM` | `plan::resolve` 检查最终依赖图节点 |
| `LINES.<line>.platform` | `bind::resolve` 选线阶段 |
| `Feature.requires.platform` | `feature_available` |
| 工具 Recipe `PLATFORM` | 工具实际被解析使用时 |

规则：

- `RecipeMeta` 必须在 `bind::resolve` 之前提供：
  - 顶层 `PLATFORM`；
  - 每条 `LINES.<line>.platform`；
  - 产品 `TARGET.domain` 的段名，供 Bundle 校验。
- `bind::resolve` 先于 `load_targets` 执行，所以版本线平台过滤不能等 Registry。
- 自动选线时，先排除平台不支持的版本线，再做候选交集和选择。
- CLI、State、产品系列 Bundle `[deps]`、全局 Bundle `[deps]` 明确指定或提供的线，
  如果平台不支持，直接报错，不静默换线。
- 组件 / 依赖 Recipe 只有在进入最终依赖图时才检查 `PLATFORM`。`load_targets`
  会加载被绑定但未被引用的依赖，不能在这里统一报平台错误。
- 未使用的 Recipe 不因为被加载而失败。

## 6. 加载、合并与传递流程

```text
main
 │
 ├── 创建 PlatformContext（Target + OS Environment）
 │
 ├── 加载 Catalog / RecipeMeta
 │      └── 读出 PLATFORM、LINES.platform、产品 domain 段名
 │
 ├── 加载全局 Bundle（recipes/defaults.toml，可缺失）
 │      └── 按平台过滤 target 表，合并 deps / dep_features
 │
 ├── 加载产品系列 Bundle
 │      └── 按平台过滤 target 表，合并 deps / dep_features /
 │          default_components / domain
 │
 ├── 合并成 EffectiveBundle
 │      └── 全局依赖默认 + 系列覆盖
 │
 ├── bind::resolve
 │      └── 使用 EffectiveBundle 和 PlatformContext 过滤可用版本线
 │
 ├── recipe::load_targets
 │      └── 使用同一份 PlatformContext，写入 Registry 和 Target
 │
 └── plan::resolve
        └── 检查最终依赖图中的 Recipe 平台能力
```

`EffectiveBundle` 是后续流程唯一使用的 Bundle 视图，包含：

- `component_lines`
- `features`
- `dep_lines`（全局 + 系列合并后的默认线）
- `dep_features`
- `component_presets`
- `default_components`
- `domain`

产品系列 Bundle 的 `[dep_features]` 和全局 Bundle 的 `[dep_features]` 在这一步
仍然保留来源信息，供第 7 节区分 warning / error。

`buildenv::seed_default_components` 必须使用同一个 `EffectiveBundle`，不能自己
重新加载一遍系列 Bundle；否则 `--image` 和普通安装会 seed 出不同默认组件。

## 7. 默认 Feature 的来源和错误策略

本次只定义来源、合并和错误策略，不定义持久化。

| 来源 | 性质 | 不可用时 |
| --- | --- | --- |
| 全局 Bundle `dep_features` | 推荐 | warning，跳过 |
| 产品系列 Bundle `dep_features` | 系列明确要求 | 报错 |
| CLI / 用户已有选择 | 用户明确选择 | 报错 |

索引方式：

- 全局 Bundle：具体包名 -> Feature 列表。
- 产品系列 Bundle：依赖槽名 -> Feature 列表。
- 应用时通过 bindings 的 `package` 字段把包名映射到当前槽。

合并：

- 全局和系列的 Feature 列表按集合合并、去重。
- 同一个 Feature 同时来自全局和系列时，按系列的明确要求处理：不可用就报错。
- 只对已经绑定、进入依赖图的依赖生效；未绑定的包名/槽名不产生 Feature。
- Feature 是否存在、平台是否支持、`requires.commands` 是否满足，由 Recipe 和
  `feature_available` 判断。

不在本次范围：

- 已有依赖不重新应用默认 Feature。
- 新增依赖才应用默认 Feature。
- `--reset` / `--reinstall` 的默认值行为。
- `state.deps.features` 的持久化策略。
- scheme 导出依赖 Feature。

本次不改 `state.json` 结构，也不新增平台字段；现有 `state.deps.features` 的合并
逻辑保持现状，sticky 作为独立事项后续设计。

## 8. 代码职责

| 文件 | 职责 |
| --- | --- |
| `build.rs` | 生成 Target Platform 的 triple 和 cfg 列表 |
| `src/platform.rs` | `PlatformContext`、OS Release 读取、条件作用域、解析/匹配、错误格式 |
| `src/host_commands.rs` | 保留包管理器识别和包名映射；复用共享的 OS Release 解析，不把 `Pm` 当发行版 |
| `src/bundle.rs` | 全局 Bundle 和产品系列 Bundle 的加载、target 表解析、平台过滤、层合并、校验 |
| `src/recipe.rs` | `PLATFORM`、`LINES.platform`、`requires.platform`、产品 domain 段名、`Target` / `Registry` 平台字段 |
| `src/bind.rs` | 接收 `PlatformContext` 和 `EffectiveBundle`；过滤版本线；处理全局 `deps` 的候选默认 |
| `src/plan.rs` | 检查最终依赖图节点的 Recipe `PLATFORM` |
| `src/main.rs` | 只创建一次 `PlatformContext`；按第 6 节加载/合并 Bundle；传给 bind / load_targets / plan |
| `src/buildenv.rs` | `maybe_forward` 和 `seed_default_components` 复用同一份上下文和 `EffectiveBundle`；OCI 下拒绝发行版条件 |
| `src/audit.rs` | 使用平台上下文检查 Feature 可用性，展示 `requires.platform` |
| `Cargo.toml` | 引入 `cargo-platform`；补 `rust-version` |

明确不做：

- 不新增 `src/defaults.rs`；全局 Bundle 由 `src/bundle.rs` 处理。
- 不修改 `src/state.rs`。
- 不修改 `src/marker.rs` 的 scheme 导出。
- 不增加新的 CLI 参数。

## 9. 测试

单元测试：

- Target Platform：`cfg(...)` 语法、key 白名单、`unix` / `windows`、named triple。
- OS Environment：ID / VERSION_ID / ID_LIKE 解析；包管理器不等于发行版；
  未知发行版 + 发行版条件报错；OCI + 发行版条件报错。
- 作用域：Recipe 使用发行版键报错；Bundle 使用发行版键允许。
- 全局 Bundle：缺失时为空；`deps` 只在需要时生效；`dep_features` 包名索引；
  target 表过滤。
- 产品系列 Bundle：`dep_features` 槽名索引；target 表合并。
- 层合并：全局 -> 系列覆盖；`deps` 系列覆盖全局；`dep_features` 并集；
  同层多个平台表标量冲突、集合去重。
- `default_components`：`ref` / `mode` / `features` / `deps` 的合并规则。
- Domain：`sapi` / `modules` 列表并集；`thread_safety` 标量覆盖和冲突；
  未声明字段不开放平台覆盖。
- 非匹配 target 表仍校验 section、key、ref、domain 段名。
- `target` 不被当作 domain。
- 版本线：自动过滤平台不支持的线；明确选择报错；`Source::Single` 跳过。
- Recipe `PLATFORM`：只检查最终图；未使用依赖不报错；工具只在实际使用时检查。
- 默认 Feature：全局不可用 warning；系列不可用 error；CLI/state 不可用 error。

集成测试：

- 宿主 x86_64 Linux 上 `install php@8.5`、`audit php@8.5`、`plan php@8.5 --json`
  仍能通过。
- 用测试用 `PlatformContext` 模拟 aarch64，验证版本线过滤和默认 Feature。
- 用临时全局 Bundle 验证全局 `deps` 不会把未使用的槽带入依赖图。

## 10. 验收

```bash
cargo fmt --all
cargo test --workspace
cargo clippy --workspace --all-targets -- -D warnings
cargo build --workspace --release

cargo run -- audit php@8.5
cargo run -- install php@8.5
cargo run -- plan php@8.5 --json
```

另外验证：

- 删除 `recipes/defaults.toml` 后普通安装仍能工作。
- 全局 Bundle 写未知 section / key 时加载失败。
- 产品系列 Bundle 的 target 表写未知 domain 段时加载失败。
- 平台不匹配的版本线不会被自动选中；明确指定时报错。

## 11. 落地后同步的文档

- `docs/design/CONTRACT.md`：全局 Bundle、产品系列 Bundle、`dep_features`、
  target 表、合并规则。
- `docs/design/FEATURES.md`：默认值来源、全局和系列的分工、warning / error 策略、
  平台条件作用域。
- `docs/design/ADD-RECIPE.md`：`PLATFORM`、`LINES.platform`、
  `requires.platform`、全局 Bundle。
- `docs/design/DESIGN.md`：PlatformContext、加载/合并流程、模块职责。
- `docs/design/PRODUCT.md`：domain 字段的平台覆盖规则。
- `docs/manual/USER.md`：平台错误信息、默认 Feature、全局 Bundle 行为。
- `docs/manual/RECIPES.md`：Recipe 平台声明、全局/系列 Bundle 常见写法。
- `docs/agents/PLAYBOOK.md` / `docs/agents/VALIDATION.md`：用户 agent 修改
  recipes 时的平台条件和验收。
- 完成后把本文移到 `docs/history/completed/`，并更新 `docs/README.md` 索引。
