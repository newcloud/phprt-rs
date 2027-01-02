# 编译器 wrapper 合进 phprt：开发计划

状态：第 1～7 步已完成（进度见 §6）；第 8 步验收未做；§9 meson 补丁方案待定。两者都完成后本文件移到 `docs/history/completed/`。

期间发现并修复的问题：runtime-lib 调度漏了 dep feature 的依赖边（`874f083`，libvips 先于 imagemagick configure；
修复前 libzip 也受影响但没报错，见 `tests/ci/sched-check.py`）；tool feature 签名随资源目录位置变（`f361fde`）；
make 4.3 下 wrapper 子目录同名（`6d27dbb`）。

原型记录见 [CC-WRAPPER.md](CC-WRAPPER.md)。本文件是开发依据：只做这里写了的事；开发中遇到和本文件
不一样的情况，先停下来问，再改本文件。

## 目录

- [1. 目的](#1-目的)
- [2. 两条传参路径](#2-两条传参路径)
- [3. 能力、约束、默认、推导](#3-能力约束默认推导)
- [4. 用户能看到的](#4-用户能看到的)
- [5. 做法](#5-做法)
- [6. 步骤](#6-步骤)
- [7. 验收](#7-验收)
- [8. 不做](#8-不做)
- [9. 待定：meson keep_rpath 补丁的风险](#9-待定meson-keep_rpath-补丁的风险)

## 1. 目的

和 Spack 用 wrapper 的原因一样（Spack `cc.sh` 第 13～20 行、第 880～950 行）：依赖的 `-I`、`-L`、
`-Wl,-rpath` 由 wrapper 加在每一次编译器调用上，不靠构建系统传 `CPPFLAGS` / `LDFLAGS`。
软件自己的构建脚本丢掉、覆盖这些变量，都影响不到。

顺带做的：

- LTO 参数（`-flto*`）和 `-fuse-ld=` 也由 wrapper 加在命令行最后，构建脚本覆盖不了（原型 §3）。
- 记录每次编译器调用；`-I` / `-isystem` / `-L` 指向宿主目录时记下来（泄漏审计，只记录）。

不改并发：并发仍由已合并的分层并发和 jobserver 负责，wrapper 不碰 token。

## 2. 两条传参路径

wrapper 是 phprt 内部把参数交给编译器的一种方式。两条路径都是正式能力，都保留、都测，
不让构建只适配 wrapper 一种方式：

| 路径 | 依赖的 `-I` / `-L` / rpath、LTO、`-fuse-ld=` 怎么传 |
| --- | --- |
| wrapper | wrapper 加在每次编译器调用上 |
| 环境变量 | 现在的做法：`CPPFLAGS` / `LDFLAGS` / `CFLAGS`，CMake 另加 `-DCMAKE_*_LINKER_FLAGS`；meson 靠 `rpath_link_flags` 拆成两个参数保住 rpath |

每个节点单独推导走哪条（§3）。环境变量路径的代码不删。

## 3. 能力、约束、默认、推导

照 LTO 的分层（`docs/design/CONTRACT.md`「LTO 策略」）。键名实现时定，写进 CONTRACT.md。

| 层 | 内容 |
| --- | --- |
| 默认 | Platform Bundle 管依赖库，Product Bundle 管产品和组件；开 / 关，不写等于开。Product Bundle 不改依赖库 |
| 约束：recipe | dep / 产品 / 组件 recipe 可声明「必须」或「禁止」wrapper，写法照 `lto = "off"`；不写表示两种都行 |
| 约束：工具节点 | 始终走环境变量；tool recipe 写「必须」报错 |
| 能力：meson | meson 的 tool recipe 声明 feature `keep_rpath`：选中时构建 meson 前打补丁，安装时不改写 rpath（补丁无条件生效，不看环境变量）。宿主 meson 没有这个 feature |
| 约束：Build Flow | `packages/buildflow.toml`（原在 `toolchain.toml`，见 JOBSERVER-MATRIX.md 第 1 步）只写 meson 的一条：`[flow.meson.ccwrap] tool_feature = "keep_rpath"`，即 meson 节点走 wrapper 时，用到的 meson 必须带这个 feature。autoconf / cmake / script 能走 wrapper 是事实，不配置 |
| 意图 | 没有 CLI 参数 |

**推导（每个节点）：**

| recipe 声明 | 默认开 | 默认关 |
| --- | --- | --- |
| 不写 | wrapper | 环境变量 |
| 必须 | wrapper | wrapper，提示一行 |
| 禁止 | 环境变量，提示一行 | 环境变量 |

约束优先，默认让步，被覆盖时 info 级别提示一行，不影响退出码。

**meson 构建的节点：**

| 推导出的路径 | 用哪个 meson |
| --- | --- |
| wrapper（默认开且没禁止，或 recipe 必须） | 带 `keep_rpath` 的自建 meson（没有就构建） |
| 环境变量 | 不带 `keep_rpath` 的 meson：宿主优先，宿主不满足时自建原版 |

- 两种 meson 可以同时存在：工具目录改成和 opt 一样按签名分（见下面「工具目录」），feature 和补丁文件进签名。
- 默认开 wrapper 时，meson 节点也按上表走 wrapper、构建带补丁的 meson；不因宿主有 meson 就改走环境变量。
  meson 只复制 Python 文件，自建成本很小。

**工具目录。** 现在是 `<build-dir>/tools/<名字>-<版本>`（`layout::tool_prefix`，`src/layout.rs` 第 352 行），
同一版本不同构建会互相覆盖。改成和 opt 一样：`<名字>-<版本>-<签名前 8 位>`，目录里写 `build.json`。
所有工具的目录名都会变；phprtv3 全部重建，不做迁移。

**tool feature。** `tool_target()` 加 `features`，声明方式和 dep recipe 的 feature 一样；选择只来自推导
（Build Flow 约束），bundle 不配置 tool feature，也没有 CLI 参数。

**边界：**

1. 同一 recipe 既「必须」又「禁止」：加载时报错。
2. bundled 组件和产品是同一次编译：声明合并到产品节点；「必须」和「禁止」同时出现报错，说明冲突的两个 recipe；
   只有一种就按它；都没写按 Product Bundle 默认。
3. 外部组件（phpize）是独立节点，自己推导，默认看 Product Bundle。
4. 没写约束的包，两种方式编出来视为等价，签名不区分；opt 里的依赖库跨产品复用不看方式。
   两种方式结果不同的包要加约束，不靠签名区分。
5. `plan` 输出显示每个节点走哪种方式。
6. 不进 state、`scheme` 不导出。
7. 签名只看影响编译的内容：先用原样的节点环境算签名，再在执行阶段把参数挪给 wrapper（和 sccache 同一位置）。
   wrapper 默认开关、recipe 约束的结果、`ccwrap_audit`、wrapper 代码本身都不进签名。meson 的 feature
   和补丁文件是 meson 工具的输入，进 meson 签名；用了哪个 meson 照现在的规则进 meson 节点的签名。

## 4. 用户能看到的

| 项 | 说明 |
| --- | --- |
| `--toolchain gcc` / `clang` | 不变 |
| Platform / Product Bundle 的 wrapper 默认开关 | 新增（§3） |
| recipe 声明必须 / 禁止 wrapper | 新增（§3） |
| `plan` 输出每个节点的传参方式 | 新增（§3） |
| 批次日志目录里的 `ccwrap.log`、`ccwrap-leak.log` | 新增：每次编译器调用一行；泄漏审计。只记走 wrapper 的节点 |
| `phprt.toml` 的 `ccwrap_audit = false` | 新增：关闭上面两个日志；顶层键，不写等于开，没有命令行参数 |

软链接、内部环境变量是实现细节，用户文档不写。

## 5. 做法

**入口。** phprt 启动时先看 `argv[0]` 的文件名；是 `cc`、`gcc`、`c++`、`g++`、`clang`、`clang++`
就当 wrapper 运行，不解析 phprt 命令行。名字以 `++` 结尾调 C++ 编译器，否则调 C 编译器。

**软链接**（照 Spack `compiler_wrapper/package.py` 第 100～214 行）。每次构建在 `<build-dir>/ccwrap/` 建：
根目录放通用名 `cc`、`c++`；`tc-gcc/` 子目录放 `gcc`、`g++`；`tc-clang/` 子目录放 `clang`、`clang++`（子目录原叫 `gcc/`、`clang/`，make 4.3 按 PATH 找 `gcc` 时会命中同名目录报 EACCES，改名，见 DESIGN.md）。都指向当前
phprt（`current_exe`）。节点的 PATH 前面只加根目录和自己工具链的子目录，别的工具链的名字不拦截。
已存在且指向相同时不动，否则先建临时名再 `rename`。不打包；OCI 里由容器里的 phprt 建，指向 `/phprt`。

**构建系统怎么找到 wrapper**（照 Spack 第 169～182 行）。`CC` / `CXX` 设成 wrapper 的绝对路径
（`<build-dir>/ccwrap/tc-<工具链>/gcc` 等）；cmake 的 `-DCMAKE_C_COMPILER` / `-DCMAKE_CXX_COMPILER`
是 phprt 按 `--toolchain` 加的名字时，执行前换成同一个绝对路径。PATH 里的链接只兜底写死名字的调用。

**sccache**（照 Spack `cc.sh` 第 952～962 行）。走 wrapper 的节点不再把 sccache 套在外面（不改
`CC="sccache gcc"`、不加 `-DCMAKE_*_COMPILER_LAUNCHER`），改成 wrapper 里真实编译器的前缀：
wrapper → sccache → 真实编译器。sccache 因此能看到 wrapper 加的全部参数，缓存不会混。

**走 wrapper 的节点的环境。** 执行前 phprt 设好内部环境变量，wrapper 读：

| 内容 | 来源 |
| --- | --- |
| 真实 C / C++ 编译器 | 节点原来的 `CC` / `CXX`（没有就用工具链默认名），在 PATH 里查成绝对路径，跳过 `ccwrap/`；用 sccache 时前面加 `sccache` |
| 编译参数（LTO） | 从 `CFLAGS` / `CXXFLAGS` 拿走的 `-flto*`、`-ffat-lto-objects` |
| 链接参数 | 从 `LDFLAGS` 拿走的 LTO 参数和 `-fuse-ld=` |
| include 目录 | `build_env` 写进 `CPPFLAGS` 的依赖 `-I`（`src/build.rs` 第 4000 行） |
| lib 目录 | 写进 `LDFLAGS` 的依赖 `-L`（第 4001 行） |
| rpath 目录 | `rpath_link_flags` 生成的构建期 rpath，和 shared-opt 的入口 rpath（第 1001～1006 行） |

这些从 `CPPFLAGS` / `LDFLAGS` 去掉，CMake 也不再追加 `-DCMAKE_*_LINKER_FLAGS` 里的 rpath。
`PKG_CONFIG_PATH` 不变。

**wrapper 怎么拼命令行。**

1. 只查版本 / 配置的调用（`--version`、`-v`、`-dumpversion`、`-dumpmachine`、`-print-*` 等）原样转发。
2. 有 `-c` / `-S` / `-E` / `-M` / `-MM` 是编译，否则是链接；`-shared`、`-r`、`-o /dev/null` 不特殊处理。
3. 拼接：依赖的 `-I` → 链接时加依赖的 `-L` → 原命令行 → 链接时加 `-Wl,--disable-new-dtags -Wl,-rpath,<目录>`
   → LTO 参数 → 链接时加链接参数。命令行里原有的 `-I` / `-L` 不重排。
4. `exec` 真实编译器，wrapper 不留进程。

**meson 补丁。** 以原型的 `keep-rpath-1.13.patch` 为底，去掉 `PHPRT_KEEP_RPATH` 判断，`fix_rpath`
直接返回；文件头写来源（Spack `rpath-0.64.patch`）、原因、适用版本。一起搬：`packages/tools/patch/`
系统工具 recipe、`images.toml` 的 `patch` 映射、`{package_dir}` 占位符；补丁文件按相对 Package 目录的路径
进 meson 签名。

**安装后 patchelf 改写 rpath**：不动。

**代码位置。** `src/ccwrap.rs`。原型的 sh 脚本、`crates/ccwrap`、进程池、调试开关不搬。

## 6. 步骤

每步开始前说明要改什么；做完报告改了什么、测试结果、提交号。每步单独提交。

| 步 | 内容 | 验证 | 进度 |
| --- | --- | --- | --- |
| 1 | wrapper 主函数：入口、vcheck、编译 / 链接判断、拼接、exec | 单元测试 | 已完成 `e5a8bfa` |
| 2 | 软链接目录；走 wrapper 的节点拿走 LTO / 链接参数交给 wrapper | 单元测试；libtirpc（autoconf）实编，调用里有 LTO 参数 | 已完成 `8954f0d`；子目录后改名 `tc-gcc` / `tc-clang`（`6d27dbb`，make 4.3 找 `gcc` 会命中同名目录） |
| 3 | `-I` / `-L` / rpath 改由 wrapper 加 | 单元测试；snappy（cmake）实编，rpath 指向 opt | 已完成 `89e0b25` |
| 4 | 默认开关、recipe 必须 / 禁止、工具节点约束、bundled 合并、推导、`plan` 显示 | 单元测试：推导表每一格、冲突报错；同一节点两条路径签名相同 | 已完成 `bf969b2` |
| 5 | 工具目录按签名分 + `build.json`；tool feature；meson `keep_rpath` 和补丁；`toolchain.toml` 的 `[flow.meson.ccwrap]` | 单元测试；见 §7 meson 几行 | 已完成 `d5dafec`、`a82d148`；`[flow.meson.ccwrap]` 已移到 `buildflow.toml`（`f361fde`，同时修了 tool feature 签名随资源目录位置变） |
| 6 | 调用日志、泄漏审计、`ccwrap_audit` | 单元测试；net-snmp 去掉 `--without-nl` 复现 `-I/usr/include/libnl3` | 已完成 `7a279a1` |
| 7 | 文档：`USER.md`、`CONTRACT.md`、`phprt.toml` 注释、`DESIGN.md`、README | `check-docs.py`、`check-bundles.py` | 已完成 `b8e4742`（USER §10.3.2、README、DESIGN、ADD-RECIPE 两条路径验收） |
| 8 | 完整重建验收（§7） | 见 §7 | 未做 |

## 7. 验收

全部完整重建（新 opt、新构建目录）。

| 场景 | 环境 | 看什么 |
| --- | --- | --- |
| php-full-ext | 宿主 | 成功；`php -m` 和合并前一致；总耗时和合并前对比 |
| greatsql | 宿主 | 成功 |
| FrankenPHP | 宿主 | 成功 |
| php@8.5 gd | OCI debian:13，开发构建和发行包 | 成功 |
| php@8.5 gd | 宿主，bundle 默认关 wrapper | 成功；证明环境变量路径可用 |
| meson：glib、cgif | 宿主，两种路径各一次 | ① 走 wrapper：用带 `keep_rpath` 的 meson（打补丁），日志里有这两个包的编译器调用；② 走环境变量：用不带补丁的 meson，wrapper 0 次。两次都看安装后 rpath 指向 opt、没被删 |
| meson：两种 meson 并存 | 宿主 | 同一构建目录先后跑 ①②，`tools/` 下两个 meson 目录并存，签名不同、互不覆盖 |
| 上面所有产物 | — | `ldd` 里依赖库不落到 `/lib64`、`/usr/lib`；LTO 产物有 LTO 段 |
| 单元测试、fmt、clippy | — | 全过 |

## 8. 不做

- 防内存不足（准入服务、内存记录、cgroup）：增值功能，本计划完成后再问。
- wrapper 的 CLI 意图参数。
- 进程池代执行、sh wrapper、jcc、原型调试开关（`PHPRT_WRAP_RPATH`、`PHPRT_CCWRAP_BIN`、`PHPRT_POOL*`）。
- zig 工具链。

## 9. 待定：meson keep_rpath 补丁的风险

只记问题和候选做法，方案未定，没定之前不改代码。

**现状。** `packages/tools/meson/patches/keep-rpath-1.13.patch` 让 `depfixer.fix_rpath` 开头直接返回，
meson install 完全不改写 rpath。来源是 Spack `meson/package.py` 的 `rpath-0.64.patch`，行为相同。

**已观察到的事实**（`tests/ci/history/20270101-ccwrap-step5b-meson/`，glib 2.86 shared）：

- 走 wrapper 时 `libgio-2.0.so` 的 RPATH 有 14 项，走环境变量时 8 项。多出来的是
  meson 构建期加的 `$ORIGIN/../glib`、`$ORIGIN/../gobject`、`$ORIGIN/../gmodule`（安装后指向不存在的目录），
  和 meson 从 pkg-config 加、wrapper 又加一次的重复依赖目录。
- 两条路径都有不存在的 `…/lib64` 项：wrapper 和 `rpath_link_flags` 都同时加 `lib` 和 `lib64`。
- opt 产物 RPATH 里没有构建目录的绝对路径；`ldd` 依赖全部解析到 opt。

**风险。**

- meson 项目自己写的 `install_rpath` 也被补丁一起关掉了，装出来的 rpath 不对且不报错。
  现有 3 个 meson 包里 glib 用了 2 处（`meson.build` 第 2042 行 installed_tests、第 3103 行 gnome 模块），
  这次 glib 关了 tests，没受影响；cgif、libvips 没用。以后新增的 meson 包可能受影响。
- 不改写 rpath 时，构建期 rpath 可能带构建目录绝对路径留进产物。现在 meson 用 `$ORIGIN` 相对项，
  这次没出现；NetBSD pkgsrc 的 [pkg/56959](https://gnats.netbsd.org/56959) 报过同类问题。

**别人的做法。** Spack 用同样的无条件补丁，再在安装后跑 `hooks/drop_redundant_rpaths.py`：
RPATH 只保留 `$` 开头的项和存在的绝对路径，原地改写 ELF 字符串表；不去重，不删 `$ORIGIN` 项。
它同样不解决 `install_rpath` 失效。

**候选做法**（未选）：

| 做法 | 说明 |
| --- | --- |
| A. 补丁只保留 wrapper 加的目录 | meson 照常改写 rpath（`install_rpath` 生效、构建期项被删），只把 wrapper 加的目录留下；补丁要知道 wrapper 传了哪些目录 |
| B. dep 提交 opt 前清理 RPATH | 照 Spack hook：删不存在的绝对路径，可选去重；两条路径都受益；不解决 `install_rpath`。**已采用（2027-01-02）：meson dep 提交 opt 前清理，不去重；`src/elf.rs` 原地改写，验证见 `tests/ci/history/20270102-meson-rpath-clean/`** |
| C. 不处理 | 现在的产物功能正常；新增用 `install_rpath` 的 meson 包时再看 |
