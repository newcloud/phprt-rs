# Strip 安装策略与产物处理

状态：已完成（2026-12-22，commit 1e1c526）。仅作历史；现行行为见
[manual/USER.md](../../manual/USER.md)、[design/CONTRACT.md](../../design/CONTRACT.md)、
[design/PRODUCT.md](../../design/PRODUCT.md) 和 [design/DESIGN.md](../../design/DESIGN.md)。

## 1. 目标

给 phprt 增加两个相互独立的 Strip 策略：

1. **Build Environment Strip**：作用于 phprt 管理的 Dep 和 Tool。
2. **Product Strip**：作用于 Product、Builtin Extensions 和 External Extensions。

Strip 不属于 Recipe Build Flow。Recipe 不声明 Strip 字段，不要求 Recipe 自己调用
`strip`。Platform Bundle 提供 Build Environment Strip 的配置，并作为 Product Strip
的默认值；Product Bundle 可以按字段覆盖。CLI 只覆盖两个范围的 `enabled`，Rust Core
根据最终产物类型和实际使用的 Strip 工具选择对应参数并执行。

核心原则：

- **Strip 是安装实例持续采用的构建策略**，不是一次命令的临时动作。
- 两个范围分别配置、分别保存、分别传递，不合并成一个全局开关。
- Platform 向 Product 传播的是默认配置值，不是 Bundle 父子继承关系。
- 不同 Strip 工具使用各自的参数分组，不做参数转换或跨分组回退。
- Strip 会改变产物内容，因此必须进入对应产物的构建身份。
- Strip 是 Core 统一管理的产物收尾处理，不进入 Recipe，也不由 Recipe 执行。

## 2. 两个独立范围（模型 A）

### 2.1 Build Environment Strip

配置位置：Platform Bundle。

```toml
[build_environment.strip]
enabled = true

# GNU Binutils strip
[build_environment.strip.gnu]
executable_args = "--strip-unneeded"
shared_library_args = "--strip-unneeded"
static_library_args = "--strip-debug"
```

说明：

- `build_environment.strip.enabled` 控制基础构建环境是否执行 Strip。
- `gnu` 分组表示 GNU Binutils `strip` 的参数配置；每种工具直接声明自己的实际
  命令行参数，不引入参数抽象。
- 当前只支持 GNU Binutils `strip`，只定义 `gnu` 分组，不支持 LLVM `llvm-strip`。
- 工具类型由 Core 运行时检测，不写死在 Bundle 配置中。
- Bundle 不增加额外的工具选择字段；当前实现固定使用 GNU 工具并读取 `gnu` 分组。

作用范围：

- phprt 自行构建和管理的 Dep。
- phprt 自行构建和管理的 Tool。
- Dep / Tool 安装前缀里的可执行文件、共享库、静态库。

不作用范围：

- 系统已经提供、由 phprt 直接使用的 Tool。
- Product。
- Product 的 Extensions。

Dep 和 Tool 共用同一套 Build Environment Strip 策略，不分别增加配置。

同时，`[build_environment.strip]` 也是 Product Strip 的默认配置来源；Product 没有
声明自己的 Strip 配置时直接使用它，见 §2.3。

### 2.2 Product Strip

配置位置：Product Bundle，使用独立的产品级入口：

```toml
[product_build.strip]
enabled = true

[product_build.strip.gnu]
executable_args = "--strip-debug"
shared_library_args = "--strip-debug"
static_library_args = "--strip-debug"
```

`product_build.strip` 明确表示只影响当前 Product 及其所属组件：

- Product 本身。
- Builtin Extensions。
- 后续由 phprt 管理安装的 External Extensions。
- 安装树里的运行时库（包括 `deploy_libs` 复制进来的 `.so`）和静态库（如
  `libphp.a`）。

不作用范围：

- Dep。
- Tool。
- 系统库。

Product 不声明 `[product_build.strip]` 时，自动使用当前 Platform 的
`[build_environment.strip]` 默认配置。PHP、nginx、GreatSQL 等产品不需要重复声明相同
的 Strip 配置。

Product 声明时按字段覆盖 Platform 默认值：

- Product 未声明的字段继续使用 Platform 默认值。
- Product 声明的字段覆盖 Platform 对应字段。
- Product 的 `enabled` 可以独立覆盖 Platform 的默认启用状态。
- Product 的 `gnu` 分组内字段按字段覆盖 Platform 的 `gnu` 分组。
- Product 覆盖不会反向修改 Platform 配置。
- Product 覆盖不会改变 Dep 和 Tool 的 Build Environment Strip 策略。

Extension 不单独声明 Strip 策略，继承所属 Product 的有效 Product Strip 策略。
Extension 构建过程中使用的 Dep 仍然使用 Build Environment Strip，不继承 Product
Strip。

### 2.3 两个有效策略独立，Product 默认值由 Platform 传播

Build Environment Strip 和 Product Strip 是两个独立的有效策略，分别保存、分别
传递，不能混成一个全局开关。它们的关系是默认值传播：

- Build Environment Strip 的有效值只来自 Platform 的
  `[build_environment.strip]`（以及 CLI 对 `enabled` 的覆盖）。
- Product Strip 的有效值先取 Platform 的 `[build_environment.strip]` 默认值，再用
  Product 的 `[product_build.strip]` 做字段级覆盖，最后用 CLI 对 `enabled` 覆盖。
- 这里的配置传递只是默认值传播，不是 Bundle 继承，不建立 Platform Bundle 与
  Product Bundle 的父子关系。
- Product 的覆盖不会反向影响 Platform，也不会改变 Dep / Tool 的 Strip 策略。

## 3. Bundle 解析与字段

以当前 `src/bundle.rs` 的 `BundleLayers`、`GlobalBundle`、`ProductBundle`、
`EffectiveBundle`（`Bundle` 的别名）和现有合并流程为基础，不新建另一套配置解析。

### 3.1 解析位置

- Platform Bundle（`bundles/platform/*.toml`）由
  `BundleLayers::load_package_selected()` 读取，经 `parse_layer()` 按
  `BundleLayer::Global` 解析为 `GlobalBundle`。在这里增加
  `[build_environment.strip]` 的顶层字段 `build_environment`，解析成强类型
  Strip 配置字段。
- Product Bundle（`bundles/product/<产品>/*.toml`）由同一入口按
  `BundleLayer::Series` 解析为 `ProductBundle`；旧布局的
  `bundles/<产品>/defaults.toml` 按 `BundleLayer::Product` 解析，同样使用
  `ProductBundle` schema。两层都支持 `[product_build.strip]`，解析成强类型
  Strip 配置字段。
- `[target...]` 第一阶段不支持 Strip 配置；在 `parse_target()` 的字段白名单里
  明确拒绝，不把它当成 domain 表。
- `build.rs` 不直接读取 TOML，也不接收原始 `toml::Value`。Bundle 解析阶段完成
  字段校验并产出强类型配置，后续代码只读解析后的结构。
- 配置不能只放进 `domain` 留给后续模块解释；它和 `toolchain` 一样是 Bundle
  明确字段。

建议结构（名称可按现有命名习惯调整，但语义必须一致）：

```rust
// Bundle 解析结果：保留“是否声明”和声明了哪些字段，供字段级覆盖使用。
struct StripDeclaration {
    enabled: Option<bool>,
    gnu: Option<GnuStripParamsDeclaration>,
}

struct GnuStripParamsDeclaration {
    executable_args: Option<String>,
    shared_library_args: Option<String>,
    static_library_args: Option<String>,
}

// 合并后的有效策略：字段全部是具体值。
struct StripConfig {
    enabled: bool,
    gnu: GnuStripParams,
}

struct GnuStripParams {
    executable_args: String,
    shared_library_args: String,
    static_library_args: String,
}
```

`GlobalBundle` 增加 `build_environment_strip: Option<StripDeclaration>`，用于区分
“Platform 未声明”和“显式声明关闭/启用”；`ProductBundle` 增加
`product_build_strip: Option<StripDeclaration>`，以支持字段级覆盖。`Bundle`
（`EffectiveBundle`）保存两个已经解析好的有效值，例如
`build_environment_strip: StripConfig` 和 `product_strip: StripConfig`，供 CLI、
state 和构建流程直接使用。

合并流程沿用 `BundleLayers::effective()` 的现有顺序：

1. `Merged::apply_global()` 接收 Platform 的 `build_environment_strip`，同时作为
   Product Strip 的初始默认值。
2. `Merged::apply_layer()` 接收 Product / Series 的 `product_build_strip`，按字段
   覆盖当前 Product Strip；不修改 Build Environment Strip。
3. `Merged::finish()` 把最终两个策略写入 `Bundle`。

### 3.2 字段与默认值

两个配置入口使用相同的结构：一个 `enabled`，以及工具参数分组。当前只有 GNU
Binutils `strip` 的 `gnu` 分组，声明三种产物类型各自的命令行参数：

| 字段 | 含义 | 默认值 |
| --- | --- | --- |
| `enabled` | 是否执行 Strip | `false` |
| `gnu.executable_args` | 可执行文件使用的参数 | `--strip-unneeded` |
| `gnu.shared_library_args` | 共享库使用的参数 | `--strip-unneeded` |
| `gnu.static_library_args` | 静态库使用的参数 | `--strip-debug` |

工具分组：

| 实际使用工具 | 对应配置分组 |
| --- | --- |
| GNU Binutils `strip` | `strip.gnu` |

规则：

- Platform 未写 `[build_environment.strip]` 时，Build Environment Strip 关闭，
  Product Strip 的默认值也按关闭处理。
- 写了 `[build_environment.strip]` 但省略 `enabled` 时，`enabled` 默认 `false`。
- 写了 `enabled = true` 但没有写 `[*.strip.gnu]`，或写了 `gnu` 但省略其中参数时，
  使用该参数的默认值。
- Product 未写 `[product_build.strip]` 时，整个 Product Strip 继承 Platform 的
  `[build_environment.strip]` 有效配置。
- Product 写了 `[product_build.strip]` 时按字段覆盖 Platform 默认值：
  - `enabled` 未写时继续使用 Platform 的 `enabled`；写了则覆盖。
  - `gnu.executable_args` / `gnu.shared_library_args` /
    `gnu.static_library_args` 未写时分别继续使用 Platform 的对应字段；写了则
    覆盖。
  - Product 只写 `enabled = true`、Platform 未配置 `gnu` 时，`gnu` 参数使用
    上表默认值。
  - Product 覆盖只影响 Product Strip，不改变 Build Environment Strip。
- 当前只识别并执行 `gnu` 分组；出现未知工具分组（例如 `llvm`）必须明确报错，
  不能静默忽略。
- `[build_environment.strip]` 中未知字段、`[product_build.strip]` 中未知字段、
  `gnu` 中未知字段、类型错误（`enabled` 不是布尔、参数不是字符串）都在 Bundle
  解析阶段报错，错误信息带文件路径和字段路径。
- 参数值必须是字符串，按空白拆成多个参数；不经过 shell，不做变量展开。空字符串
  或只有空白视为非法配置，明确报错。
- 参数值是该工具的选项列表，不引入 Rust Enum 到参数的转换层。
- 当前支持的 GNU 选项是 `--strip-debug`、`--strip-unneeded`、`--strip-all`；
  写了当前 `strip` 不认识的选项直接报错，不静默忽略，也不自动替换。
- `[build_environment]` 只允许出现在 Platform Bundle，`[product_build]` 只允许出现
  在 Product / Series 层；写错层明确报错。
- 仓库内随发行版提供的 Bundle 使用上面的安全默认组合。用户在自己的 Bundle 里怎么
  填由用户负责，Core 只负责按字段执行和检查工具是否接受参数。

## 4. CLI

CLI 只覆盖两个范围的 `enabled`，不允许指定底层 GNU Strip 参数。

| 参数 | 作用范围 |
| --- | --- |
| `--strip` / `--no-strip` | Product、Builtin Extensions、External Extensions |
| `--strip-build-environment` / `--no-strip-build-environment` | Dep、phprt 管理的 Tool |

- `install`、`update`、`plan` 接受这两组参数。
- `add`、`remove` 不接受 Strip 参数；它们使用安装实例 `state.json` 里保存的策略。
- `plan` 只预览，不写 state。
- 两组开关相互独立；帮助文本必须写明各自作用范围，不能只写“启用/禁用 Strip”。
- `scheme` 导出的重建命令必须显式包含两组开关（`--strip`/`--no-strip` 与
  `--strip-build-environment`/`--no-strip-build-environment`），确保 state 中保存的
  Strip 策略可以被复制执行复现；`scheme --lock` 同样适用。

有效策略在 `main.rs` 中统一解析，不留给 `build.rs` 再解释 Bundle：

1. 先确定每个范围的基础配置：Build Environment Strip 取 Platform 的
   `[build_environment.strip]`；Product Strip 取 Platform 默认值再叠加 Product
   的 `[product_build.strip]` 字段级覆盖。
2. 有安装实例 `state.json` 且不是 `--reset` 时，优先使用 state 中保存的两个策略；
   后续命令没有传 Strip 参数时不重新读取 Bundle 默认值。
3. CLI 显式传入的 `--strip` / `--no-strip` 或
   `--strip-build-environment` / `--no-strip-build-environment` 只覆盖对应范围的
   `enabled`，参数分组继续沿用当前策略。
4. 把最终两个有效策略放进 `build::Options`，并在成功构建后写回 `state.json`。

## 5. state.json：保存安装实例的有效策略

### 5.1 结构

`ProjectState` 新增一个顶层字段 `strip`，不要放进已有的 `build` 字段；现有
`build` 已经用于 OCI 构建环境（`BuildState`）。

```json
{
  "strip": {
    "product": {
      "enabled": true,
      "tool": "gnu",
      "gnu": {
        "executable_args": "--strip-debug",
        "shared_library_args": "--strip-debug",
        "static_library_args": "--strip-debug"
      }
    },
    "build_environment": {
      "enabled": true,
      "tool": "gnu",
      "gnu": {
        "executable_args": "--strip-unneeded",
        "shared_library_args": "--strip-unneeded",
        "static_library_args": "--strip-debug"
      }
    }
  }
}
```

实际文件仍是 `.phprt/<安装目标>-<系列>/state.json`。字段名和序列化方式按现有
State 模型实现，旧 State 没有 `strip` 时按两个范围都关闭处理。每个范围保存实际选定
的 Strip 工具 `tool`（当前固定为 `gnu`）和对应的参数分组；当前只保存 `gnu` 分组。
`tool` 是实际执行工具的类型记录，不是 Bundle 的工具选择字段。

State 模型继续沿用现有版本迁移机制；当前 schema 版本为 12，本方案升级到 13，并补
v12 → v13 迁移。旧 `state.json` 缺少 `strip` 时不崩溃：已有安装实例按两个范围关闭
处理，尚未安装的 state（如旧版本 `add` 只写方案）按当前 Bundle 默认值解析。

`state.json` 始终保存两个范围的完整有效策略，包括 `enabled = false` 时的 `tool` 和
`gnu` 参数；这样后续命令只用 `--strip` / `--no-strip` 覆盖 `enabled` 时，原有参数
仍可沿用。

### 5.2 写入与读取

首次安装：

- Build Environment Strip：取 Platform Bundle 的
  `[build_environment.strip]`，再用 CLI 的 `enabled` 覆盖。
- Product Strip：先取 Platform Bundle 的 `[build_environment.strip]` 作为默认值，
  再用 Product Bundle 的 `[product_build.strip]` 做字段级覆盖，最后用 CLI 的
  `enabled` 覆盖。
- 构建成功后把两个有效策略写入 `state.json`；构建失败不写。

后续操作：

- `install` / `update` / `add` / `remove` 优先读取该实例 `state.json` 的 `strip`。
- 旧 State 缺少 `strip` 时：已有 `installed_version` 的实例按两个范围关闭处理；尚未
  安装的 state（`installed_version` 为空，例如旧版本 `add` 只写方案）按当前 Bundle
  默认值解析。`add` 在没有安装树时不补写 `strip`，由随后的 `install` 初始化。
- `--reinstall` 保留 state 中的 Strip 策略；切换 Platform Bundle 的
  `install --reinstall --platform-bundle ...` 也保留旧策略，不会自动读取新 Platform
  Bundle 的 Strip 配置。需要采用新 Bundle 配置时使用 `install --reset` 或显式
  CLI 覆盖。
- 后续命令没有传 Strip 参数时，不重新读取 Bundle 默认值。
- Bundle 后续变化不静默改变已经安装实例的 Strip 策略。
- `install --reset` 按当前 Bundle 和 CLI 重新解析，成功后覆盖 `state.json`；
  `reset_to_defaults()` 不应把旧的 `strip` 当作要保留的产品状态，否则 reset 后
  仍会沿用旧策略。
- `install --reinstall` 保留 state 里的 Strip 策略；CLI 显式传入时按 CLI 覆盖。
- `plan` 不写 state；有 state 时用 state 策略，CLI 显式值只用于本次预览。
- `add` 在没有安装树、只写方案的路径下不执行构建，也不修改已有 `strip`；实际
  构建成功后按本次有效策略更新。

显式覆盖：

- 后续 `install` / `update` 显式传入 Strip 参数时，视为对该安装实例策略的修改，
  构建成功后更新 `state.json`。
- 不允许同一个安装实例因为不同命令是否传参而形成隐式、不可追踪的策略差异。

## 6. 产物记录与构建身份

State 记录安装实例当前采用的策略；构建记录记录单个产物实际使用的策略和工具。
两者职责不同，不能互相替代。

### 6.1 Dep：`build.json`

Dep 继续使用现有 `build.rs` 的 `dep_record()` 生成 `build.json`，由
`write_dep_record()` 写入 `<opt>/<包名>-<版本>-<8 位 build_id>/build.json`。
`build.json` 增加 `strip` 段：

```json
{
  "strip": {
    "enabled": true,
    "executable_args": "--strip-unneeded",
    "shared_library_args": "--strip-unneeded",
    "static_library_args": "--strip-debug",
    "tool": "gnu"
  }
}
```

- 未启用时也写 `"enabled": false`，明确记录没有执行 Strip；不写参数和工具。
- 启用时记录实际参数和实际 Strip 工具（当前为 `gnu`）。
- `build.json` 的 sha256 就是 `build_id`，因此策略或工具类型变化会自然产生新的
  opt 条目；旧条目不会被错误复用。
- `build::plan()` / `plan_dep_variant()` / `dep_record()` 必须拿到本次有效的
  Build Environment Strip，把它写进构建记录；不能只修改 Tool 和 Product 的身份。
- Dep 的 Strip 在 `DepHandler::complete()` 中、所有安装命令成功之后、
  `write_dep_record()` 写入 `build.json` 之前执行；Strip 失败时不能写
  `build.json`，也不能让该 opt 条目被当作可用。
- 升级到带 Strip 的版本后，旧 `build.json` 没有 `strip` 段，会因此产生一次重编；
  这是把策略显式化并纳入构建身份的代价，接受这一点。

### 6.2 Tool：现有 `tool_signature()` 与 `.phprt-installed`

Tool 没有 `build.json`，继续使用现有 `build.rs` 的 `tool_signature()` 和 Tool
前缀里的 `.phprt-installed` 作为安装完成标记 / tool-sig。**不新增**
`.phprt-sig` 作为 Tool 构建记录。

- 将有效的 Build Environment Strip 策略和 Strip 工具类型（当前为 `gnu`）加入
  `tool_signature()` 的输入文本，使策略变化进入 Tool 签名，只重编实际使用该 Tool
  的节点。
- 关闭时同样把 `strip=off` 写入签名，避免“没有字段”和“显式关闭”混淆。
- Tool 工作目录现有的 `.phprt-sig` 是通用步骤签名，不是本次新增的 Tool 构建记录；
  保持现有工作目录重置和缓存机制不变。
- Tool 构建安装完成后、写入前缀 `.phprt-installed` 前执行 Build Environment
  Strip；Strip 成功后写入 `.phprt-installed`，失败时不写该标记并中止。
- 当前 `build::run()` 在 `phprt_build::run_with()` 之后循环写各 Tool 的
  `.phprt-installed`；实现时要把每个 Tool 的 Strip 放在写它自己的标记之前，不能
  在所有标记写完之后才补 Strip。

### 6.3 Product 和 Extension：`marker::inputs_digest_with_linker()`

Product 和 Extension 也没有 `build.json`。当前产品构建身份由
`marker::inputs_digest_with_linker()` 生成，写入产品完成标记 `.phprt-installed`
的 `inputs` 字段，并在 `marker::decide()` 中用于判断是否需要增量重编。

- 把有效的 Product Strip 策略（包括 `enabled`、工具类型 `gnu` 和各产物参数）纳入
  `marker::inputs_digest_with_linker()` 的输入文本，生成稳定的策略摘要；不依赖
  Bundle 原始 TOML 文本，也不把工具绝对路径写进去。
- 不能只在 `build.rs` 写 marker 时追加 Strip 参数。所有调用
  `marker::inputs_digest_with_linker()` 的入口必须使用同一套有效 Product Strip：
  - `main.rs` 中 `install` / `update` 的现场判定与预览输入；
  - `build.rs` 中构建成功后写最终 marker 的 `inputs`；
  - `main.rs` 中 `remove` 不重编时更新 marker 的 `inputs`；
  - `marker.rs` 内测试辅助入口 `inputs_digest()` 需要同步调整参数，保证测试与
    实际调用一致。
- 上述入口都从同一个已解析的有效 Product Strip 取值：安装 / 更新流程取本次
  state + CLI 解析结果，`remove` 取 state 保存的 Product Strip。避免构建时和后续
  状态检查使用不同的 `inputs`。
- Extension 不单独保存策略；Extension 继承所属 Product 的有效 Product Strip，
  其产物变化由所属 Product 的 marker / inputs 覆盖。
- 关闭时同样记录 `strip=off` 摘要，避免“没有字段”和“显式关闭”混淆。

### 6.4 记录原则

- 构建记录记录实际执行情况，不只记录 Bundle 声明值。
- Strip 未启用时明确记录未执行。
- Strip 已启用时记录实际参数和 Strip 工具类型（当前为 `gnu`）。
- 工具绝对路径只用于执行，不写入构建身份；身份只记录策略和工具类型，避免不同宿主
  路径造成无意义重编。
- 第一版不把 GNU `strip` 版本写入构建身份，原因见 §7.4。

## 7. Core 执行机制

Strip 由 Rust Core 的统一产物处理机制执行，不进入 Recipe Build Flow。

执行流程：

1. 根据构建对象确定策略来源：Dep / Tool 用 Build Environment Strip；Product /
   Extension 用 Product Strip。
2. 读取有效策略。
3. 判断 `enabled`。
4. 定位实际使用的 Strip 工具，确认工具类型。
5. 按实际工具选择对应配置分组（当前为 `gnu`）。
6. 扫描目标安装前缀，识别最终产物类型。
7. 按文件类型从该工具分组选择参数。
8. 检查参数兼容性，执行 Strip。
9. 验证执行结果。
10. 把实际策略和工具类型写入对应构建记录 / marker inputs。

### 7.1 处理范围

| 对象 | 是否处理 | 说明 |
| --- | --- | --- |
| Dep opt 条目 | 是 | 整个安装前缀 |
| phprt 管理的 Tool | 是 | Tool 安装前缀；系统 Tool 不处理 |
| Product 安装树 | 是 | 产品、fold 组件、standalone 组件、扩展、运行时库、静态库 |
| 构建工作区 / 源码目录 | 否 | 不是最终安装产物 |
| 下载缓存 / `backup-*` | 否 | 不是安装产物 |
| system 依赖 / 系统 Tool | 否 | 宿主机文件不属于本次安装输出 |

### 7.2 执行时机

| 场景 | 位置 |
| --- | --- |
| Dep | `DepHandler::complete()` 中，节点全部安装命令成功后、`write_dep_record()` 写 `build.json` 和提交 opt 条目前 |
| Tool | Tool 安装成功后、写前缀 `.phprt-installed` 前 |
| Product / Extension | `build::run()` 中所有构建命令、`deploy_libs()`、`actions::run()`（`post_install`）完成后，`verify()` 和最终 `marker::write()` 前 |
| `add` / `update` | 走同一条产品收尾流程；Strip 可重复执行 |
| `remove` 触发重编 | 走同一条产品收尾流程 |
| OCI 构建 | 在容器内执行，使用容器里的 GNU `strip` |

说明：

- Dep 的 `build.json` 和 opt 条目提交前必须已经完成 Strip；Strip 失败时
  `write_dep_record()` 不执行。
- Tool 的 `.phprt-installed` 只能在对应 Tool 的 Strip 成功后写入。
- Product 的 `deploy_libs()` 之后处理，是为了覆盖复制进 `lib/phprt` 并重写过
  rpath 的最终文件；`post_install`（`actions::run()`）之后处理，是为了覆盖安装后
  动作写进树的文件。`verify()` 看到的是最终产物。
- Extension 自身的产物使用 Product Strip；Extension 构建过程中依赖的 Dep 在更早
  的 Dep 步骤中已经使用 Build Environment Strip，两者不能混用。

### 7.3 文件类型判断

基于现有 `src/elf.rs` 和 goblin 实现，不重复手写 ELF 解析。现有 `elf.rs` 已用
goblin 读取 `DT_NEEDED` / `DT_SONAME` / `DT_RPATH` / `DT_RUNPATH`，可以在其上
补充或复用 goblin 的 ELF header / program header / dynamic 信息完成分类；新增的
`src/strip.rs` 负责扫描、分类调度和执行，不另写一套 ELF 解析器。

只处理目标前缀里的普通文件，不跟随符号链接。硬链接按路径逐个处理，不按 inode
去重（GNU `strip` 可能替换 inode，按 inode 跳过会导致其他硬链接路径残留未 Strip 内容）。
按文件内容判断，不按扩展名，也不按所在目录判断。

| 文件事实 | 处理 |
| --- | --- |
| 非 ELF、非 ar 普通文件（脚本、配置、ini、头文件、证书、文本） | 跳过 |
| ELF `ET_EXEC` | 使用 `executable_args` |
| ELF `ET_DYN` 且带 `PT_INTERP` 或 `DF_1_PIE` | 使用 `executable_args` |
| ELF `ET_DYN`，没有解释器 / PIE 标记 | 使用 `shared_library_args` |
| ELF `ET_REL`（`.o`、重定位对象） | 跳过 |
| 非 thin 的 ar 静态库（magic `!<arch>\n`） | 使用 `static_library_args` |
| thin archive（magic `!<thin>\n`） | 跳过 |
| 符号链接、目录、设备文件等 | 跳过 |

补充规则：

- ELF 必须保留 `.dynsym`、`.dynamic`、`DT_NEEDED` / `DT_SONAME` / `DT_RPATH` /
  `DT_RUNPATH`、`.note.gnu.build-id` 和其他 allocated note。
- 静态库不能直接当作 ELF 文件处理：先按 archive 识别，整份归档交给 GNU `strip`
  并使用 `static_library_args`，不解包成员逐个当 ELF 处理。默认 `--strip-debug`
  只删调试信息，保留符号表和 LTO 段，保证静态链接（`libphp.a`、`--static`）可用；
  用户把静态库参数覆盖为 `--strip-all` / `--strip-unneeded` 时可能破坏静态链接，
  由用户自行负责，验收只保证默认配置。
- 不处理 LTO 中间产物和 `.o`。
- 第一版不为了识别“已经 stripped”而引入复杂的符号表检查；允许 GNU `strip` 对已经
  处理过的文件执行无实质修改的处理，不把“没有可去除的符号”当作错误。
- 不生成 `.gnu_debuglink`，也不创建 debuginfo 目录；phprt 没有独立的 debuginfo 存储。
- 第一版不额外删除 `.comment` 和非 allocated `.note`；以后有实测收益再单独设计。
- 判定为需要处理的文件上执行失败时，带文件路径和 stderr 报错并中止，不能把该节点
  当作成功；跳过的文件不报错。
- 只扫描本次安装前缀，拒绝空路径、`/` 和越出允许前缀的路径。

### 7.4 GNU 工具识别、版本检测和参数兼容性

当前只支持 GNU Binutils `strip`，不支持 LLVM `llvm-strip`。宿主构建使用 PATH 里的
`strip`；OCI 构建使用容器里的 `strip`。执行前必须区分三件事：

1. **工具类型识别**：读取 `strip --version`（或等价版本输出），确认实际工具是
   GNU Binutils `strip`，不是 `llvm-strip` 或其他不兼容实现；不是 GNU 工具时明确
   报错。
2. **GNU Binutils 版本检测**：解析 GNU `strip` 的版本信息，用于运行时诊断和参数
   兼容性判断。第一版**不把工具版本写入** `state.json`、Dep `build.json`、Tool
   signature 或 Product marker inputs，也不把版本纳入构建身份。原因是：用户明确
   不需要记录这么细的版本；工具类型和有效参数已经能描述行为，避免宿主机 binutils
   小版本升级导致无意义的大面积重编。版本检测只用于确认工具可用和辅助参数检查，
   不扩展成通用 Toolchain 管理系统。
3. **配置参数兼容性检查**：按空白拆分参数，不经过 shell；校验每个参数是否是当前
   支持的 GNU `strip` 选项（第一版支持 `--strip-debug`、`--strip-unneeded`、
   `--strip-all`），空参数和未知选项明确报错，不静默忽略，不自动替换参数。实际
   GNU `strip` 不接受参数时同样中止构建。

其他：

- 当前只读取 `strip.gnu` 分组；未知工具分组在 Bundle 解析阶段报错。
- 宿主缺 `strip` 时沿用现有缺命令提示机制；容器里按现有包映射自动安装，需要补
  binutils / `strip` 的命令映射。
- 工具绝对路径只用于执行，不写入构建身份。

## 8. Strip 失败与旧状态处理

### 8.1 Product 旧完成标记失效

当前 `build::run()` 在整条流水线成功后最后才写 `.phprt-installed`，但增量重编
（`marker::Plan::Rebuild`）会在已有产品树上执行构建命令。如果构建或 Strip 中途失败，
旧 marker 仍然存在，会被误认为安装仍然完整。因此：

- 在**可能修改产品树之前**，必须先使旧的完成状态失效：删除目标安装树的
  `.phprt-installed` marker（或等价地让 `marker::site()` 不再看到旧
  `Complete`）。最稳妥的位置是 `build::run()` 开始执行任何会改动产品树的步骤之前；
  不能只在 `marker::write()` 失败时补救。
- 同样，`add` / `remove` 中直接修改已有安装树的路径，在修改前也要使旧 marker
  失效，再在操作成功后按现有逻辑写回 marker。
- Strip 过程中任何文件失败，都不能保留有效完成标记。
- 只有完整构建、`deploy_libs`、`post_install`、Strip、`verify` 和 `write_entry`
  全部成功后，才重新写入 `.phprt-installed` marker。
- `--reinstall` / `--reset` 仍沿用现有备份流程：旧树先改名为 `backup-*`，新树
  从零安装；备份目录不参与 Strip。

### 8.2 失败后的恢复

- **Dep**：Strip 失败时不写 `build.json`，该 opt 条目不提交。已写出的半成品前缀由
  下一次 `DepHandler::prepare()` 在 dep 锁内清理后重建；Strip 失败时还要确保
  dep session 被标记为失败，不能留下“步骤成功”的状态。
- **Tool**：Strip 失败时不写 `.phprt-installed`，中止构建。下一次构建按现有
  `tool_signature()` / 工作目录 `.phprt-sig` / 产物检查机制决定是否重建；对已经
  Strip 过的文件再次 Strip 允许作为无实质修改处理。
- **Product**：旧 marker 已失效，`marker::site()` 返回 `Interrupted`。下次
  `install` / `update` / 触发重编的 `add` / `remove` 按现有 `Plan::Continue` 或
  增量重编流程继续；已有 Dep 条目和 Tool 缓存按各自签名复用。重新执行 Strip 时，
  已处理过的文件允许再次被 GNU `strip` 处理，不需要回滚或精确记录哪些文件已处理。
- **Verify 失败**：发生在 Strip 之后时，同样不写 marker；下次继续构建并重新执行
  Strip 和 Verify。
- 第一版不要求 Strip 失败时回滚已修改的产品文件；通过“旧 marker 先失效 + 重跑
  可恢复”保证不会把半成品当作完成安装。

## 9. 后续 add / remove

### 9.1 add

`add` 不重新读取 Bundle 默认值，直接使用安装实例 `state.json`：

- 新增 Extension 使用 Product Strip。
- 构建过程中新增的 Dep 使用 Build Environment Strip。
- 新增的 phprt 管理 Tool 使用 Build Environment Strip。
- 系统 Tool 不处理。

已有 Dep 被复用时，按 `build.json` 的构建身份判断；Strip 策略或工具类型不一致时
不能直接复用。Tool 复用按现有 `tool_signature()` / `.phprt-installed` 机制判断。

### 9.2 remove

`remove` 通常只删除组件，不需要重新执行 Strip。它不能改变安装实例保存的 Strip
策略；如果 remove 过程涉及其他产物的重建或重新安装，仍从 `state.json` 读取策略。
`remove` 不重编但更新产品 marker 时，`marker::inputs_digest_with_linker()` 必须
使用 state 中保存的 Product Strip，与 install/update 使用的有效策略一致。

### 9.3 显式修改策略

`add` / `remove` 第一阶段不接受 Strip 参数。要修改已安装实例的策略，使用
`install` / `update` 的显式参数，成功后写回 `state.json`；或者用
`install --reset` 按当前 Bundle 重新解析。

## 10. 不在本次范围

- LLVM `llvm-strip`。
- Recipe 自定义 Strip Step。
- Extension 独立 Strip 配置。
- CLI 指定 GNU Strip 的具体参数。
- 通用 Toolchain 管理系统。
- 与 Strip 无关的构建流程重构。
- `.comment` / 非 allocated `.note` 清理。
- debuginfo 包、`.gnu_debuglink`、mini debuginfo。
- 为识别已 stripped 文件而引入复杂符号表分析。
- 工具版本进入构建身份。

## 11. 落地改动点

- `src/bundle.rs`：在 `parse_layer()` 中解析 Platform 的
  `[build_environment.strip]` 和 Product / Series 的 `[product_build.strip]`；
  增加强类型 Strip 配置结构；在 `GlobalBundle` / `ProductBundle` / `Bundle` 中
  保存声明值与两个有效策略；在 `validate_global_keys()` /
  `validate_declared_keys()` 或解析阶段完成字段、类型、未知工具分组校验；在
  `Merged::apply_global()` / `apply_layer()` / `finish()` 中做 Product 字段级覆盖。
- `src/state.rs`：新增按工具分组的 `StripPolicy` / `StripState` 和顶层 `strip`
  字段，按现有 schema 迁移机制处理旧 State 缺失字段；明确 `reset_to_defaults()`
  不保留旧 strip 策略。
- `src/main.rs`：为 `Install` / `Update` / `Plan` 增加两组 CLI 参数；统一解析两个
  有效策略；把 Product Strip 传给所有 `marker::inputs_digest_with_linker()` 调用
  （install/update 现场判定、remove 不重编 marker 更新）；把两个策略放进
  `build::Options`；构建成功后写 state；`plan` 只预览不写 state；在 `scheme` 与
  `marker::Scheme` 生成的命令行中追加两组显式 Strip 开关。
- `src/build.rs`：
  - `Options` 增加两个有效 Strip 策略字段；
  - `tool_signature()` 纳入 Build Environment Strip；
  - `dep_record()` 纳入 Build Environment Strip；`DepHandler::complete()` 在
    `write_dep_record()` 前执行 Dep Strip，失败不写 `build.json`；
  - `build::plan()` / `run()` 传递有效策略；Tool Strip 在写对应
    `.phprt-installed` 前执行；
  - Product Strip 放在 `deploy_libs()` 和 `actions::run()` 之后、`verify()` 前；
  - `build::run()` 在修改产品树前使旧 `.phprt-installed` marker 失效；
  - 最终 marker 的 `inputs` 使用有效 Product Strip。
- `src/marker.rs`：`inputs_digest_with_linker()` 增加 Product Strip 输入并生成
  稳定摘要；更新所有调用点和测试辅助函数。
- `src/elf.rs`：在现有 goblin 读取基础上补充或暴露 ELF 类型 / PIE 识别能力，
  供 `strip.rs` 复用，避免重复解析。
- 新增 `src/strip.rs`：GNU `strip` 定位、工具类型识别、GNU 版本检测、参数兼容性
  检查、前缀扫描、ELF / ar 分类、硬链接去重、执行和错误上报。
- `packages/images.toml`：容器缺命令映射补充 binutils / `strip`（如现有映射未覆盖）。

## 12. 验收

### 12.1 初次安装与 Platform 默认传递

Platform Bundle 配置：

```toml
[build_environment.strip]
enabled = true

[build_environment.strip.gnu]
executable_args = "--strip-unneeded"
shared_library_args = "--strip-unneeded"
static_library_args = "--strip-debug"
```

Product Bundle 不声明 `[product_build.strip]`：

- Product 及组件自动使用 Platform 的 Strip 默认配置。
- Dep 和 phprt 管理的 Tool 使用 Build Environment Strip。
- 两种有效策略写入 PHP `state.json`，Product 的 state 中包含从 Platform 传播来的
  `enabled` 和 `gnu` 参数。
- 各产物记录实际执行情况；Tool 使用现有 `.phprt-installed`，不新增 `.phprt-sig`
  构建记录文件。

### 12.2 Product 覆盖 Platform 默认值

Product Bundle 增加：

```toml
[product_build.strip]
enabled = false

[product_build.strip.gnu]
executable_args = "--strip-debug"
```

检查：

- Product 及组件不执行 Strip（`enabled` 被 Product 覆盖）。
- Product 未声明的 `shared_library_args` / `static_library_args` 继续使用 Platform
  默认值。
- Product 声明的 `executable_args` 覆盖 Platform 对应字段。
- Platform 配置和 Dep / Tool 的 Build Environment Strip 不被反向修改。
- 新安装实例按覆盖后的有效策略写入 state。

### 12.3 CLI 关闭 Product Strip

```bash
phprt install php@8.6 --no-strip
```

检查：

- PHP 和扩展不执行 Strip。
- 后续 `add` 继承关闭状态。
- Dep / Tool 仍按 Platform Bundle 的 Build Environment Strip 执行。

### 12.4 后续 add

```bash
phprt add php-redis
```

检查：

- 自动读取 PHP 的 `state.json`。
- Extension 继承 Product Strip。
- 新 Dep / Tool 继承 Build Environment Strip。
- 不重新读取 Bundle 默认值覆盖已有状态。

### 12.5 Bundle 变化

已安装 PHP 后修改 Platform 或 Product Bundle 的 Strip 默认值：

- 已安装实例的 state 不被静默修改。
- 后续 `add` 沿用原策略。
- `install --reset` 才按新 Bundle 重新解析。
- 新安装实例使用新 Bundle 默认值。

### 12.6 构建身份与调用一致性

分别改变：

- `enabled`。
- `executable_args`。
- `shared_library_args`。
- `static_library_args`。
- Strip 工具类型（`gnu`）。

检查：

- Dep `build.json` / `build_id` 变化，旧 opt 条目不被复用。
- Tool `tool_signature()` 变化，`.phprt-installed` 对应更新，不新增记录文件。
- Product marker 的 `inputs` 变化；`main.rs` 现场判定、`build.rs` 写 marker、
  `remove` 更新 marker 使用的 Product Strip 一致，不会出现构建后下一次检查误判。
- 只改变 GNU `strip` 版本（工具类型和参数不变）不改变构建身份。
- `scheme` / `scheme --lock` 导出的命令显式包含两组 Strip 开关，复制执行后保持
  state 中的策略。

### 12.7 文件类型与产物

- ELF 可执行文件、PIE、共享库分别命中对应参数。
- ELF `ET_REL`、`.o` 跳过。
- 静态库仍保留符号表，能完成静态链接（`libphp.a`、`--static`）；静态库按归档
  整体处理，不当作 ELF 处理。
- thin archive 跳过。
- 非 ELF、脚本、配置、头文件、证书不处理。
- 符号链接跳过；硬链接路径逐个处理，所有路径最终均为 Strip 后内容。
- 已 stripped 的文件再次执行收尾时允许被 GNU `strip` 无实质修改地处理，不要求
  复杂符号表检测。
- 处理后的 ELF 保留 `.dynsym`、动态段、SONAME、RPATH 和 `.note.gnu.build-id`。
- autoconf、cmake、script 三种 Flow 都走同一套收尾。
- OCI 构建使用容器内的 `strip`。

### 12.8 失败与恢复

- 使用当前 GNU `strip` 不支持的参数：明确报错，不静默跳过，不自动替换。
- 使用未知工具分组（如 `llvm`）：明确报错，不静默忽略。
- 参数为空、类型错误、字段写错层：Bundle 解析阶段报错。
- `strip` 执行失败：Dep 不写 `build.json`，Tool 不写 `.phprt-installed`，Product
  不写完成 marker；构建不标记成功。
- Product 增量重编在修改树前删除旧 `.phprt-installed`；中途失败后
  `marker::site()` 返回 `Interrupted`，重新运行可继续并重新执行 Strip / Verify。
- Verify 失败不写 marker，旧完成状态保持失效。
- 旧 State 没有 `strip` 字段：已有安装实例按两个范围关闭处理，尚未安装的 state 按
  Bundle 默认值解析，不崩溃；v12 → v13 迁移正确。
- `install --reset` 按当前 Bundle + CLI 重新解析 Strip；`install --reinstall` 保留旧
  Strip 策略；切换 Platform Bundle 时符合上述约定。
- `cargo fmt --all`、`cargo test --workspace`、
  `cargo clippy --workspace --all-targets -- -D warnings` 通过。

## 13. 文档同步

落地后更新：

- `docs/manual/USER.md`：两组 CLI 参数、Platform `[build_environment.strip]` 与
  Product `[product_build.strip]` 配置、默认值传播与字段级覆盖、state 生命周期、
  `--reset` 语义和重建行为。
- `docs/design/CONTRACT.md`：Bundle 字段、工具参数分组、两个独立有效策略、
  Dep `build.json` 字段。
- `docs/design/PRODUCT.md`：Product / Extension 的 marker `inputs`、安装收尾阶段。
- `docs/design/DESIGN.md`：Strip 执行器模块和安装输出流程。
- `docs/README.md`：把本文从“未实现方案”移到已完成索引或删除。
