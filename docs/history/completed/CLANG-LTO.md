# Clang 支持、编译器选择与 LTO

状态：已完成（2026-12-30 归档）。任务 1（GCC LTO）见 [GCC-LTO.md](GCC-LTO.md)；
任务 2（宿主 Clang 选择、探测与冒烟测试、CC / CXX / CMake 注入、`llvm` binutils 与 Strip
分组、`toolchain(clang = [...])` 档位、`compiler_conflicts`）和任务 3（Clang thin LTO 配方、
LLVMgold.so 探测、lld、LTO 时 `--strip-debug`、PHP ifunc 绕过、GreatSQL `lto = "self"`）
已落地，现行行为见 [USER.md](../../manual/USER.md) 和 [TOOLS.md](../../design/TOOLS.md)。

宿主缺 Clang 的处理：缺命令进 `host commands` 并给出装包命令，OCI 构建实例自动装包；
`libstdc++` 头文件、crt、`libgcc` 不逐项探测，由 C / C++（`<iostream>`）编译链接冒烟测试
覆盖，失败时报编译器原始输出。fedora43、debian13、ubuntu24.04、openEuler 24.03、
almalinux9 / 10 的 OCI 实例均验证通过（`tests/ci/history/20261224-1200-clang-oci-nginx/`、
`20261225-1730-ubuntu-oci/`、`20261225-1900-el-oci/`、`20261230-1230-clang-lld-oci/`）。

未实现并移出本方案：§7 的受管 LLVM 工具链下载（catalog 预编译包、clang / lld /
llvm-ar 版本组、宿主优先、离线不可用），并入 [TOOLCHAIN.md](../../plan/TOOLCHAIN.md)。

与正文不同的现行行为：Linker 不再由 bundle `[toolchain] linker` 选择，改为跟随编译器族
（`[compilers.gcc] linker = "bfd"`、`[compilers.clang] linker = "lld"`），`--linker` 强制
覆盖；clang + bfd（LLVMgold）只在用户显式 `--linker bfd` 时出现，ThinLTO 下有
`_tsrm_ls_cache` TLS 链接问题（`tests/ci/history/20261230-1230-clang-lld-oci/`）。
下文 §3.2、§6、任务 3 里关于 bundle Linker 偏好与 `allowed_linkers = ["bfd", "lld"]`
的描述按当时设计保留，不代表现状。

## 1. 目标

| 目标 | 判据 |
| --- | --- |
| 普通用户无感知 | 不传新参数时所有选择、参数和构建路径与现在一致 |
| 专业用户可切换 | `--toolchain clang` 让本次安装使用 Clang；不合法时明确报错 |
| 一次构建只用一个编译器族 | 产品、依赖、组件和扩展都由同一个选中的编译器族构建，不出现同树混用 GCC 和 Clang |
| 包只声明兼容性 | recipe 声明支持和冲突的范围，不能自行指定或切换编译器 |
| 冲突在构建前报错 | 选中的编译器违反任一节点声明时，解析阶段直接失败并指出节点和原因 |
| 不复写相同配置 | 新增 Clang 支持不改动没有真实差异的 recipe |
| 选择可解释、可复现 | plan / show 显示实际编译器及来源；state、构建文件和缓存键记录实际身份 |
| 可自动提供编译器 | 宿主没有所需 Clang 时可从 catalog 提供受管工具链；离线或不可提供时按规则失败或回退 |

非目标：同一次安装里不同节点分别用 GCC / Clang；按节点覆盖编译器意图；跨编译器族的
LTO 互操作；从源码构建 LLVM；跨平台交叉编译；`clang-cl` / MSVC；`libc++` 作为默认
运行时；自动调用发行版包管理器安装编译器；构建失败后换一个编译器重试。

## 2. 选择与声明分开

只有两层角色：

| 角色 | 谁能做 | 内容 |
| --- | --- | --- |
| 选择编译器 | CLI、state、Bundle | 本次安装用哪个编译器族、版本来源和回退顺序 |
| 声明兼容性 | recipe 的节点 | 该节点支持哪些编译器族/版本，和哪些冲突；族专属编译参数 |

**recipe 不能选择编译器，也不能在冲突时自行换一个。** 一个节点写“只能用 Clang”，
意思是“选 GCC 时本次安装不合法”，不是“这个节点自己改用 Clang”。

编译器对整个本次构建的**目标节点**（产品、依赖、组件、扩展）只有一个选择；构建期工具
仍按宿主工具链构建，不受影响。

## 3. 用户模型

### 3.1 默认、切换和持久化

```bash
phprt install php@8.5                              # 默认，保持现有 GCC 行为
phprt plan php@8.5 --toolchain clang               # 只预览
phprt install php@8.5 --toolchain clang            # 本次安装用 Clang
```

- `--toolchain` 的取值是编译器族名，首期支持 `gcc`、`clang`。它是 CLI 的硬要求：只尝试
  指定族，不读 Bundle 回退链。
- 未指定时默认 `gcc`。默认路径继续沿用现有的 `CC` / `CXX` 环境变量和 profile 规则；
  一旦存在显式选择（CLI / state / Bundle），环境里的 `CC` / `CXX` 不再覆盖选择；recipe
  里写死的异族编译器与选择冲突时报错。
- 与 `--linker` 一样持久化到 state。已安装实例切换编译器族需要
  `install --reinstall --toolchain clang` 或 `--reset`，不能在已装树上增量混用。

### 3.2 Bundle 偏好与回退

```toml
[toolchain]
compiler = "clang"
compiler_fallback = ["gcc"]
linker = "lld"
linker_fallback = ["mold", "system"]
```

- `compiler` 是 Bundle 的偏好，`compiler_fallback` 是有序回退链。
- 候选必须同时满足三件事，才算可用：当前环境能探测到或能从 catalog 提供；满足全部
  节点声明的兼容范围；与选中的 Linker / LTO 组合成立。
- 宿主不可用、无法提供，或与节点声明冲突的候选都会跳过，继续下一个，并记录原因。
  全部候选不成立时，汇总报出每个候选被拒的节点和声明。回退只发生在选择阶段，构建
  失败不触发回退。
- CLI `--toolchain` 没有回退：不可用或与任一节点冲突直接报错，并提示可用的替代族。
- 实际选中的编译器写入 state；之后重建沿用记录，不重新求回退。编译器后来丢失或
  recipe 约束变化时明确报错并提示重装。

### 3.3 冲突示例

```text
默认意图 gcc，libfoo 的 recipe 声明：只支持 clang
=> 解析阶段报错：libfoo 约束只允许 clang，本次选择 gcc；
   提示：使用 --toolchain clang 或修改 Bundle [toolchain].compiler
```

用户随后指定 `--toolchain clang`，全树改用 Clang；若另一个包声明只支持 GCC，同样报错。
不会出现“PHP 用 GCC、libfoo 用 Clang”的安装树。

## 4. 三层数据

| 层 | 内容 | 归属 |
| --- | --- | --- |
| 编译器选择 | 本次安装选中哪个族、版本来源、回退顺序 | CLI / state / Bundle `[toolchain]` |
| 节点兼容声明 | 某节点支持的族和版本范围、冲突、族专属参数 | recipe |
| 全局运行库轴 | 目标 triple、C++ 标准库、底层运行时基线 | 安装实例唯一 |

首期全局运行库轴固定为：与现有 GCC 构建相同的 `libstdc++` 和 `libgcc` 基线。也就是说，
Clang 只替换编译器和它的驱动参数，不更换安装树的 C++ 运行时；需要 `libc++` 或
`compiler-rt` 是单独的全局选项，不由 recipe 声明切换。

### 4.1 能力表

在 `packages/toolchain.toml` 增加编译器族声明和注入方式，机制与现有 Linker 能力表
相同：

```toml
[compilers.gcc]
cc = "gcc"
cxx = "g++"
binutils = "gnu"

[compilers.clang]
cc = "clang"
cxx = "clang++"
binutils = "llvm"
```

- 每族一个段，C 和 C++ 共用同一个族版本；不再另设 `clangxx` 段。recipe 的版本档位
  按族分组。
- `binutils` 跟编译器族一起选：Clang 的归档工具需要 `llvm-ar` 等，GCC 的 LTO 归档需要
  `gcc-ar`；不能只换 `CC` / `CXX`。
- 自动下载源、版本、sha256 属于 catalog 的包数据，不写进能力表。
- 探测不只看 `--version`：要做一次 C 和一次 C++ 的编译加链接冒烟测试，确认头文件、
  运行时库和 crt 对象可用，避免“有 clang 但缺 `libstdc++` 开发文件”在构建中途才失败。
- Flow 的注入方式也在 `packages/toolchain.toml` 声明。autoconf / script 走 `CC` / `CXX`，
  CMake 走 `CMAKE_C_COMPILER` / `CMAKE_CXX_COMPILER`；编译器注入在 sccache 包装之前
  完成，包装的是最终选中的真实命令路径。recipe 若自行转发环境变量，需要显式包含这些值。

### 4.2 recipe 声明

recipe 默认不声明编译器专属信息，继承能力表里的全局基线。只在真实差异时声明：

- **支持范围**：该节点需要某族的最低版本或版本区间，或禁止某族/版本（冲突）。
  必须附带原因，用于报错和 `show`。
- **族专属参数**：只有该族在该版本范围才需要的参数，例如 GCC 14 以上才追加的
  `-std=gnu17 -Wno-error=...`。参数是数据，不在 Rust 里按编译器名硬编码。
- **共享基线不写进 recipe**：每族的默认最低版本等写一次在能力表，不为每个包复制一份
  `clang = [min=...]`。没有声明的节点视为支持全局基线；确实不支持的节点写冲突。
- 产品可以声明，依赖和组件也可以收窄兼容范围（只做断言，不提供族专属参数，沿用现有
  规则）；任何声明都只参与校验，不改变选择。

不采用从 GCC 版本推算 Clang 版本的换算。两个版本号体系无关；带参数的档位（某 GCC
版本的警告处理）往往没有 Clang 对应项。只有真正的通用能力（如需要某个 C++ 标准）才
适合抽成编译器无关的能力名，再由能力表映射到各族的版本和参数；首期不预先设计整套
能力分类。

## 5. 解析与校验流程

1. 按优先级确定编译器候选链：CLI 单值硬要求 > state 已记录值 > Bundle `compiler` +
   `compiler_fallback` > 默认 `gcc`。
2. 对每个候选做环境和获得性检查，探测或受管提供见第 7 节。
3. 候选对全图做兼容校验：读取所有目标节点（产品、依赖、组件、扩展）对该族的支持范围
   和冲突声明，也必须满足 Linker / LTO 组合约束。
4. 第一个全部通过的候选生效；CLI 无回退，Bundle 按回退链继续，全部失败汇总报错。
5. 选中的实际编译器写入 state、plan 和构建身份；任何节点都不能在此之后改用别的族。

校验发生在下载受管工具链和开始构建之前；`plan` 不下载、不写 state，但执行同样的
可用性和兼容性判断。

## 6. 与现有机制的关系

- **Linker**：`--toolchain` 选的是一整套工具链，Linker 是其中一项。选择顺序为
  `--linker` > `[compilers.<族>] linker`（gcc 为 `bfd`，clang 为 `lld`），Bundle 不配置
  Linker；工具链自带的 Linker 是硬要求，缺工具报错、不回退。`--linker` 由用户自己
  决定，可覆盖工具链默认值。Clang LTO 搭配 bfd 时仍探测 `LLVMgold.so`。
- **Binutils**：`ar` / `ranlib` / `nm` 随选中的编译器族一起确定；GCC 与 Clang 各用自己
  的一组（含 LTO 时对应的 `gcc-ar` / `llvm-ar`）。
- **Strip**：`[strip]` 增加 `llvm` 分组，与现有 `gnu` 分组并列。Strip 工具按本次选中的
  编译器族选择。LTO 的 bitcode 归档不能被 GNU strip 处理，开启 LTO 时静态库归档是否
  跳过由第 6.1 节规定，不能直接套现有 GNU 静态库参数。
- **编译参数**：现有产品档位的参数仍由产品声明并作用于目标节点；只有与选中的编译器
  族匹配的档位参与，异族档位不生效。公共注入仍由 Flow 在 Rust 侧统一做。
- **sccache**：包装的是最终选中的编译器路径；CMake 节点用 `CMAKE_*_COMPILER_LAUNCHER`，
  不把包装命令塞进 `CC` / `CXX`。
- **工具节点**：构建期工具仍按宿主工具链构建，不继承产品编译器选择。
- **state**：记录用户偏好、实际选中的族/版本/可执行文件/来源，以及 Bundle 回退原因。
  后续命令沿用记录；不允许在已装实例上换族，除非显式 `--reinstall` / `--reset`。

### 6.1 LTO

因为整个构建只有一个编译器族，LTO 不再存在 GCC 与 Clang 同链接单元混用的问题。

### 默认值来自 Platform Bundle

LTO 的默认值和 Linker、Strip 一样不写死在代码里，也不写进 `packages/toolchain.toml`：
和 Strip 一样分两个独立作用域。Platform Bundle 的 `[toolchain.lto]` 只给
Build Environment LTO（Dep）平台默认值；Product LTO（Product、组件、扩展）的默认值
只由 Product / Series Bundle 的 `[product_build.lto].enabled` 决定，不写按关闭，
不继承 Platform 开关（和 Strip 的 Product 覆盖同构，只能覆盖 `enabled`，不能写参数）。
两个位置都只声明“是否启用 LTO”，不声明薄/全量模式，也不写具体参数；不同发行版的
默认策略本来就不同，按平台/产品分别声明：

```toml
# bundles/platform/fedora43.toml
[toolchain]
linker = "system"

[toolchain.lto]
enabled = true        # Fedora 的依赖构建默认启用 Build Environment LTO

# bundles/platform/debian13.toml
[toolchain]
linker = "mold"
linker_fallback = ["system"]

[toolchain.lto]
enabled = false       # Debian 没有稳定的默认 LTO 方案，不启用依赖 LTO
```

- **LTO 的配方只写在 `packages/toolchain.toml`**：每个编译器族自己的参数、归档工具、
  Linker 要求和插件约束都在能力表的 `[compilers.<族>.lto]` 里，这是唯一的做法来源。
- **Bundle 只写是否默认启用**：`[toolchain.lto].enabled` / `[product_build.lto].enabled`
  是布尔值，不写参数、工具或跨族模式；未写的 Bundle 按关闭处理。
- Fedora 默认开启的是依赖的 Build Environment LTO，只写在 `fedora43.toml` 的
  `[toolchain.lto]`，不写成 phprt 的全局默认，也不自动启用 Product LTO；需要默认开启
  Product LTO 的产品在 Product Bundle 写 `[product_build.lto] enabled = true`（例如
  nginx、GreatSQL），未配置的 Product Bundle（例如 PHP）按关闭处理。该启用策略只决定
  “开不开”，实际参数随所选编译器族取。
- Debian 目前没有默认 LTO 的稳定做法，`debian13.toml` 明确保持关闭，不能因为 Fedora
  开了就跟着开。需要时由用户显式打开并自行承担验证责任。
- 未写 `[toolchain.lto]` 的 Platform Bundle 的 Build Environment LTO 按关闭处理；
  未写 `[product_build.lto]` 的 Product Bundle 的 Product LTO 按关闭处理，不读取
  Platform 的 `[toolchain.lto]`。两个作用域各自按优先级 CLI > state 已保存值 >
  Product Bundle 默认（仅 Product） / Platform Bundle 默认（仅 Build Environment）>
  关闭解析；state 记录两套实际生效值，沿用现有 Bundle 切换规则。
- **PHP 的 Product Bundle 不配置 `[product_build.lto]`，默认关闭 Product LTO**：Zend
  在 LTO 下曾需要专门的 GCC 全局寄存器兼容处理；PHP 8.6 由上游 `Zend.m4` 处理，
  7.4–8.5 由 recipe 动态补固定寄存器 LDFLAGS（见
  [PHP-LTO](PHP-LTO.md)），显式 `--lto` 已按该方案支持。所以
  `fedora43` 的依赖 LTO 开启不会破坏现有 PHP 安装；nginx / GreatSQL 通过 Product
  Bundle 的 `[product_build.lto] enabled = true` 默认开启 Product LTO。本 Clang LTO
  任务不改变 PHP 的默认关闭，也不把 GCC 的固定寄存器参数套到 Clang 上。
- 在开启 LTO 的平台上切换编译器要重新按新族的配置校验整套组合：例如 `fedora43` 的
  `enabled = true` 配上 `--toolchain clang` 后，按 Clang 的 LTO 条目校验 Linker 和
  插件/工具是否存在；宿主 Fedora 43 的 bfd 加 `LLVMgold.so` 可消费 Clang thin LTO，
  若换成不带该插件的受管工具链或只允许 lld 的组合则解析期报错，提示换 Linker 或关闭
  LTO。不自动换 Linker，不把 GCC 的 `-flto=auto` / `gcc-ar` 用在 Clang 上，也不因换了
  编译器就悄悄关掉平台 LTO。

### CLI 开关与持久化（对齐 Strip）

LTO 是安装实例的持久构建策略，不是一次性命令开关，和 Strip 采用同一套传递方式：

| 项 | 规则 |
| --- | --- |
| CLI 开关 | `--lto` / `--no-lto` 只覆盖 Product LTO；`--lto-build-environment` / `--no-lto-build-environment` 只覆盖 Build Environment LTO；同组互斥，不带模式或参数 |
| 接受命令 | `install` / `update` / `plan` 接收四组开关；`add` / `remove` 沿用 state 中的策略，不接收开关 |
| 做法来源 | 启用后按当前选中的编译器族从 `packages/toolchain.toml` 取该族自己的 LTO 参数、归档工具和 Linker 约束；不由 CLI 或 Bundle 提供参数 |
| 优先级 | 每个作用域各自：CLI 开关 > state 中已保存的 `enabled` > Product Bundle 默认（仅 Product）> Platform Bundle 默认 > 关闭；优先级与 Strip 的覆盖层次一致 |
| 持久化 | 首次安装按有效配置解析；安装成功把 `lto.product.enabled` / `lto.build_environment.enabled` 写入 state；`plan` 只预览，不写 |
| 重装与重置 | `--reinstall` 保留 state 中的两组 LTO 策略（切换 Platform Bundle 也保留，和 Strip 相同）；要采用新 Bundle 的 LTO 默认值用 `--reset` |
| 旧 state | 缺失顶层 `lto` 的已安装实例两个作用域按关闭处理；v15 单一 `lto.enabled` 迁移为两个作用域都取旧值；尚未安装的实例按当前 Platform Bundle 默认解析 |
| 导出 | `scheme` / `scheme --lock` 的导出命令末尾始终带显式的 `--lto`/`--no-lto` 和 `--lto-build-environment`/`--no-lto-build-environment` |

说明：

- `--lto` / `--lto-build-environment` 在 Debian 这类默认关闭的 Bundle 上启用时，使用
  **当前选中编译器族**的 LTO 做法；不会从别族借模式或参数。GCC 和 Clang 各自的 LTO
  参数都在能力表里，CLI 只传“开/关”。
- 开关只决定是否启用 LTO；该族 LTO 与 Linker 的合法性按能力表在解析期校验。
  `--lto` 或 `--lto-build-environment` 与当前编译器/Linker 组合不合法时报错（例如要求
  Clang LTO 但当前 Linker 既不是 lld、也没有可用的 `LLVMgold.so` 插件），对应的
  `--no-lto` / `--no-lto-build-environment` 可以显式关闭平台默认而不换编译器。
- LTO 开关独立于 `--toolchain`、`--linker`、`--static`：各自记录和求值，最后一起做组合
  校验；改变编译器不会自动改 LTO 开关，改变 LTO 也不会自动换 Linker。
- `plan` 显示有效值及来源（CLI / state / Platform Bundle），并显示**所选编译器族**实际
  采用的 LTO 参数、归档工具和 Linker 要求；解析不写 state，安装成功才持久化。

### `packages/toolchain.toml` 里的 LTO 配方

映射机制在 `packages/toolchain.toml`，配方本身也写在这里。不设跨族的 `thin` / `full`
通用开关；每个编译器族用自己的条目描述它实际怎么做 LTO、需要什么工具，Bundle 只从
`[toolchain.lto].enabled` 决定是否采用该族的配方：

以下按 Fedora 43 x86_64 容器实测（`redhat-rpm-config 343-14`、GCC 15.3.1、
Clang/LLVM 21.1.8、binutils 2.45.1）：

```toml
# GCC：Fedora 的 %_gcc_lto_cflags 是 "-flto=auto -ffat-lto-objects"。
# GCC 链接驱动自己加载 liblto_plugin.so 并识别 GIMPLE LTO 对象，不需要在 LDFLAGS
# 再重复 -flto（实测无 -flto 的 gcc 链接也能消费 LTO 对象）。
[compilers.gcc.lto]
compile = ["-flto=auto", "-ffat-lto-objects"]
link = []
archive_tool = "gcc-ar"
allowed_linkers = ["system", "bfd", "mold"]

# Clang：Fedora 的 %_clang_lto_cflags 是 "-flto=thin -ffat-lto-objects"。
# 与 GCC 不同，Clang 在最终链接时必须再传 -flto=thin，否则驱动不加载 LLVMgold：
# 非 fat 对象会报 file format not recognized，fat 对象则会静默退回原生代码。
# Fedora 在 %toolchain == clang 时把这两个参数加进 %build_ldflags 正是这个原因。
# 实测宿主默认 bfd + /usr/lib64/LLVMgold.so（bfd-plugins 符号链接）可链接，
# lld 也可；LLVMgold 不是 lld 的替代品，存在与否要探测，不能只按 Linker 名字判断。
[compilers.clang.lto]
compile = ["-flto=thin", "-ffat-lto-objects"]
link = ["-flto=thin", "-ffat-lto-objects"]
archive_tool = "llvm-ar"
allowed_linkers = ["bfd", "lld"]
```

补充事实（来自 Fedora 43 的 `redhat-rpm-config` 宏）：

- `%_lto_cflags` 按 `%toolchain` 选择上面两套之一；默认 `%toolchain gcc`。`riscv64`
  上两族都关闭；`%define _lto_cflags %{nil}` 可整体退出。`-ffat-lto-objects` 是
  Fedora 出于谨慎加的，用来保留原生代码，配合下面的 LTO 专用 strip。
- `%_general_options` 含 `%{?_lto_cflags}`，即编译选项带 LTO；GCC 的 LDFLAGS 不加，
  Clang 通过 `%_clang_extra_ldflags %{?_lto_cflags}` 单独补进 LDFLAGS。
- 归档工具名和允许的 Linker 名单属于本方案的设计字段，不是 Fedora 宏直接声明的；
  参数和“Clang 链接必须带 LTO 参数、GCC 链接不需要”是实测事实。

规则：

- 每个编译器族必须有自己的 LTO 条目，否则该族不支持 LTO；在要求 LTO 时选中没有条目
  的族，解析期报错，不能降级成非 LTO 继续。
- 某族内部存在多种 LTO 做法（例如 Clang 的 thin 与 full）时，差别留在该族的能力条目
  里，首期由能力表固定为一种默认做法。以后要暴露选择，也只能作为该族自己的可选配置，
  不能变成 Bundle / CLI 的跨族 `mode = thin|full` 字段。
- LTO 要求的 Linker 不满足时解析期报错，提示改 Linker 或关 LTO。
- 选中的编译器与某个节点声明冲突时仍然报错，不会因为要开 LTO 就把该节点换族或用
  非 LTO 绕过。要静态构建带 Clang-only 依赖的产品，需要整体选择 Clang，再由 Clang
  自己的 LTO 条目决定参数和 Linker，不能继续用 GCC 的 LTO 参数。
- GCC 和 Clang 的 LTO 做法、编译器版本和插件版本进入缓存键。Strip 不能直接套普通
  静态库参数；Fedora 43 的做法是在安装后处理阶段运行 `brp-strip-lto`，对构建根里的
  `.o` / `.a`（排除程序、共享库和内核模块）执行
  `strip -p -R .gnu.lto_* -R .gnu.debuglto_* -R .llvm.lto -N __gnu_lto_v1`，保留
  fat 对象里的原生代码并移除 LTO 段。首期若不实现 LTO 专用 strip，则 LTO 开启时跳过
  静态库归档的普通 strip；后续实现该步骤时要按族验证段名和保留原生代码的效果。

## 7. 自动提供与回退

- 宿主优先：每个候选族优先使用探测通过的宿主编译器（探测按 §4.1 做冒烟测试）。
- 受管工具链：catalog 可声明预编译 LLVM 发行包（按平台、架构、glibc 上界等条件提供）
  及校验值。需要时下载解压到共享工具链缓存，不进产品安装树，不写进 state 的产品身份。
  受管包把 Clang、lld、`compiler-rt`、`llvm-ar` 等作为同一版本组提供，不能各取最新。
  不在构建时从源码编译 LLVM；不调用发行版包管理器。GCC 首期只支持宿主探测，不做受管包。
- 选择的族可以有多个可用版本时按能力表排序；选中的具体版本和路径写入 state，节点
  声明只做校验，不单独挑版本。
- `plan` 只报告“将下载哪个版本”，不实际下载；`install` 才下载，下载或校验失败视为该
  候选不可用，不落半成品。
- 离线或禁用下载时受管候选不可用，Bundle 可走 fallback；全部候选不可用或约束冲突时
  报错，不绕过声明。

## 8. 身份、缓存与展示

- `build.json` 和区分变体依赖的 `build_id` 包含实际编译器身份：族、版本、可执行路径、
  triple、选中的档位参数、binutils 族；LTO 时再含该族实际采用的 LTO 参数与插件版本。
- 产品完成 marker 摘要包含编译器身份、实际生效的 LTO 配置及 Linker / Strip 有效配置。
- 同一依赖被 GCC 和 Clang 构建时落在不同缓存条目；切换编译器族不复用旧条目，已装
  实例换族要求重装。
- `show` / `plan` 的 toolchain 段显示族、版本、来源（host / managed）和选择依据；触发
  Bundle 回退时逐候选显示被跳过的原因。缺编译器时指出缺哪个命令，并和现有缺失工具
  汇总保持同一输出位置。
- `scheme` 导出时带上本次选择对应的 `--toolchain` 和 `--linker` 参数，不依赖用户重新
  推导。

## 9. 设计依据

- **Spack**：语言是虚拟依赖，recipe 声明 `depends_on("c")` / `depends_on("cxx")`，编译器
  包提供这些虚拟依赖；用户用 `%c,cxx=llvm@19` 或 `toolchains.yaml` 的带条件预设选择。
  包只在确有冲突时写 `conflicts("%gcc@14:")`，专属参数放在条件 `flag_handler`。借的是
  “recipe 不写通用档位、能力有集中来源、冲突和参数是显式例外、编译器是构建身份的一部分”；
  不借每个节点各选提供者和求解器回溯，因为 phprt 一次安装只有一个产品树和一个编译器选择。
- **static-php-ci**：固定版本的预编译工具链和按包显式补丁。借的是提供受管预编译编译器
  和成组固定版本；不把它的具体补丁当成通用规则。
- **static-php-cli**：Unix 上默认**不**开 LTO，文档记录运行时收益约 2%，但 ThinLTO
  构建时间约翻倍、Full LTO 约七倍，并会暴露依赖归档不兼容和包 bug；其方向是限定范围
  的 LTO（只覆盖 PHP 核心与源码树内扩展、单一编译器族、一致的 `-flto=thin`，不是全局
  开关）。Issue #838 记录了 GCC 使用 global registers 时 LTO 失败，以及 PHP 旧版本
  需要上游兼容才能用 LTO。PHP 的 LTO 方案以这份经验为准，任务 1 不拿 PHP 做全局 LTO
  验收。
- **vcpkg**：编译器与 flag 由工具链文件集中注入，port 一般不自己挑编译器，ABI 哈希包含
  工具链与参数。借的是注入集中和缓存身份包含实际编译器。

## 10. 三个大任务

顺序固定为任务 2、任务 3：先添加 Clang（不含 Clang LTO），再加 Clang 的 LTO。
任务 1（GCC LTO / Fedora 43 方式）已完成，见
[GCC-LTO.md](GCC-LTO.md)；任务 2 复用其 LTO 策略、CLI/state/Bundle
和注入通道。

### 任务 2：添加 Clang（不包含 Clang LTO）

状态：已完成宿主选择、探测、CC/CXX/CMake 注入、state/scheme/plan 展示、
OCI 自动装包验证（见 `tests/ci/history/20261224-1200-clang-oci-nginx/`）、`llvm`
binutils / Strip 分组、recipe 的 Clang 档位与 `compiler_conflicts` 声明和全图校验
（见 `tests/ci/history/20261224-1900-clang-llvm-binutils/`）；剩余受管 LLVM 下载与
完整矩阵验证仍待实现。现有 recipe 暂未发现需要声明冲突的节点，PHP 的 Clang 告警
参数适配写在各系列 `_profile.star` 的 `CLANG_WARNING_PREPARE`。

目标：默认仍是 GCC；用户可以显式选择 Clang 并用它构建整棵目标树，但 Clang 暂不支持
LTO。本任务包含完整的编译器选择、声明校验、工具链配套和受管提供。

范围：

- **编译器族声明与选择**：`packages/toolchain.toml` 增加 `[compilers.gcc]` /
  `[compilers.clang]`（`cc`、`cxx`、`binutils` 与 Flow 注入声明）；增加 `--toolchain
  gcc|clang`、Bundle `[toolchain] compiler` / `compiler_fallback`、state 记录和 `scheme`
  导出。默认不选时保持现有行为。
- **探测与配套**：C / C++ 编译加链接冒烟测试；Clang 依赖宿主 `libstdc++` 头文件、crt 和
  `libgcc` 的探测与报错；Flow 注入（`CC` / `CXX`、CMake 编译器变量）、sccache 包装顺序、
  `ar` / `ranlib` / `nm` 的 `llvm` 组；Strip 增加 `llvm` 分组、参数校验和 state 记录。
- **recipe 约束**：实现节点“兼容范围 / 冲突 / 族专属参数”的声明语法与全图校验；冲突
  在解析期报错，不按节点换编译器；补齐现有产品、依赖、组件的 Clang 声明和参数；环境
  `CC` / `CXX`、profile 写死编译器与显式选择的冲突审计；`audit` 离选校验。
- **受管提供与回退**：catalog 的 LLVM 预编译包、共享工具链缓存、版本组（Clang、lld、
  `LLVMgold.so`、`llvm-ar`、`llvm-strip` 等）、宿主优先、离线行为、全图约束过滤候选、
  Bundle 回退原因和 state 记录。GCC 首期只做宿主探测。
- **与任务 1 的 LTO 关系**：现行 LTO 策略（含 Product / Build Environment 两个作用域）和 CLI/state 不改。Clang 这时没有
  `[compilers.clang.lto]`，因此选择 Clang 且任一作用域 LTO 有效启用时，按“该族没有
  LTO 配方”在解析期报错，提示关对应作用域（例如 `fedora43` + `--toolchain clang`
  需同时 `--no-lto --no-lto-build-environment`；PHP 产品已关 Product LTO，只需
  `--no-lto-build-environment`；`debian13` 关闭 LTO 时可直接用 Clang）。不因为换 Clang
  自动关 LTO，也不给 Clang 套 GCC 参数。任务 3 加上 Clang 条目后，这个报错消失。

验收：

- 不选编译器时 `plan`、构建路径和产物与改造前一致；`fedora43` 默认 GCC LTO 不受影响。
- `debian13` 上 `--toolchain clang` 能完成一次完整安装和运行验证；`fedora43` 上
  `--toolchain clang --no-lto --no-lto-build-environment` 能完成同样验证；缺关闭对应
  作用域时提前报“Clang LTO 尚未支持”。
- 只能 Clang 的测试包在默认 GCC 下报错，`--toolchain clang` 时整树 Clang；只能 GCC 的
  测试包反向报错；Bundle 回退与 CLI 硬要求行为符合 §5、§7。
- 无 Clang 的宿主能按 Bundle 下载受管 Clang 或回退 GCC；下载/校验失败不落半成品；
  Strip、binutils 和 sccache 路径按选中族生效。
- 至少一个完整产品系列在 GCC 与 Clang（非 LTO）下都通过运行时检查；未验证的 recipe
  用声明在 CI 矩阵暴露，不靠猜测放行。

### 任务 3：添加 Clang LTO

状态：配方、插件探测和 PHP / GreatSQL 处理已实现（nginx（Debian 13 实例）、PHP 8.5（Fedora 43，含 ifunc 绕过）、GreatSQL（Fedora 43）
验证见 `tests/ci/history/20261225-0100-clang-lto/`）；`lld` 已进 Linker 能力表并可用于
Clang LTO，LTO 时静态库只做 `--strip-debug` 保留 LTO 段（见
`tests/ci/history/20261225-0300-lld-lto-strip/`）。

目标：给任务 2 选中的 Clang 增加 Fedora 43 方式的 LTO；不改变任务 1 的开关、state、
回退或平台默认，只补 Clang 配方、Linker/插件校验和配套处理。

范围：

- **Clang 配方**：`packages/toolchain.toml` 增加 `[compilers.clang.lto]`：Fedora 43
  x86_64 实测为 `compile = ["-flto=thin", "-ffat-lto-objects"]`、`link =
  ["-flto=thin", "-ffat-lto-objects"]`、`archive_tool = "llvm-ar"`、
  `allowed_linkers = ["bfd", "lld"]`。**链接阶段必须传 LTO 参数**：走任务 1 已定义的
  链接注入通道；最终链接驱动不带 `-flto=thin` 时，非 fat 对象报格式错误，fat 对象则
  静默不使用 Clang LTO。
- **Linker 与插件**：校验 bfd 需要可用的 `LLVMgold.so`，或使用 lld（具体路径和探测方式
  实测确定，不能只凭 Linker 名字断言；`LLVMgold` 由 `llvm-libs` 提供、bfd-plugins
  软链在 Fedora 43 上有效）。受管 Clang 组必须带上对应的 lld / `LLVMgold` / `llvm-ar`；
  插件或 lld 不可用时解析期报错并提示换 Linker 或关闭对应作用域的 LTO。
- **平台/架构例外**：Clang 的 LTO 条目与 GCC 分开声明各自适用平台/架构（Fedora 43
  在 `riscv64` 两族都禁用 LTO）；与任务 1 的 LTO 默认值规则一致。
- **Strip 与身份**：按 Fedora 43 的 `brp-strip-lto` 方式处理 Clang 的 fat `.o` / `.a`
  （移除 `.llvm.lto` 等段并保留原生代码）；Clang LTO 参数、LLVM 版本和插件版本进入
  `build.json`、`build_id`、marker 和缓存键。单编译器约束不变，不引入跨族混链。
- **PHP 不在本任务**：PHP 的 GCC LTO 已由 [PHP-LTO](PHP-LTO.md)
  单独实现，PHP Product Bundle 的 Product LTO 默认关闭保持不变（依赖的 Build
  Environment LTO 仍按平台默认）；Clang LTO 任务不自动给 PHP 启用 Clang LTO，也不
  改变 PHP 的显式 `--lto` 行为。

验收：

- `fedora43` + nginx / GreatSQL 的 `--toolchain clang`（Build Environment LTO 沿用
  平台默认开启，Product LTO 由 Product Bundle 默认开启）能用 Clang 自己的 thin LTO
  配方完成构建、运行和 Strip；`debian13` + `--toolchain clang` 配合 `--lto` /
  `--lto-build-environment` 同样通过。
- 宿主只有 bfd 且有 `LLVMgold.so` 时可链接；只有 lld 时选 `--linker lld` 可链接；
  都没有时提前报错；`--no-lto` / `--no-lto-build-environment` 仍可关闭并通过。
- GCC 的 LTO 与默认行为无回归；任务 1 的开关、state、`scheme`、`--reinstall` /
  `--reset` 语义不变；Clang LTO 与 GCC LTO 各自使用自己的参数、归档工具、Linker 校验
  和 Strip 处理，不互用。
- 关闭 LTO 时 Clang 行为与任务 2 一致；Clang LTO 与任务 2 的编译器/约束/回退组合
  （包括受管工具链）全部复用同一套解析流程。

## 11. 不做与风险

不做：按节点覆盖编译器；同一次安装混用 GCC 和 Clang；从 GCC 版本换算 Clang 版本；
按节点切换 `libc++` / `compiler-rt`；不同编译器族的 LTO 混链；构建失败后自动换编译器；
为兼容而自动安装发行版包；跨平台交叉编译；Fortran / 多语言编译器绑定；把编译器参数
做成 Rust 里的族名判断。

风险：

- Configure 脚本可能按编译器品牌走不同分支，个别包需要自己的族专属参数或声明“不支持
  Clang”；先让声明显式暴露，不在 Rust 里自动加参数。
- Clang 在不同发行版上的 sysroot、默认 PIE、runtime 查找不同；宿主探测必须做真实
  编译链接，受管提供包要限定兼容范围。
- 一个节点的不兼容声明会让整个构建必须切族或失败，这比“自动退到另一个编译器”多一步
  用户选择，但换来可预测、可复现且不会产出混编树；`plan` 的报错和提示要把它说清楚。
