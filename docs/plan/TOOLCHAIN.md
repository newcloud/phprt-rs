# Toolchain 层重构：统一声明、编译器 wrapper 与 Zig

状态：方案，未实现。

本方案只记录方向和待验证点，下一步先参考 Spack、Nix、static-php-cli 的做法再讨论，
不直接开发。落地时要同步 [USER.md](../manual/USER.md)（`--toolchain` / `--linker` /
`phprt.toml`）、[TOOLS.md](../design/TOOLS.md)、[CONTRACT.md](../design/CONTRACT.md)、
[OCI.md](../manual/OCI.md)。[CLANG-LTO](../history/completed/CLANG-LTO.md) 已归档，其未实现的受管 LLVM 下载并入本方案 §3.2。

前提：phprt 目前只用于个人开发测试，不考虑 opt 缓存、build_id、state 的兼容；
改动后全部重编即可。

## 目录

- [1. 背景：这几天暴露的问题](#1-背景这几天暴露的问题)
- [2. 目标](#2-目标)
- [3. 设计](#3-设计)
  - [3.1 Toolchain 是一个完整单元](#31-toolchain-是一个完整单元)
  - [3.2 工具获取：goruntime 推广为 runtime](#32-工具获取goruntime-推广为-runtime)
  - [3.3 编译器 wrapper（phprt-cc）](#33-编译器-wrapperphprt-cc)
  - [3.4 Zig 的位置](#34-zig-的位置)
  - [3.5 静态传递依赖](#35-静态传递依赖)
- [4. 验证：runtime-lib 矩阵](#4-验证runtime-lib-矩阵)
- [5. 阶段](#5-阶段)
- [6. 待讨论](#6-待讨论)
- [7. 待参考](#7-待参考)

## 1. 背景：这几天暴露的问题

| 问题 | 实例 | 现在怎么处理的 |
| --- | --- | --- |
| 组合靠拼 | 编译器、Linker、LTO 配方、Strip 分组、sccache 各自解析；`fedora43` 的 `linker = "system"` 让 clang 落到 GNU ld，ThinLTO 下 `_tsrm_ls_cache` 报 `TLS definition ... mismatches non-TLS reference` | 已改为 Linker 跟随编译器族（gcc = bfd、clang = lld），见 `tests/ci/history/20261230-1230-clang-lld-oci/` |
| 环境变量注入能被覆盖或忽略 | libedit recipe 写 `CPPFLAGS=` 覆盖了注入值；bzip2 / libaio / luajit 不读 `LDFLAGS`；nginx 要 `make LINK='$(CC) '"$LDFLAGS"` | 逐个 recipe 处理 |
| 宿主头文件 / 库悄悄混入 | libedit 的 `<ncurses/ncurses_dll.h>` 落到宿主 `ncurses-devel`（6.5，phprt 的是 6.6）；net-snmp 自动探测到宿主 libnl3：`-I/usr/include/libnl3`、`libnetsnmpmibs.so` 的 DT_NEEDED 有 `libnl-3.so.200`（`tests/ci/history/20261230-1520-netsnmp-libnl-runtime-lib/`） | 只在 OCI 镜像缺包时才暴露；安装后检查对 shared 只列为「系统库」、对 static 完全看不到。libedit 补 include 根，net-snmp 加 `--without-nl` |
| 静态传递依赖靠手写 | openldap 的 `AC_CHECK_LIB(ssl)` 不读 `openssl.pc`，缺 `-lz`；PHP ldap 的 `LIBS` | recipe 里手写 `LIBS` |
| 编译器只能用宿主 | clang 版本由发行版决定（Fedora 43 为 21.1.8） | 无 |
| 产物运行库由构建环境决定 | [OCI.md §10.1](../manual/OCI.md) | 无法指定目标 glibc |

## 2. 目标

1. 用户只表达意图：`--toolchain <族>`（以后可能加 `--target`），其余由声明决定；
   `--linker` 只做强制覆盖。
2. 注入不依赖 recipe / 构建系统是否转发环境变量。
3. 宿主路径泄漏能被发现，并且可以设为报错。
4. 编译器可以像 Go 一样由 phprt 下载。
5. 每一步都能用 `--type runtime-lib` 的基础库矩阵验证，日志里能看到每次编译器调用的
   原始参数和最终参数。

非目标：保持现有 opt / build_id / state 兼容。

## 3. 设计

### 3.1 Toolchain 是一个完整单元

把现在分散的 `[compilers.<族>]`、`[compilers.<族>.lto]`、`[linkers.*]`、Strip 分组合成
一组声明。示意（字段名待定）：

```toml
[toolchains.gcc]
provider = "host"
cc = "gcc"
cxx = "g++"
binutils = { ar = "ar", ranlib = "ranlib", nm = "nm", strip = "strip" }
linker = "bfd"
lto = { compile = ["-flto=auto", "-ffat-lto-objects"], archive_tool = "gcc-ar" }

[toolchains.clang]
provider = "host"
cc = "clang"
cxx = "clang++"
binutils = { ar = "llvm-ar", ranlib = "llvm-ranlib", nm = "llvm-nm", strip = "llvm-strip" }
linker = "lld"
lto = { compile = ["-flto=thin", "-ffat-lto-objects"], link = ["-flto=thin"] }

[toolchains.zig]
provider = "managed"
cc = ["zig", "cc"]
cxx = ["zig", "c++"]
binutils = { ar = ["zig", "ar"], ranlib = ["zig", "ranlib"] }
linker = "builtin"            # 自带 lld，不注入 -fuse-ld
targets = ["native", "x86_64-linux-gnu.2.28", "x86_64-linux-musl"]
```

- `linker` 是这套工具链的默认 Linker；`builtin` 表示编译器驱动自己决定，不注入参数。
- `--linker` 仍可强制覆盖，校验是否在该工具链允许的范围内。
- `cc` 等允许多词命令，由 wrapper 处理，不再要求单个命令名。

### 3.2 工具获取：goruntime 推广为 runtime

现状：`phprt.toml` 的 `goruntime = auto | local | system` 和 `gocache` 只作用于 Go
（`src/tools.rs` 里 `if name == "go"`）。

推广为：

```toml
[runtime]
go = "auto"       # auto / local / system，含义同现在的 goruntime
zig = "local"
clang = "system"

[toolcache]
dir = "local"     # local（<build>/toolcache/<工具>/）/ system
```

- `managed` 的工具链和 Go 一样走 `packages/tools/<名>/`：`prebuilt = True`，
  `source.toml` 写官方 tarball 和 sha256，`[upstream]` 指向官方索引。
  Zig 的索引是 `https://ziglang.org/download/index.json`（2026-12-30：最新稳定 0.17.1，
  `zig-x86_64-linux-0.17.1.tar.xz`，57 MB；Fedora 43 仓库有 0.14.1 / 0.16.0）。
- Go 的 `GOCACHE` / `GOMODCACHE` / `GOPATH` 和 Zig 的 `ZIG_GLOBAL_CACHE_DIR` 统一
  归到 `toolcache`。
- **受管 LLVM**（来自 [CLANG-LTO](../history/completed/CLANG-LTO.md) §7，未实现）：catalog
  声明预编译 LLVM 发行包（按平台、架构、glibc 上界提供）和校验值；clang、clang++、lld、
  llvm-ar / llvm-ranlib / llvm-nm / llvm-strip、`compiler-rt` 作为**同一版本组**提供，
  不各取最新；需要时下载解压到共享工具链缓存，不进产品安装树。宿主优先（`clang = "auto"`
  时先探测宿主），`plan` 只报告将下载的版本，`install` 才下载；下载或校验失败不落半成品；
  离线或禁用下载时受管候选不可用。不从源码编译 LLVM，不调用发行版包管理器（OCI 实例的
  自动装包是另一条路径）。GCC 不做受管包。

### 3.3 编译器 wrapper（phprt-cc）

`CC` / `CXX`（以及需要时的 `LD`）指向 phprt 生成的 wrapper。wrapper 按参数判定调用
模式（Spack 的 `mode=cc / ccld / ld / cpp / vcheck`），再调用真实编译器。职责分四块，
可以分开落地：

| 职责 | 内容 | 解决 |
| --- | --- | --- |
| 分发 | 多词命令（`zig cc`）、sccache 前缀统一从这里插入 | Zig 接入；sccache 不再单独处理 |
| 日志 | 每次调用把原始参数、最终参数、模式写进节点日志 | 调试 |
| 泄漏审计 | 参数里出现 phprt 前缀以外的 `-I` / `-L` / `-isystem` 时记录；`audit` 只记录，`enforce` 报错（Nix `NIX_ENFORCE_PURITY`） | libedit、net-snmp 这类问题提前暴露 |
| 强制注入 | 依赖的 `-I` / `-L` / `-rpath`、LTO、Linker、target 在 wrapper 里加，不再只靠环境变量 | recipe 覆盖 `CPPFLAGS`、构建系统不读 `LDFLAGS` |

- 泄漏审计不是单独开发的功能：wrapper 本来就经手每一次编译器调用，看到参数后按
  「允许的前缀」（opt、构建目录、工具链自身）分类就是审计，和变体（shared / static）无关。
  net-snmp 的 `-I/usr/include/libnl3` 在 static 下安装后检查看不到，wrapper 在编译时就能
  看到。`-l` 不带路径，需要配合 `-Wl,--trace` 才知道实际打开了哪个文件（待验证）。
- wrapper 脚本内容和它读取的变量进入 build_id。
- 编译器默认搜索路径（如 `/usr/include` 本身）不出现在参数里，参数审计看不到。
  补充手段待定：用 `-MD` 生成的依赖文件检查实际读取的头文件，或在 zig 显式 target
  下由编译器本身隔离。
- 工具节点（tools）是否也走 wrapper，待定。

参数顺序的核对、原型进度、实测结果和并发控制的讨论见 [CC-WRAPPER.md](CC-WRAPPER.md)。

### 3.4 Zig 的位置

Zig 是这套设计的一个使用方，不是目标本身。它补上 gcc / clang 给不了的两点：

- **指定目标 libc**：`-target x86_64-linux-gnu.2.28` 使用 zig 自带的 glibc 头文件和
  符号桩，产物不再由构建镜像决定运行库；`x86_64-linux-musl` 做全静态。
- **宿主隔离**：显式 target 时不搜索宿主 `/usr/include`、`/usr/lib64`（待实测）。

已知风险，全部未验证：

- C++ 用 libc++ 而不是 libstdc++：abseil、protobuf、swoole 等 C++ 依赖的 ABI 要整条
  闭包统一。
- zig 链接前端不认部分 `-Wl,` 参数（如版本脚本相关、`--disable-new-dtags`）。
- LTO：[PHP-LTO](../history/completed/PHP-LTO.md) 第 82～83 行记录 static-php-cli
  在 zig + `-flto` 下关闭 ifunc 探测、liblz4 多源文件只输出一个 `.o`。
- autoconf / CMake / meson 对 `zig cc` 的编译器识别要逐个确认。

### 3.5 静态传递依赖

可选，单独评估。静态构建的 `ccld` 模式下，wrapper 把已声明依赖的
`pkg-config --static --libs-only-l` 追加到链接命令末尾，`AC_CHECK_LIB` 类探测因此通过，
recipe 不再手写 `LIBS`（openldap、PHP ldap）。

风险：所有链接都带上这些库；conftest 更容易误通过；`.so` 不带 `--as-needed` 时多出
`DT_NEEDED`。需要实测后决定。另一个方向是 [对照 static-php-cli](<对照-static-php-cli-的构建体系改进.md>)
P0-2 的 `.pc` 修正与静态解析检查。

## 4. 验证：runtime-lib 矩阵

用 `--type runtime-lib` 只构建基础库，不编完整 PHP：

| 维度 | 取值 |
| --- | --- |
| 库 | zlib、openssl、ncurses、libedit、openldap、librdkafka、net-snmp、abseil（C++） |
| 工具链 | gcc/bfd、clang/lld、zig native、zig `gnu.2.28`、zig musl |
| 变体 | static、shared |

每格检查：

1. 能否编过。
2. wrapper 日志里的泄漏记录。
3. `readelf -d`（`DT_NEEDED`、`RUNPATH`）、`readelf -V`（glibc 符号版本上限）、
   `.comment`（实际编译器）、Linker 标记。
4. shared 变体 `ldd` 能否全部解析到 phprt 前缀或允许的系统库。

矩阵跑完后再用 php-full-ext@8.5 做一次 OCI 全量确认。

## 5. 阶段

1. **统一声明**：`[toolchains.*]` 取代 `[compilers]` / `[linkers]` / LTO / Strip 分组；
   `goruntime` 推广为 `[runtime]`。行为不变，只重组。
2. **wrapper：分发 + 日志**：替换现有 `CC` / `CXX` 注入；gcc、clang 两列矩阵通过。
3. **泄漏审计（audit）**：全量跑一遍，逐个修掉查出的泄漏。
4. **受管工具链**：`provider = "managed"` 的下载、版本组和缓存先用 Zig 落地（单个
   tarball），再接受管 LLVM（版本组 + 宿主优先）。
5. **Zig**：依次 native → `gnu.2.28` → musl。
6. **强制注入 / 静态传递依赖**：按前面阶段的结果决定做不做。

## 6. 待讨论

- `--target` 是否做、参数形式（`x86_64-linux-gnu.2.28` 还是拆成架构 + libc + 版本）。
- 泄漏审计在 OCI 里默认 `audit` 还是 `enforce`；宿主上的默认值。
- 默认搜索路径的泄漏用什么手段检查。
- 工具节点是否走 wrapper。
- 受管 LLVM 用哪个来源：llvm-project 官方 release 的 `LLVM-<版本>-Linux-X64.tar.xz`，还是其他预编译发行；它对宿主 glibc 的最低要求。
- Zig 版本线：0.16（Fedora 43 有包）还是 0.17。

## 7. 待参考

下一步逐项对照后再回到本方案修订：

- **Spack**：`lib/spack/env/cc`（v0.23.0，971 行）——`mode` 判定、`SPACK_*_DIRS`、
  `path_order()` 的 managed / 其他 / system 三档排序、`SPACK_ALWAYS_*FLAGS`、
  `SPACK_LINKER_ARG`；编译器作为 spec 依赖的处理方式。
- **Nix**：`pkgs/build-support/cc-wrapper/cc-wrapper.sh`——`NIX_ENFORCE_PURITY`、
  `NIX_CFLAGS_COMPILE` / `NIX_LDFLAGS`、hardening；`pkgsStatic` / `pkgsMusl` /
  cross 的 stdenv 组织方式。
- **static-php-cli**：`ZigToolchain`、musl 工具链、`SPCConfigUtil` 计算静态闭包、
  `patchPkgconfPrefix` 等 `.pc` 修正。
