# Build Flow 与 Kind 分离

状态：已完成（2026-12-06）。仅作历史；现行行为见
[design/CONTRACT.md](../../design/CONTRACT.md) §3.5、[design/DESIGN.md](../../design/DESIGN.md) §5.8。

## 目标

当前 `Kind` 同时承担节点角色和构建方式选择的职责。本次重构将两者分离：

- **Kind**：描述节点的角色，决定前缀、依赖环境、工具解析、构建顺序、产物归属等。
- **Build Flow**：描述源码如何构建，负责把构建声明解释成实际命令及清理操作。
- **Recipe**：声明使用哪种 Build Flow，以及该构建方式需要的参数。
- **Executor**：执行生成的命令和清理操作，不再根据文件名猜测项目使用什么构建系统。

目标不是增加通用构建框架，而是将当前 Rust 中固定的构建命令编排提取成明确的声明契约。

本次不新增产品入口，不修改 CLI，不重设计现有 recipes 的其他领域契约。

---

## 1. 当前存在的问题

### 1.1 Kind 承担了构建方式选择职责

当前 `src/build.rs`：

```rust
match target.kind {
    Kind::Dep => { ... }
    Kind::Tool => { ... }
    Kind::Product => { ... }
    Kind::Component => { ... }
}
```

不同 Kind 有各自的构建命令生成规则。

例如：

- Dep：直接使用 `configure[0]` 作为程序名。
- Tool：默认补充 `./configure`。
- Product：执行产品参数合并，再决定是否运行 `./configure`。
- Component：使用产品 profile 的 `modes[].steps`。

Kind 本来描述的是节点角色，却同时决定了构建命令如何生成。

同一个 Kind 如果需要采用另一种构建方式，只能把特殊命令写进原有的字符串字段。

### 1.2 configure / make 缺少构建方式语义

当前 `Target.configure` 和 `Target.make` 只是字符串列表。

例如 CMake 项目：

```python
configure = [
    "cmake",
    "-S", "{build}",
    "-B", "{build}",
    "-DCMAKE_INSTALL_PREFIX={prefix}",
]
make = [
    "cmake --build {build}",
    "cmake --install {build}",
]
```

Rust 并不知道这是 CMake 项目。

当前多个 CMake recipe 重复声明相同的构建骨架。修改构建目录、构建系统固定行为时，需要逐个修改。

同样，ICU、LuaJIT、watcher、FrankenPHP 等项目也只能通过字符串表达自己的构建方式。

### 1.3 Executor 依赖文件名猜测清理方式

当前 `crates/build/src/lib.rs`：

```rust
if !sig_ok && step.cwd.join("Makefile").is_file() {
    let _ = clear_make(&step.env, &step.cwd, &mut log);
}
```

`clear_make()` 内部还会检查并删除 `CMakeCache.txt` / `CMakeFiles`。

这种方式存在明显问题：

- 存在 Makefile 不代表支持 `make distclean`。
- LuaJIT 等项目没有 `distclean`。
- CMake 的构建目录可能位于源码目录的子目录。
- 清理方式没有在 recipe 中声明。

清理应该是构建方式的一部分，而不是 Executor 的文件名判断。

---

## 2. 设计结构

本次只引入三种 Build Flow：

| Flow | 负责的构建方式 | 主要用途 |
|---|---|---|
| autoconf | configure 脚本及后续构建命令 | 普通 configure 类项目 |
| cmake | CMake 配置、构建、安装 | CMake 项目 |
| script | 按声明执行自定义命令 | 不符合前两种固定骨架的项目 |

三种 Flow 都可以服务不同 Kind。

例如：

| Kind | Build Flow | 实际项目 |
|---|---|---|
| Dep | autoconf | zlib、openssl |
| Dep | cmake | libzip、aom |
| Dep | script | ICU、watcher、LuaJIT |
| Tool | autoconf | autoconf、patchelf |
| Tool | script | xcaddy |
| Product | autoconf | PHP、Nginx |
| Product | script | FrankenPHP |
| Tool | 无 Flow | 预编译 Go、宿主提供的 Perl |
| Component | profile.steps | PHP 扩展 |

Component 本次不迁移到 Build Flow。它现有的构建方式已经由产品 profile 的 `modes[].steps` 声明。

---

## 3. Recipe 声明

新增三个 Starlark 构造函数：

```python
autoconf(...)
cmake(...)
script(...)
```

Dep、Tool、Product 通过 `build` 字段指定构建方式。

### 3.1 Autoconf

示例：

```python
build = autoconf(
    script = "./configure",
    configure = [
        "--prefix={prefix}",
        "--disable-static",
    ],
    make = [
        "make",
        "make install",
    ],
)
```

字段：

- `script`：configure 脚本名称，默认 `./configure`。
- `configure`：configure 参数，不包含程序名。
- `make`：configure 后需要执行的命令列表，按声明顺序执行。

`make` 必须保留项目实际声明的命令，不能在 Flow 内统一假设所有项目都需要 `make install`。

当前项目不同构造函数的默认值并不相同：

- `dep()` 默认 `make=["make"]`。
- `tool_target()` 默认 `make=["make", "make install"]`。
- `product()` 默认 `make=["make", "make install"]`。

迁移时必须保留每个 recipe 当前实际采用的命令列表，不能因为引入 Flow 改变默认构建和安装行为。

Autoconf Flow 提供默认清理操作：

```text
make distclean
```

如果项目不支持该清理方式，则使用 Script Flow，明确声明自己的清理操作。

OpenSSL 这类用非标准脚本（`./config` / `./Configure`）的项目，`make distclean`
是否真的可用要在迁移时逐一确认（见 §9 阶段 2），不能因为归入 Autoconf 就默认支持。

支持动态脚本名称。例如 OpenSSL：

```python
def target(ctx):
    if ctx["self"]["line"] == "1.1.1":
        configure_script = "./config"
    else:
        configure_script = "./Configure"

    return dep(
        ...
        build = autoconf(
            script = configure_script,
            configure = [
                "--prefix={prefix}",
                "--libdir=lib",
                "shared",
                "no-tests",
            ],
            make = [
                "make",
                "make install_sw",
            ],
        ),
    )
```

这里保留 OpenSSL 原来的 `make install_sw`，不能替换成 `make install`。

### 3.2 CMake

CMake Flow 默认使用独立构建目录，不采用源码内构建。

示例：

```python
build = cmake(
    configure = [
        "-DCMAKE_INSTALL_LIBDIR=lib",
        "-DCMAKE_BUILD_TYPE=Release",
        "-DBUILD_SHARED_LIBS=ON",
    ],
)
```

Rust 默认生成：

```bash
cmake -S {build} -B {build}/cmake-build \
    -DCMAKE_INSTALL_PREFIX={prefix}

cmake --build {build}/cmake-build

cmake --install {build}/cmake-build
```

其中：

- `{build}` 是当前 recipe 的源码目录。
- `{build}/cmake-build` 是独立的 CMake 构建目录。
- `{prefix}` 是 phprt 管理的安装前缀。

这样源码文件和 CMake 生成的构建文件分离。

不把 `CMakeCache.txt`、`CMakeFiles`、Makefile 等构建生成文件放在源码根目录。

字段：

- `configure`：额外的 CMake 配置参数。
- `build_dir`：CMake 构建目录，默认 `{build}/cmake-build`。

特殊情况：

aom 当前已经使用独立目录 `{build}/aom-build`，迁移时保留：

```python
build = cmake(
    build_dir = "{build}/aom-build",
    configure = [
        "-DCMAKE_BUILD_TYPE=Release",
        "-DBUILD_SHARED_LIBS=ON",
        "-DCONFIG_AV1_ENCODER=1",
        "-DCONFIG_AV1_DECODER=1",
    ],
)
```

`build_dir` 必须同时用于 configure、build、install 和 clean，不能出现配置使用一个目录、构建使用另一个目录的情况。

CMake Flow 的清理操作直接删除对应的独立构建目录。

例如默认目录：

```text
{build}/cmake-build
```

aom：

```text
{build}/aom-build
```

不再分别检查和删除 `CMakeCache.txt`、`CMakeFiles` 等文件，因为这些文件都位于独立构建目录中。

清理时不能删除源码目录，也不能把源码目录本身作为清理目标。`build_dir` 必须与源码目录分离，并且属于 phprt 管理的构建目录。

CMake 的清理用一条 `rm -rf <build_dir>` 的 Shell 命令表达，目录由 phprt 生成并经过
`shell_quote` 转义，与 Executor 的 `Cmd::Shell` 执行模型一致。

CMake Flow 只提供必要的骨架，不额外注入：

- `CMAKE_INSTALL_LIBDIR`
- `CMAKE_BUILD_TYPE`
- `BUILD_SHARED_LIBS`
- 其他可选编译参数

这些仍由 recipe 声明，避免给不同项目引入未验证的默认值。

选用 CMake Flow 时，recipe 仍必须声明：

```python
tools = ["cmake"]
```

Flow 不自动注入工具依赖。

### 3.3 Script

Script 是通用逃生口，用于不能使用 Autoconf 或 CMake 固定骨架的项目。

示例：

```python
build = script(
    configure = [
        "sh",
        "-c",
        "cd source && exec ./configure --prefix={prefix}",
    ],
    make = [
        "cd source && make",
        "cd source && make install",
    ],
    clean = [],
)
```

字段：

- `configure`：程序及参数列表，第一项是程序名，其余是参数；空列表表示没有 configure 阶段。
- `make`：按声明顺序执行的 Shell 命令列表。
- `clean`：清理命令列表，必须明确声明；空列表表示不清理。

Script 不猜测项目类型，也不隐式执行 `make distclean`。

现有特殊项目：

| 项目 | Flow | 清理 |
|---|---|---|
| ICU | script | `[]` |
| watcher | script | `[]` |
| LuaJIT | script | `[]` |
| lua-resty-core | script | `[]` |
| lua-resty-lrucache | script | `[]` |
| xcaddy | script | `[]` |
| FrankenPHP | script | `[]` |

以上项目的清理声明必须以实际构建行为为准。

ICU 保留现有 `sh -c` 和 `cd source` 行为。

watcher 保留原来的 `g++` 编译与文件安装命令。

xcaddy 保留 `go install`，以及现有的安装前缀工作目录语义。

FrankenPHP 没有 configure 阶段，只执行原有的 xcaddy 构建命令。

---

## 4. Rust 侧实现

新增：

```text
src/flow/
    mod.rs
```

定义：

```rust
pub enum BuildFlow {
    Autoconf(AutoconfFlow),
    Cmake(CmakeFlow),
    Script(ScriptFlow),
}

pub struct AutoconfFlow {
    pub script: String,
    pub configure: Vec<String>,
    pub make: Vec<String>,
}

pub struct CmakeFlow {
    pub build_dir: String,
    pub configure: Vec<String>,
}

pub struct ScriptFlow {
    pub configure: Vec<String>,
    pub make: Vec<String>,
    pub clean: Vec<String>,
}
```

Flow 的解释结果：

```rust
pub struct FlowPlan {
    pub configure: Option<Cmd>,
    pub commands: Vec<Cmd>,
    pub clean: Vec<Cmd>,
}
```

不额外划分 build/install 两个阶段。

不同项目的后续命令并不一定都有标准的 build/install 结构，当前 Executor 也只需要一组有序命令。

`configure` 独立保留，是为了继续支持当前 plan 的 configure 展示；`commands` 保存其余构建命令。

唯一的解释入口：

```rust
pub fn explain(
    flow: &BuildFlow,
    configure_args: &[String],
    ctx: &Ctx,
    reg: &Registry,
) -> Result<FlowPlan>
```

实际参数由现有渲染逻辑准备，Flow 不重新实现 feature、bundle、组件等参数合并。

各 Flow 负责：

- 生成 configure 命令。
- 生成后续构建命令。
- 生成清理操作。

占位符继续使用现有 `render::expand`，不另建一套模板引擎。

最终执行命令按以下顺序组合：

```text
folded_prepare_commands（仅产品需要）
FlowPlan.configure（如果存在）
FlowPlan.commands
```

产品参数合并、fold 组件 prepare、产物计算仍由现有逻辑负责。

---

## 5. Feature 和产品参数保持现状

本次不改变 Feature 的求解与参数生成逻辑。

Feature 只负责贡献参数，不负责选择构建命令。

参数顺序保持：

```text
Autoconf:
    script + recipe.configure + feature_args

CMake:
    cmake 固定骨架
    + recipe.configure
    + feature_args

Script:
    recipe 声明的 configure 程序及参数
```

必须保留以下行为：

1. Feature 参数在基础参数之后，维持现有覆盖顺序。
2. Feature 遍历保持当前 `BTreeMap` 字母序。
3. Dep 参数不新增去重逻辑。
4. Product 继续使用现有 `dedupe()`。
5. Feature 参数不进行 Flow 方言检查或自动转换。

例如：

```python
feature(configure = ["-march=native"])
```

即使它不是 configure 程序自身的选项，也必须按照当前语义原样保留。

### 产品参数

当前产品的参数合并仍由：

```rust
product_configure_args(...)
```

完成，顺序不变：

```text
recipe.configure
configure_options
组件 / SAPI / thread_safety 参数
dedupe
```

Flow 只接收最终准备好的参数。

以下逻辑不进入 Flow：

- folded_prepare_commands
- folded 组件参数生成
- SAPI 参数生成
- thread_safety 参数生成
- 组件产物收集
- 产品 profile 处理

---

## 6. Executor 修改

当前：

```rust
pub struct Step {
    pub commands: Vec<Cmd>,
    ...
}
```

`Step` 增加显式清理信息：

```rust
pub struct Step {
    ...
    pub clean: Vec<Cmd>,
}
```

Executor 直接执行声明的清理命令，不再探测 `Makefile` / `CMakeCache.txt`：

- `clean = []`：不清理。
- `clean` 非空：按顺序执行清理命令。

清理仍然只在签名发生变化时触发，构建跳过逻辑、产物检查和签名落盘保持原样。

新增：

```rust
run_clean(...)
```

只负责执行显式清理命令和记录日志；它不探测 Makefile、CMakeCache 或其他项目文件。

清理命令失败保持现有的尽力清理策略，记录输出，不改变错误处理语义。

同时删除 `clear_make()` 和 Executor 中所有与 CMake 文件名有关的判断。

CMake Flow 的清理是删除独立构建目录（§3.2），生成一条 `rm -rf <build_dir>` 的 Shell 命令，
目录由 phprt 生成并用 `shell_quote` 转义。

分阶段迁移期间，尚未迁移的 recipe 的 `clean` 为空（不清理），直到该 recipe 完成迁移；
本项目无兼容负担，接受这一短暂差异。

最终 Executor 不需要知道构建方式。

---

## 7. 与 Kind 的边界

Kind 继续负责：

- Dep、Tool、Product、Component 的节点身份。
- 安装前缀。
- 工作目录选择。
- 依赖链接环境。
- 工具环境。
- 构建拓扑与组件顺序。
- 签名输入的节点身份和相关上下文。
- 产物基准目录。
- 产品运行时库整理和 RPATH 部署。

Build Flow 只负责：

- configure 命令。
- 构建命令。
- install 命令。
- clean 命令。

特别注意：

`work_dir()` 的现有特殊处理不能因为引入 Flow 而被破坏。

例如：

- 普通源码项目在自己的解压目录工作。
- 预编译 Go 解压到工具安装前缀。
- xcaddy 在安装前缀执行 `go install`。
- FrankenPHP 没有源码包，由 xcaddy 获取源码并构建。

这些属于现有节点来源和目录语义，不应交给 Flow 改写。

CMake 的 `build_dir` 是 CMake 自己的构建目录，不代替 phprt 当前节点的 `work_dir()`，也不改变安装前缀。

---

## 8. Build Flow 的使用范围与校验

### 8.1 Dep

需要独立构建的 Dep 必须声明 Build Flow。

### 8.2 Tool

需要下载源码或执行构建命令的 Tool 必须声明 Build Flow。

例外：

- `prebuilt=true` 的 Go：只负责下载和解压，不需要 Flow。
- Perl：只由宿主提供，用于工具检查，不产生构建步骤，不需要 Flow。

Perl 应明确声明 `make=[]`，避免继承 `tool_target()` 的默认构建命令。对应地，Tool 校验里
「非 prebuilt 且 `url` 为空且 `make` 为空即报错」要改成按 catalog 是否含同名条目判断：
宿主专用工具（无 catalog 段）豁免这条，只读 `feature_checks`。

宿主工具的豁免必须依据其实际角色和 catalog 来源判断，不能简单通过 `url` 或 `make` 是否为空判断。

### 8.3 Product

产品必须声明 Build Flow。

FrankenPHP 使用 Script，即使它没有 configure 阶段，也必须明确声明构建方式。

### 8.4 Component

Component 不允许声明 Build Flow。

原因是当前组件的构建方式已经由：

```python
profile.modes[].steps
```

声明。

组件的 `configure` 仍然是 PHP 扩展参数，不能与节点的构建命令混淆。

`phpize` 不在本次范围内，继续使用现有产品 profile。

### 8.5 校验规则

最终需要实现：

1. Dep / Product 必须有 build。
2. Tool 必须有 build，但预编译工具和宿主专用工具豁免。
3. Component 不允许 build。
4. prebuilt 工具不能同时声明 build。
5. CMake Flow 必须声明 `tools=["cmake"]`。
6. Script Flow 必须显式声明 clean。
7. Autoconf 的 script 不能为空。
8. CMake 的 build_dir 不能为空。
9. CMake 的 build_dir 必须与源码目录分离，不能指向源码目录或源码目录的上级。
10. 已迁移目标不能同时使用新 build 声明和旧 configure/make 声明。

---

## 9. 分阶段实施

### 阶段 0：建立 Flow 基础设施

新增：

- `src/flow/`
- `BuildFlow`
- `FlowPlan`
- Starlark 的 `autoconf`、`cmake`、`script` 构造函数
- `Target.build`
- `Step.clean`（`Vec<Cmd>`）

这一阶段不迁移任何现有 recipe。

旧的 `configure` / `make` 生成逻辑暂时保留，作为未迁移节点的临时路径，直到阶段 4 移除。

`build` 不设置默认 Script，也不改变旧字段语义。

要求：使用当前 recipes 时，构建命令、plan 输出、签名行为与修改前保持一致。

### 阶段 1：迁移 CMake

先迁移 aom，再迁移其余 CMake 依赖。

CMake 默认采用独立构建目录：

```text
源码目录：
{build}

默认构建目录：
{build}/cmake-build
```

aom 保留原来的独立目录：

```text
{build}/aom-build
```

迁移时：

1. 将 CMake 固定骨架从 recipe 移到 CMake Flow。
2. 保留所有原有 `-D` 参数。
3. 默认把 `-B` 指向独立构建目录。
4. 保留 aom 的独立 build_dir。
5. build、install、clean 必须使用同一个 build_dir。
6. 保留原有 `tools=["cmake"]`。
7. CMake Flow 清理整个独立构建目录，不再逐个删除缓存文件。

当前已有 11 个依赖使用源码内构建，迁移后源码目录里残留的旧 CMake 生成文件
（`CMakeCache.txt` / `CMakeFiles/` 等）变成无害孤儿，不影响新的独立目录构建，无需专门清理。
本项目无兼容负担，需要干净时直接整棵重解压即可。

### 阶段 2：迁移 Autoconf

迁移：

- Dep 中的标准 configure 项目。
- OpenSSL 的动态 `./config` / `./Configure`。
- autoconf、patchelf 工具。
- PHP、Nginx 产品。

迁移规则：

- Dep 原来 `configure[0]` 是程序名，将它迁移到 `script`。
- Tool / Product 原来没有程序名的参数列表，使用默认 `./configure`。
- 已经写了 `./configure` 的，移到 `script`，不再作为普通参数。
- OpenSSL 根据版本线动态选择脚本名。
- 每个节点的 make 命令必须与旧 recipe 的实际命令一致，不能使用统一默认值替代。

清理方式也必须确认项目确实支持 `make distclean`。

### 阶段 3：迁移 Script

迁移所有不符合固定骨架的项目：

- ICU
- watcher
- LuaJIT
- lua-resty-core
- lua-resty-lrucache
- xcaddy
- FrankenPHP

明确声明每个目标的 configure、make 和 clean。

保留原有命令内容、工作目录、环境和安装前缀语义。

### 阶段 4：移除旧机制

所有 Dep、Tool、Product 完成迁移后：

1. build 改为必填，保留规定的豁免。
2. 移除旧的 Dep / Tool / Product configure / make 声明入口。
3. 保留 Target.configure，因为 Component 仍然需要它；`Target.make` 整体删除
   （Component 不用 make，走 profile.steps）。
4. 删除旧的构建命令生成分支。
5. 删除 Executor 文件名探测和旧清理机制（`Step.clean` 已是 `Vec<Cmd>`）。
6. `render.rs` 与 `build.rs` 全部使用同一个 FlowPlan。

---

## 10. Plan 与实际执行保持一致

当前 `render.rs` 需要输出 configure、make 等计划信息。

迁移后不允许它再自行拼装一套构建命令。

要求：

- `build.rs` 使用 `FlowPlan` 生成实际执行命令。
- `render.rs` 使用同一个 `FlowPlan` 生成展示内容。
- `configure` 展示来自 `FlowPlan.configure`。
- `make` 展示来自 `FlowPlan.commands`。
- Component 继续使用 profile steps 的现有展示逻辑。

`FlowPlan.configure` 是一条 `Cmd`（program + args）；plan JSON 的 `configure` 字段按
`[program, ...args]` 摊回列表，保持现状（第一项是程序名，如 zlib 的 `["./configure", "--prefix=..."]`）。

这样可以避免 plan 展示的命令与实际执行的命令产生分叉。

现有 plan 的展示结构尽量保持，不借此修改 CLI。

---

## 11. 签名与构建目录

签名继续根据最终生成的 Cmd、环境、产物及现有依赖信息计算。

不额外设计新签名机制。

如果迁移前后的实际 Cmd 完全相同，就不应该人为制造签名变化或强制重编。

如果迁移后实际命令或构建目录发生变化，按现有签名机制自然触发重建。

特别注意 CMake：

- `build_dir` 的变化会改变实际构建输入和缓存位置。
- 首次从源码内构建迁移到独立构建目录会改变 `build_dir`，签名变化沿 `dep-sig` 级联到
  整个依赖闭包，是一次性全树重编。本项目无兼容负担，直接接受，不必为保持旧签名
  继续保留源码内构建参数。
- 清理操作本身不应被当成新的构建产物输入。
- 不改变 phprt 现有的节点工作目录布局。

CMake 默认独立构建目录属于 Build Flow 的构建行为，不需要为此重构整体 `layout.rs`。

---

## 12. 文档同步

落地后同步：

| 文档 / 文件 | 修改内容 |
|---|---|
| `docs/design/CONTRACT.md` | Dep / Tool / Product 的 build 声明契约 |
| `docs/design/RECIPES.md` | Flow 声明位置和使用方式 |
| `docs/design/DESIGN.md` | Build Flow 在整体架构中的位置及职责 |
| `recipes/defs.star` | 新增三个 Flow 构造函数，调整 Dep / Tool / Product 声明 |
| `crates/build/src/lib.rs` | Executor 清理契约说明 |
| `docs/agents/*` | 更新 Agent 使用 recipe 的相关说明 |

`docs/README.md` 中的方案状态同步更新。

---

## 13. 实施原则

1. 以当前实际 recipe 为基准迁移，不重新设计现有产品构建逻辑。
2. 不为了抽象统一而改变现有构建、安装命令。
3. 不把 Kind 的目录、前缀、工具和依赖职责迁入 Flow。
4. 不把 Component 的 profile.steps 强行迁入 Flow。
5. 不新增 `extra_steps`、`extra_env` 等后门。
6. 不新增通用构建框架或多余的阶段抽象。
7. 不自动注入工具依赖，不自动转换 Feature 参数。
8. CMake 默认采用独立构建目录，源码目录与构建目录分离。
9. 不在本次重构中顺手改变其他构建目录、产物、签名和 CLI 语义。

本次最终要实现的是：

**Kind 决定节点角色，Build Flow 决定构建方式，Recipe 声明构建契约，Executor 负责执行。**

Rust 核心不再通过 Kind 判断一个 Dep、Tool 或 Product 应该如何生成 configure、build、install 和 clean 命令。
