# Plan：引入 Toolchain 体系，第一阶段实现 Linker 配置

状态：方案，未实现

落地后按本文 §12 的清单同步 `manual/`、`design/` 和
`docs/README.md`；文档与代码冲突时以代码实际行为为准。

## 目标

在 phprt 中引入 Toolchain 体系，把「支持哪些工具」和「这个工具怎么接入构建」
都写成数据，Rust 只保留机制：

- **能力表**（`recipes/toolchain.toml` 的 `[linkers.*]`）：支持哪些取值、在哪些平台
  可用、缺命令时探测哪个可执行文件。
- **接入声明**（同一个文件的 `[flow.<flow>.linker]`）：每种 Build Flow 用哪个 method
  把选中的实现接进去，参数是什么。
- **选择**（bundle 全局层 / `phprt.toml` / `--linker`）：只写一个取值。
- **消费**（Rust）：实现固定的几种 method，负责参数拼接位置、合并方式和冲突检测。

第一阶段只实现 Linker，取值是保留值 `system`，加上能力表里的 `bfd` 和 `mold`。

取值分三态：

| 取值 | Flow 处理 | 探测 / 缺命令 | 构建身份 |
| --- | --- | --- | --- |
| 未配置 | 不注入 | 不做 | 不记 |
| `system` | 不注入 | 不做 | 不记 |
| `bfd` / `mold` | 按 `[flow.*]` 注入 | 探测、缺命令、自动装包 | 记名字和注入声明 |

`system` 表示**不干预**：CMake 不加 `-D`，环境不加 `-fuse-ld=`，编译器驱动爱用哪个
用哪个。即使 `/usr/bin/ld` 经 alternatives 指向 `ld.bfd`，也不翻译成 `-fuse-ld=bfd`；
那会把「跟随发行版和编译器默认」变成「钉死 bfd」。

本次重点是：

1. 新增 `recipes/toolchain.toml`，把两个具名 Linker 和三种 Flow 的接入方式全部显式化。
2. 建立选择链路：bundle 全局默认 → `phprt.toml` → `--linker`。
3. 把选中的 Linker 结果传给现有三种 Build Flow。
4. `system` 和未配置时，构建流程、参数和指纹都保持不变。

Rust 里不再出现 Linker 名、`-fuse-ld=` 字面量、CMake 变量名和 CMake 版本号。

## 0. 现状对照

先明确现有代码里已经有什么，避免造出第二套平行概念。

| 概念 | 现有位置 | 本次怎么处理 |
| --- | --- | --- |
| recipes 能力数据 | `recipes/catalog.toml`、`recipes/images.toml` | 新增同级 `recipes/toolchain.toml` |
| bundle 默认 | `src/bundle.rs`，全局层白名单：`dep_build_type`、`[deps]`、`[dep_features]`、`[target...]` | 全局层白名单增加 `[toolchain]` |
| 项目配置 | `src/config.rs::Config`，`phprt.toml` 叠加 `phprt.local.toml` | 新增 `[toolchain] linker`，默认随 bundle 的 `system` |
| 命令行 | `src/main.rs::Cli` | 新增 `--linker`，加在会构建的子命令上 |
| recipe 的 `toolchain` | `src/toolchain.rs::Toolchain`，产品系列 recipe 里的 `toolchain(gcc=..., gxx=...)` | **保持不动**，仍表示 gcc / gxx 版本档位 |
| 编译器解析结果 | `src/toolchain.rs::Resolved`、`Checked` | 不合并 linker，避免把「编译器档位」和「链接器选择」绑死 |
| 构建入口携带 | `src/main.rs::Prepared.toolchain`、`src/build.rs::Options.toolchain` | 增加独立的 `Prepared.linker` / `Options.linker` |
| 构建环境 | `src/build.rs::build_env()`、`add_host_env()` | 产品 / 依赖 / 组件节点追加参数，Tool 节点不加 |
| Flow | `src/flow/mod.rs::explain()`、`configure_args` | 按 method 生成参数，Flow 本身不认识 Linker |
| 缺命令 | `src/main.rs::prepare_order` → `host_commands::Report` → `buildenv::install_missing` | Linker 的可执行文件并入同一张报告 |
| 构建身份 | `src/marker.rs::inputs_digest()`、`src/build.rs::signature()` / `dep_record()` | 只改 `inputs_digest()`；其余因注入落在 env / 命令里，天然覆盖 |
| plan 输出 | `src/render.rs::Sim` / `Node` | `Sim` 增加 linker 段，`Node` 增加该节点的用法 |

### 0.1 三个「toolchain」的边界

仓库里已经有 `toolchain`，本方案再引入两个相关名字，必须写清各自含义：

| 名字 | 位置 | 含义 |
| --- | --- | --- |
| `toolchain(...)` | 产品系列 recipe | 编译器版本档位（gcc / gxx 及每档 cflags / cxxflags），**不改** |
| `recipes/toolchain.toml` | recipes 数据目录 | Toolchain 能力表 + Flow 接入声明，本阶段只有 Linker |
| `[toolchain] linker` / `--linker` | bundle / `phprt.toml` / 命令行 | 从能力表里选一个取值，或写保留值 `system` |

- 配置段叫 `[toolchain]` 而不是 `[build]`：以后加 `[toolchain] cc = "clang"`、
  `[toolchain] ar = ...` 有自然的家，不会让 Linker 变成 `[build]` 下的孤例。
- 它和 recipe 的 `toolchain(...)` 同名不同义：前者是「这次选哪个实现」，后者是
  「编译器版本档位」。文档里始终带上下文写，避免混用。

### 0.2 为什么接入方式也必须进数据

- **CMake 版本差异**：3.29 起可以传 `CMAKE_LINKER_TYPE`，更早只能把
  `-fuse-ld=` 合并进 `CMAKE_*_LINKER_FLAGS`。断点写进 Rust，CMake 一改就重编。
- **名字和可执行文件不是一回事**：配置名 `bfd`，缺命令探测 `ld.bfd`；
  `ld` 可能被 alternatives 指到 gold / lld，不能当作 bfd 的探测目标。这层关系只能
  写在数据里。
- **三种 Flow 的接入点不同**：Autoconf / Script 走环境变量，CMake 走 `-D` 变量或
  合并 flags。硬编码会把差异散在三个 Flow 里，新增 method 或改模板要动多处 Rust。
- **冲突检测可以减少硬编码**：从模板推出前缀、从 `name` 推出变量名，不用在 Rust
  里写死 `-fuse-ld=` 和 `CMAKE_LINKER_TYPE`。

## 1. 能力表 `recipes/toolchain.toml`

### 1.1 文件内容

```toml
# Linker 能力表 + 三种 Build Flow 的接入声明。
#
# 这里不写默认值：默认值在 bundle（recipes/bundles/defaults.toml）、
# phprt.toml 或 --linker。
#
# 参数怎么拼（位置、顺序、合并、冲突检测）是按 method 实现的固定机制，
# 在 Rust 里；这里只声明用哪个 method、模板和变量名。

# GNU ld 的 bfd 后端。配置名 bfd，探测 binutils 的 ld.bfd，驱动值也是 bfd。
[linkers.bfd]
executables = ["ld.bfd"]

# mold。探测 mold 命令；-fuse-ld=mold 实际由同一包提供的 ld.mold 完成。
[linkers.mold]
executables = ["mold"]
platforms   = ["linux"]

# Autoconf：configure 自己读 LDFLAGS。
[flow.autoconf.linker]
method   = "env"
name     = "LDFLAGS"
template = "-fuse-ld={linker}"

# Script：写进环境，recipe 需要显式转发（见 §5.3）。
[flow.script.linker]
method   = "env"
name     = "LDFLAGS"
template = "-fuse-ld={linker}"

# CMake：3.29 起用变量，更早或版本未知时合并 flags。
[[flow.cmake.linker.rules]]
version  = ">=3.29"
method   = "cmake_variable"
name     = "CMAKE_LINKER_TYPE"
values   = { bfd = "BFD", mold = "MOLD" }

[[flow.cmake.linker.rules]]
version  = "*"
method   = "cmake_flags"
template = "-fuse-ld={linker}"
```

本阶段只声明这两个具名 Linker。新 Linker 按同样格式追加，不需要改 Rust。
`system` 是保留值，**不写在这个文件里**。

### 1.2 取值与字段

取值只有两类：

| 值 | 来源 | 含义 |
| --- | --- | --- |
| `system` | 保留字 | 不注入、不探测，跟随系统默认 |
| `[linkers.<名字>]` 的表名 | 能力表 | 具名 Linker，按 `[flow.*]` 注入 |

`[linkers.<名字>]` 字段：

| 字段 | 必填 | 含义 |
| --- | --- | --- |
| 表名 | — | 配置值和 `--linker` 接受的名字；小写标识 `[a-z0-9][a-z0-9_-]*`，不做大小写归一，不设别名 |
| `executables` | 是 | 缺命令探测顺序：取第一个存在且可执行的文件；都不存在时用第一项报缺命令 |
| `platforms` | 否 | 允许的构建平台；省略表示全部。取值同 `std::env::consts::OS`（`linux` / `macos` / `windows`） |

- **不写 `supported` 字段**：出现在 `[linkers.*]` 里就表示支持，缺席即不支持。
  再加一个布尔值会出现两个事实来源，错误提示还要额外排除 `supported = false` 的项。
- **不写 `driver` 字段**：本阶段两个取值的名字就是驱动值（`bfd` / `mold`），模板里
  直接用 `{linker}`。将来出现「名字和驱动值不同」的取值时再加字段。
- `executables` 里的名字是**命令名**，必须能在 `PATH` 里找到；包名映射用同一个名字
  （见 §6）。`bfd` 探测 `ld.bfd`：`ld` 可能被 alternatives 指到 gold / lld，不能用来
  判断 bfd 后端是否可用；`ld.bfd` 才是 binutils 提供的 bfd 链接器本体。
- `mold` 的探测命令是 `mold` 而不是 `ld.mold`：两者由同一个包提供，`mold` 是用户
  直接可用的驱动命令；包名映射也就写成 `mold = "mold"`。

### 1.3 `[flow.<flow>.linker]`：method

method 是**封闭集合**，每个 method 在 Rust 里有一个实现函数；数据只选 method 和填参数。
没有这一条边界，TOML 就会变成脚本语言。

| method | 适用 Flow | 字段 | 行为 |
| --- | --- | --- | --- |
| `env` | autoconf / script | `name`、`template` | 把展开后的参数追加到环境变量 `name` |
| `cmake_variable` | cmake | `name`、`values` | 生成 `-D<name>=<values[选中的名字]>` |
| `cmake_flags` | cmake | `template` | 合并进三个 `CMAKE_*_LINKER_FLAGS` |

规则写法：

- `[flow.autoconf.linker]` / `[flow.script.linker]`：单个规则表，不写 `version`。
- `[[flow.cmake.linker.rules]]`：数组，按顺序匹配，每条必须写 `version`。

### 1.4 CMake 规则匹配

- `version` 取值：`*`，或一个比较式 `>=` / `>` / `<=` / `<` / `=` 加版本号（最多三段，
  如 `3.29`、`3.29.2`）。比较按数值分段进行，不按字符串。
- 按数组顺序取**第一条命中**的规则；上一条不命中才看下一条。
- 最后一条必须是 `version = "*"`，作为版本未知或低于所有断点时的兜底；`*` 不参与
  区间重叠检查。
- 非 `*` 规则两两求交集，非空即报错（配置自相矛盾，不靠顺序掩盖）。
- 「CMake 版本未知」（探测失败、拿不到解析结果）直接命中 `*`。

示例里的两条：`>=3.29` 命中 3.29 及以上，其余全部落到 `*`。

### 1.5 校验

- 未知顶层表、未知 `[linkers.*]` 键、未知 `[flow.*]` 子键、未知 method → 报错。
- 表名不能是 `system`（保留值），也不能重复。
- `executables` 非空，元素非空、不含 `/`、不含空白。
- `template` 非空，不含空白，最多一个占位符且只能是 `{linker}`；出现其它 `{}` 报错。
- `env` 的 `name` 非空且是合法环境变量名；`cmake_variable` 的 `name` 非空。
- `cmake_variable` 的 `values`：键必须 ⊆ `[linkers.*]`，且**每个声明的 Linker 都要有
  一项**（缺了在加载期报错，不拖到运行期）；值非空，形如 `[A-Z0-9_]+`。
- `cmake_variable` / `cmake_flags` 必须带 `version`；`env` 写了 `version` 报错。
- method 不需要的字段出现即报错（例如 `env` 写了 `values`）。
- **`toolchain.toml` 每次都加载并校验**，即使本次选的是 `system`；文件坏了是 recipes
  的 bug，不能因为没选具名 Linker 就放过。文件不存在按空表处理，此时 `system` 仍可用。

文件自身一致在**加载期**校验；「某个 Flow 没有声明」在**使用期**校验（见 §4）。

### 1.6 不放进这个文件

- **默认值 / 推荐值** → bundle 全局层，见 §2。
- **包名**（`ld.bfd` / `mold` 该装哪个包）→ `recipes/images.toml` 的 `[package_maps.*]`，见 §6。
- **参数拼接位置、顺序、合并规则、冲突检测算法** → Rust，按 method 实现。
- **绝对路径形式的 Linker** → 本阶段不支持，见 §3.4。
- **编译器家族判定**（GCC / Clang）→ 保持现状，和本方案无关。

## 2. 选择链路

### 2.1 优先级

| 层 | 位置 | 用途 | 本阶段默认 |
| --- | --- | --- | --- |
| bundle | `recipes/bundles/defaults.toml` 的 `[toolchain] linker` | 随 recipes 发布的推荐值 | `system` |
| 项目配置 | `phprt.toml` / `phprt.local.toml` 的 `[toolchain] linker` | 项目意向；本机覆盖写 local | 不写（继承 bundle） |
| 命令行 | `--linker <system\|名字>` | 本次覆盖 | 无 |

优先级：`--linker` > `phprt.toml`（叠加 `phprt.local.toml`）> bundle > 未配置。

- `system` 是显式的不干预，也用来把上层设的具名 Linker 改回默认，例如项目
  `phprt.toml` 写 `system` 覆盖 bundle 的 `mold`，或 `--linker system` 临时覆盖。
- 未配置（例如 vendored 的旧 bundle 没有 `[toolchain]`）按 `system` 处理，来源记为
  `implicit`。
- **空字符串不是合法值**：`linker = ""` 报错，提示「要跟随系统默认写 `system`」。
  一个语义只留一种写法。
- 本阶段 `defaults.toml` 写 `system`，行为不变，但让默认值在数据里可见。

### 2.2 bundle：只改全局层

```toml
[toolchain]
linker = "system"
```

- `src/bundle.rs` 的全局层白名单增加 `toolchain`；产品 / 系列层写了报错，提示文案和
  `dep_build_type` 一致（「只写在全局 Bundle recipes/bundles/defaults.toml」）。
- bundle 合并结果增加 `linker: Option<String>`，来源记进 `sources`（键
  `toolchain.linker`），供 `plan` 显示来源。
- 不在产品 / 系列层放开：Linker 是构建环境属性，不是产品属性。

### 2.3 项目配置

```toml
[toolchain]
linker = "system"
```

- `Config` 增加 `toolchain: ToolchainConfig`，`ToolchainConfig` 用 `deny_unknown_fields`。
- 字段用 `Option<String>`，用来区分「没写」和「写了空字符串」：后者报错。
- `system` 把上层设的具名 Linker 覆盖回默认。
- 加载、逐键合并、本机覆盖沿用 `Config::load_project`，不新增配置文件。
- 旧配置不写 `[toolchain]` 时行为不变。

### 2.4 命令行

```text
--linker <system|name>
```

- 加在会触发构建或出方案解析的子命令上：`install` / `update` / `add` / `plan`。
- `--linker system` 用来临时覆盖项目或 bundle 的具名选择。
- 不写进 state：想长期生效就写 `phprt.toml`。本阶段不加「记住上次选择」的字段。

### 2.5 取值形式

- 保留值 `system`。
- `[linkers.*]` 里的名字（本阶段 `bfd` / `mold`）。
- 绝对路径、相对路径、裸可执行文件名都不接受；报错时列出 `system` 和当前支持的名字。
- 不加别名（`ld`、`ld.bfd`、`gnu` 都不是 `bfd` 的别名）。

### 2.6 重建命令

`marker::Scheme.command` 是导出的重建命令，不进方案指纹。命令行显式给了 `--linker`
时追加 ` --linker=<值>`（和 `--static` 的处理一致），`system` 也照写；来自配置文件的
不追加，因为配置每次都会重新读。

## 3. 解析

### 3.1 数据模型

把「按配置选值 + 匹配规则」和「探测可执行文件」拆成两步，前者纯函数、无 IO：

```rust
/// 整个 toolchain.toml。
pub struct Table {
    pub linkers: BTreeMap<String, Entry>,
    pub flows: BTreeMap<FlowKind, FlowSpec>,
}

pub struct Entry {
    pub executables: Vec<String>,
    pub platforms: Vec<String>, // 空 = 全部
}

pub enum FlowKind {
    Autoconf,
    Cmake,
    Script,
}

pub enum Method {
    Env { name: String, template: String },
    CmakeVariable { name: String, values: BTreeMap<String, String> },
    CmakeFlags { template: String },
}

pub struct Rule {
    pub version: VersionReq, // `*` 或比较式
    pub method: Method,
}

pub struct FlowSpec {
    pub rules: Vec<Rule>, // autoconf / script 只有一条，且是 `*`
}

pub enum Source {
    Bundle,
    Config,
    Cli,
    Implicit,
}

/// 纯解析结果：只读配置 + 能力表 + 构建平台。
pub enum Selection {
    /// 不干预：显式 system，或没有任何层配置。
    System { source: Source },
    /// 能力表里的具名 Linker。
    Named {
        name: String,
        entry: Entry,
        /// 供 inputs_digest 使用：本次方案里声明的 Flow 接入方式。
        flows: BTreeMap<FlowKind, FlowSpec>,
        source: Source,
    },
}

/// 探测结果：只用于展示和缺命令报告，不进构建身份。
pub struct Probed {
    pub executable: String,
    pub version: String,
}

/// 一个节点实际采用的注入方式。
pub enum Usage {
    Env { name: String, value: String },
    CmakeVariable { name: String, value: String },
    CmakeFlags { value: String },
}

/// 按 flow 声明 + CMake 版本 + 配置名算出注入方式。
pub fn usage(spec: &FlowSpec, cmake: Option<&str>, linker: &str) -> Result<Usage>;
```

- `Selection` 不碰文件系统，可以在 `inputs_digest()` 之前算出来（见 §7）。
- `System` 不调用 `usage()`，不做平台检查，也不探测（§6）。
- `Probed` 单独一步，`plan` 里可以缺省；缺工具有自己的报告路径（见 §6）。
- `usage()` 是 `plan` 和构建共用的唯一入口，避免两处各判一次 CMake 版本。
- autoconf / script 省略的 `version` 在模型里归一成 `*`；只有 cmake 的规则会真正
  参与版本比较。

### 3.2 平台判定

- 只对具名 Linker 做。
- 平台取**构建环境**：容器构建时是 `linux`（容器 OS），宿主构建时是
  `std::env::consts::OS`。
- 选中的 Linker 不包含当前平台 → 解析阶段直接报错，列出它支持的平台。
- 平台检查在解析阶段做，因此 `plan` 也能提前失败，不用等到装包或链接。
- `system` 不做平台检查。

### 3.3 模板展开

- 只替换 `{linker}`，替换值就是配置里的名字（`bfd` / `mold`）。
- 展开结果必须是一个参数（不含空白）。需要多个参数时以后加数组语法，本阶段不做。
- 不做 shell 引号处理；参数按现有 `env` / `configure` 的方式传递。

### 3.4 不实现

- 不做 linker 版本求解，不下载 linker 源码。
- 不做交叉编译场景下的 linker 路径映射。
- **不支持绝对路径形式的 Linker**：能力表里只有名字，路径形式也无法参与
  `cmake_variable`。需要时再单独设计，不在本阶段加特例。
- 不引入 `[driver.*]` 这类编译器能力表。

## 4. 与构建计划集成

```text
bundle [toolchain].linker ─┐
phprt.toml [toolchain]     ├─> 选择（优先级） ─> recipes/toolchain.toml
--linker                   ┘                        │
                                                    v
                                      Selection（system / 具名，纯解析）
                                          │                    │
                                     system：不注入        named：平台检查
                                          │                    │
                                          │              usage()（Flow + CMake 版本）
                                          │                    │
                                          └────────┬───────────┘
                                                   v
                              env / configure args / CMAKE_*_LINKER_FLAGS
```

核心边界：

- 选择与解析在独立模块（建议 `src/linker.rs`），不散落在各个 Flow。
- `prepare_order` 增加 linker 参数（或由 `main` 解析后传入）；`Prepared` 增加
  `linker: linker::Selection`（未配置归一成 `System { source: Implicit }`，所以总是有值）
  和 `probe: Option<linker::Probed>`；`build::Options` 增加同名引用；不新增第二套
  “BuildPlan” 结构。
- `build::plan()` 和 `build::run()` 必须从同一份 `Options` 生成参数；不能只在 `run`
  里应用，否则签名和执行阶段不一致。
- Flow 只消费 `Usage`，不读原始配置字符串。
- Tool 节点不应用 linker：它们跨产品共享，和现有 toolchain 的 CFLAGS 策略一致
  （`src/build.rs` 里 `target.kind != Kind::Tool` 的分支）。
- **使用期检查 Flow 声明**：选的是具名 Linker 时，方案里实际用到的 Flow（只看非
  Tool 节点）必须有 `[flow.<flow>.linker]`；缺了报错并指出 Flow 名。将来加第四种
  Flow 时，必须同时在 `toolchain.toml` 里声明接入方式，不能静默用回默认 linker。
- 选的是 `system` 时，不做上面这条检查：本来就不注入。

## 5. 三种 Build Flow

`system` 下一律什么都不做。以下规则只对具名 Linker 生效。

### 5.1 `env`：Autoconf 与 Script

对产品、依赖和组件节点：

- 在 `build_env()`、profile / target / component env、编译器档位 cflags 都应用完之后，
  把 `usage.value` 追加到 `usage.name`（`LDFLAGS`）末尾；依赖的 `-L` 在前。
- 已有值里出现模板前缀（`-fuse-ld=`）时直接报错，不静默覆盖，也不管值是否相同：
  说明 recipe 或档位已经在选 Linker，让用户决定删哪一处。
- 宿主 `LDFLAGS` 在 `add_host_env()` 执行时才追加；里面出现同一前缀时在执行前报错。
  宿主值不进签名，不能让它悄悄改掉链接器。
- Tool 节点不追加。

### 5.2 `cmake_variable` 与 `cmake_flags`

规则完全来自 `[flow.cmake.linker.rules]`，Rust 里不出现 Linker 名和 CMake 版本字面量：

```text
按数组顺序匹配 CMake 版本
    -> cmake_variable：-D<name>=<values[selected]>
    -> cmake_flags：把 template 合并进 CMAKE_*_LINKER_FLAGS
```

**变量形式**

- 只传 `-D<name>=<value>`，不再重复加 `-fuse-ld=`。
- recipe 里已有同名 `-D`：值相同则不重复添加；值不同则报错。
- `try_compile` 是否继承 `CMAKE_LINKER_TYPE` 需要实测；不继承时再补环境兜底
  （两者取值相同，不冲突），见 §10。

**flags 合并形式**

- 在已有 `-DCMAKE_EXE_LINKER_FLAGS=` / `-DCMAKE_SHARED_LINKER_FLAGS=` /
  `-DCMAKE_MODULE_LINKER_FLAGS=` 的值后面追加；
- 没找到时新增三个 `-D`；
- 不能出现第二个同名 `-D`，否则 CMake 取最后一个，recipe 原有的 `-L` / `-rpath`
  会丢。现有反例必须纳入验收：`recipes/products/greatsql/8.4.star` 已经给三个
  `CMAKE_*_LINKER_FLAGS` 写了 libaio 的 `-L` / `-rpath`。

**版本来源与实现位置**

- CMake 版本取该节点解析到的 `cmake` 工具（`tools::ResolvedTool` 里 `name == "cmake"`
  的 `version`）；取不到时不传版本，`usage()` 落到底部 `*` 规则。
- 变量形式追加到该节点的 configure 参数列表（`flow::explain` 之前），和
  `extra_configure` 同一层；flags 合并也在这一步完成，保证 `signature()` 能看到。

### 5.3 Script Flow 的消费边界

`env` 只保证变量在环境里，**不保证 recipe 真的转发**。按现有 recipe 审计：

| 类型 | 例子 | 处理 |
| --- | --- | --- |
| 标准构建系统，自动读 `LDFLAGS` | `recipes/dep/icu.star`（`./configure`） | 无需改动 |
| 直接调用编译器 | `recipes/dep/watcher.star`（直接 `g++`） | recipe 里显式加 `${LDFLAGS:-}` |
| 中间工具转发 | `recipes/products/frankenphp/1.14.star`（CGO） | 显式并入 `CGO_LDFLAGS` |
| 上游 Makefile 不读 | `bzip2` / `libaio` / `luajit` | 按实测决定显式转发或记为已知限制 |

原则：

- 能通过现有写法显式转发、不改变上游语义的，改 recipe。
- 不能可靠转发的，本阶段记录为已知限制，不改上游 Makefile。
- 验收时逐个确认；不能只看 configure 类 recipe 通过就认为 Script Flow 全部支持。
- 这些改动只在选了具名 Linker 时才有意义；`system` 下不注入，也不受影响。

## 6. 缺命令与自动安装

只对具名 Linker 生效；`system` 不探测、不报缺命令、不装包。

1. 按 `executables` 顺序取第一个存在且可执行的文件；版本取 `--version` 首行。
2. 一个都不存在时，把 `executables` 第一项当作缺命令，并在 `prepare_order` 里并入
   `missing`，交给 `host_commands::Report`（附一句 `reason`，说明是 Linker 需要）。
3. `plan`（`strict=false`）：只在 `host_commands` 报告里显示，不报错、不安装。
4. `install`（宿主）：报错并附安装命令。
5. 容器里（`auto_install`）：`buildenv::install_missing()` 装包后重试，和现有工具一致。

`recipes/images.toml` 需要补两条映射：

```toml
[package_maps.apt]
"ld.bfd" = "binutils"
mold     = "mold"

[package_maps.dnf]
"ld.bfd" = "binutils"
mold     = "mold"
```

- 现有的 `ld = "binutils"` 保留：其它地方仍可能以 `ld` 报缺命令；但 bfd 的探测键是
  `ld.bfd`，所以必须单独加。
- 键是**缺命令名**（`ld.bfd` / `mold`），和 `executables` 第一项一致；未映射仍按
  「不安装、只提示」。
- 平台不支持是配置错误，按 §3.2 直接报错，不拼进安装命令。
- 不做 `$CC -fuse-ld=... -Wl,--version` 探测：会多编译一次，失败信息也不如缺命令
  报告准确；真正不兼容时在 configure / link 阶段以编译器原始 stderr 暴露。
- 不自动下载 linker 源码，只走系统包管理器。

## 7. 构建身份

只记录**具名 Linker 的配置值和接入方式**，不记录探测到的版本和路径。

进入哪些指纹：

1. **`marker::inputs_digest()`**：`Named` 时追加一组行：`linker=<name>`，以及该方案
   实际用到的每个 Flow 的声明（`flow.<kind>=<method + 参数>` 的规范化文本）。这样改
   `template`、`values` 或 CMake 断点都会触发增量重编；`System`（含未配置）一行不加，
   指纹与现状完全一致。
   - 该函数在 `prepare_order()` 之前调用，所以只能用纯解析结果（§3.1），不能依赖探测。
2. **`signature()` / `dep_record()` 不改**：`env` 注入落在 `env=` 指纹里，CMake 变量
   和 flags 合并落在命令参数里，两者本来就在指纹内；再加一份会重复。
3. **不记录 `Probed.version`**：`plan` 用 `strict=false`，在没装工具的机器上也要能出
   结果；版本进签名会让 `plan` 和 `install` 算出不同指纹，违反 §4「plan 和 run 一致」。
   升级 binutils / mold 不触发重编，和现有 `docs/design/TOOLS.md` 的政策一致。
4. **`system` 与未配置互相切换不触发重编**（指纹相同、行为相同）；`mold → system`
   去掉这些行，会触发重编，符合预期。

## 8. plan 输出

`phprt plan` 必须能看出本次选的 Linker、来自哪一层、是否真的注入了。

- `Sim` 增加 `linker: LinkerReport`，始终存在（未配置时 `value = system`、
  `source = implicit`）：

  | 字段 | 内容 |
  | --- | --- |
  | `value` | `system` / `bfd` / `mold` |
  | `source` | `bundle` / `config` / `cli` / `implicit` |
  | `injected` | 是否向 Build Flow 注入参数 |
  | `executable` | 探测到的可执行文件；`system` 和探测不到时为空 |
  | `version` | 探测到的版本；同上 |
  | `platforms` | 该条目允许的平台；`system` 为空 |

- `system` 不显示探测路径，避免看起来像已经钉住某个 linker；文本里写成
  `linker: system (implicit, no injection)`。
- `Node` 增加可选 `linker`，记录该节点的用法：`env:LDFLAGS` /
  `cmake-linker-type:MOLD` / `cmake-flags`；Tool 节点和 `system` 下没有。用法按节点
  不同，不能只在 `Sim` 上放一个全局值。
- 文本输出在 `toolchain` 段之后增加 `linker` 段；节点行显示用法；JSON 同名输出。
- `docs/manual/USER.md` §6.1 的输出字段表同步。

## 9. 本次实现边界

本次实现：

- `recipes/toolchain.toml`（`bfd` / `mold`）的加载、严格校验和三种 Flow 声明。
- 保留值 `system`；bundle 默认写 `system`。
- bundle 全局层 `[toolchain]`、`phprt.toml` `[toolchain]`、`--linker` 三个入口和优先级。
- `env` / `cmake_variable` / `cmake_flags` 三个 method 的实现。
- 缺命令报告与容器自动装包；`images.toml` 的 `ld.bfd` / `mold` 映射。
- 构建身份与 `plan` 输出。
- 需要显式转发 `LDFLAGS` 的现有 recipe 调整（至少 watcher、frankenphp；
  bzip2 / libaio / luajit 按 §5.3 审计后决定）。

本次不实现：

- 绝对路径形式的 Linker（§3.4）。
- CC / CXX / AR / RANLIB / STRIP 等工具配置。
- `[driver.*]` 编译器能力表。
- 产品 / 系列层 bundle 覆盖 `[toolchain]`。
- state 记忆命令行选择。
- linker 源码下载、版本求解、交叉编译映射。
- 多套 Toolchain 的管理与切换。
- method 之外的自定义脚本 / 表达式。
- Build Flow 重构。

## 10. 待验证

- `try_compile` 是否继承 `CMAKE_LINKER_TYPE`（§5.2）。
- Debian / Fedora 上 mold 包是否同时提供 `mold` 和 `ld.mold`，按 `mold` 探测是否足够（§6）。
- Debian / Fedora 的 binutils 是否都提供 `ld.bfd`，以及 `ld` 被 alternatives 切到其它后端时
  `ld.bfd` 是否仍然存在（§1.2、§6）。
- GreatSQL 三个 linker flags 的合并结果（§5.2）。
- 容器里缺 mold 时装包重试能否直接成功（§6 的递归路径）。
- 没装 mold 的机器上 `plan --linker mold` 能出结果、只进 `host_commands` 报告（§6）。

## 11. 验收

### 11.1 单元测试

- **能力表解析**：两个条目正常加载；未知表名 / 未知键 / 空 `executables` /
  表名叫 `system` / 未知 method / method 字段缺失或多余 / `values` 缺某个 Linker /
  `template` 未知占位符 → 报错。
- **CMake 匹配**：`>=3.29` 对 3.28 不命中、对 3.29 命中 `MOLD`；版本未知命中 `*`；
  非 `*` 规则区间重叠 → 报错；最后一条不是 `*` → 报错。
- **选择优先级**：cli > phprt.toml > bundle > 未配置；`system` 能覆盖上层的具名值；
  空字符串报错并提示写 `system`。
- **取值校验**：未知名字报错并列出 `system` / `bfd` / `mold`；路径形式报错。
- **缺命令映射**：`bfd` 缺 `ld.bfd` 时提示装 `binutils`，`mold` 缺 `mold` 时提示装
  `mold`；`ld` 存在但 `ld.bfd` 不存在时仍算缺命令。
- **平台**：具名 Linker 的 `platforms` 不含当前构建平台时报错；`system` 不检查。
- **未配置 / system 兼容性**：`inputs_digest()` 和节点签名与改动前完全一致；
  `system` 下不产生任何 `-D`、`LDFLAGS` 或环境变量。
- **身份**：具名时按名字区分；改 `template` / `values` 会改 `inputs_digest()`；
  探测到的版本变化不影响签名；`system → 未配置` 不改指纹。
- **env 注入**：依赖 `-L` 在前、模板在后；已有 `-fuse-ld=` 时报错；Tool 节点不加。
- **CMake 合并**：已有 `-DCMAKE_*_LINKER_FLAGS` 时只追加，不产生第二个 `-D`；
  没有时新增三个；同名 `-D` 值不同时报错，值相同不重复添加。
- **Flow 声明缺失**：选了具名 Linker、方案里有 Script 节点但没有
  `[flow.script.linker]` → 报错并指出 Flow 名；`system` 下不报。
- **toolchain.toml 校验**：选 `system` 时文件损坏仍报错。
- **plan 输出**：JSON 字段和文本段落；`system`、具名、未配置三种来源都正确。

### 11.2 集成验收

```bash
cargo fmt --all
cargo test --workspace
cargo clippy --workspace --all-targets -- -D warnings
```

手工验证：

```bash
# 默认 system：与现状一致，不注入、不重编
phprt plan php@8.5

# 显式 system：覆盖项目或 bundle 的具名选择
phprt plan php@8.5 --linker system

# 命令行选择具名 Linker
phprt plan php@8.5 --linker bfd
phprt install php@8.5 --linker mold

# 项目配置
printf '[toolchain]\nlinker = "bfd"\n' > phprt.local.toml
phprt plan php@8.5
phprt plan php@8.5 --linker system

# 空值必须报错，并提示写 system
printf '[toolchain]\nlinker = ""\n' > phprt.local.toml
phprt plan php@8.5

# 未知名字：必须列出 system / bfd / mold
phprt plan php@8.5 --linker lld

# 缺可执行文件：plan 只提示，install 报错并给安装命令
phprt plan php@8.5 --linker mold
phprt install php@8.5 --linker mold

# CMake 3.29+ 变量形式与旧版本 flags 合并（GreatSQL 已有 linker flags）
phprt install greatsql@8.4 --linker mold

# Autoconf / 直接 g++ / CGO 转发
phprt install php@8.5 --component intl --linker bfd
phprt install frankenphp@1.14 --php-path <已装 PHP 树> --linker mold
```

CMake 版本分支要在 >= 3.29 和 < 3.29 各跑一次；OCI 至少验证一次「容器缺 mold →
自动装包 → 重试成功」。

## 12. 文档同步

落地后必须更新：

| 文档 | 内容 |
| --- | --- |
| `docs/manual/USER.md` | §2 配置表增加 `[toolchain].linker`（含 `system`）；构建环境说明 Linker 参数；§6.1 `plan` 的 `linker` 字段和文本段；§11 缺命令覆盖 Linker 可执行文件 |
| `docs/manual/RECIPES.md` | recipes 文件地图增加 `toolchain.toml`；说明 `[linkers.*]` 与 `[flow.*]` |
| `docs/manual/OCI.md` | §6.1 自动装包：Linker 的缺命令也走 `[package_maps.*]` |
| `docs/design/TOOLS.md` | 把「ld / binutils 不声明」改为：编译器仍按档位声明，Linker 由 `toolchain.toml` 能力表 + `[toolchain].linker` 选择，不声明版本 |
| `docs/design/CONTRACT.md` | bundle 全局层字段白名单增加 `[toolchain]` |
| `docs/design/PRODUCT.md` | §4.3 同步 Linker 边界，避免和 recipe `toolchain(...)` 混淆 |
| `docs/design/DESIGN.md` | 数据文件 `recipes/toolchain.toml`；新增 `src/linker.rs` 放进模块目录表 |
| `docs/GLOSSARY.md` | 补「能力表 / 接入声明 / 选择（含 system）」三层含义，区分 recipe `toolchain(...)` |
| `docs/README.md` | 本行描述同步；落地后把本文移到 `history/completed/` |

方案完成后：

- 整篇落地：移到 `docs/history/completed/`，标完成日期和 commit，更新 `docs/README.md` 索引。
- 只落地一部分：把已落地行为并入 `manual/` / `design/`，本文只保留未完成部分。

## 13. 实现原则

1. 先看真实代码：`Config`、`BundleLayers`、`Prepared`、`build::Options`、Flow、
   `build_env`、`host_commands` 和 Build ID 的现有结构。
2. 能力（数据）、接入（数据）、选择（配置）、机制（Rust）四层分开，不互相越界。
3. method 是封闭集合；数据选 method 和参数，不写表达式、不内嵌脚本。
4. 不为每种 Build Flow 建一套 Linker；不把 Linker 等同于环境变量集合。
5. `system` 和未配置时，构建流程和所有指纹必须和现在完全一致；`system` 不是
   「探测后钉住」，任何情况下都不翻译成 `-fuse-ld=`。
6. 不覆盖用户已有的链接参数；冲突时明确报错，不静默取最后一个。
7. 复用现有机制：bundle 白名单、`Config::load_project`、缺命令报告、自动装包。
8. 为未来工具（CC / AR 等）留位置，但本阶段不为它们写任何行为。
