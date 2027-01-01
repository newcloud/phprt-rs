# 编译器 wrapper 合进 phprt：开发计划

状态：方案，未实现。

原型记录见 [CC-WRAPPER.md](CC-WRAPPER.md)。本文件是开发依据：只做这里写了的事；
§7「待确认」里的项在确认前不写代码；开发中遇到和本文件不一样的情况，先停下来问，再改本文件。

## 目录

- [1. 目的](#1-目的)
- [2. 用户能看到的](#2-用户能看到的)
- [3. 做法](#3-做法)
- [4. 步骤](#4-步骤)
- [5. 验收](#5-验收)
- [6. 已确认](#6-已确认)
- [7. 待确认](#7-待确认)
- [8. 不做](#8-不做)

## 1. 目的

和 Spack 用 wrapper 的原因一样（Spack `cc.sh` 第 13～20 行、第 880～950 行）：依赖的 `-I`、`-L`、
`-Wl,-rpath` 由 wrapper 加在每一次编译器调用上，不靠构建系统传 `CPPFLAGS` / `LDFLAGS`。
上游丢掉、覆盖这些变量，或者把系统路径排在前面，都影响不到。

顺带做的：

- LTO 参数（`-flto*`）和 `-fuse-ld=` 也由 wrapper 加在命令行最后，上游覆盖不了（原型 §3）。
- 记录每次编译器调用；`-I` / `-isystem` / `-L` 指向宿主目录时记下来（泄漏审计，只记录）。

不改并发：并发仍由已合并的分层并发和 jobserver 负责，wrapper 不碰 token。

## 2. 用户能看到的

| 项 | 说明 |
| --- | --- |
| `--toolchain gcc` / `clang` | 不变 |
| 批次日志目录里的 `ccwrap.log`、`ccwrap-leak.log` | 新增：每次编译器调用一行；泄漏审计 |
| `phprt.toml` 的 `ccwrap_audit = false` | 新增：关闭上面两个日志 |

wrapper 默认开，没有关闭开关。软链接、内部环境变量是实现细节，用户文档不写。

## 3. 做法

**入口。** phprt 启动时先看 `argv[0]` 的文件名；是 `cc`、`gcc`、`c++`、`g++`、`clang`、`clang++`
就当 wrapper 运行，不解析 phprt 命令行。名字以 `++` 结尾调 C++ 编译器，否则调 C 编译器。

**软链接。** 每次构建开始时在 `<build-dir>/ccwrap/` 建一次上面 6 个软链接，指向当前 phprt
（`current_exe`），所有节点共用，目录放 PATH 最前面。不打包；OCI 里由容器里的 phprt 建，指向 `/phprt`。

**每个节点的环境。** 节点启动前 phprt 设好内部环境变量，wrapper 读：

| 内容 | 来源 |
| --- | --- |
| 真实 C / C++ 编译器绝对路径 | 节点的 `CC` / `CXX`，在 PATH 里查时跳过 `ccwrap/` |
| 编译参数（LTO） | 从 `CFLAGS` / `CXXFLAGS` 拿走的 `-flto*`、`-ffat-lto-objects` |
| 链接参数 | 从 `LDFLAGS` 拿走的 LTO 参数和 `-fuse-ld=` |
| include 目录 | 现在 `build_env` 写进 `CPPFLAGS` 的依赖 `-I`（`src/build.rs` 第 4000 行） |
| lib 目录 | 现在写进 `LDFLAGS` 的依赖 `-L`（第 4001 行） |
| rpath 目录 | 现在 `rpath_link_flags` 生成的构建期 rpath，和 shared-opt 的入口 rpath（第 1001～1006 行） |

这些从 `CPPFLAGS` / `LDFLAGS` 里去掉；CMake 也不再往 `-DCMAKE_*_LINKER_FLAGS` 追加 rpath
（`append_cmake_linker_flags`）。`PKG_CONFIG_PATH` 不变。

**wrapper 怎么拼命令行。**

1. 只查版本 / 配置的调用（`--version`、`-v`、`-dumpversion`、`-dumpmachine`、`-print-*` 等）原样转发。
2. 判断编译还是链接：有 `-c` / `-S` / `-E` / `-M` / `-MM` 是编译，否则是链接。
3. 拼接：依赖的 `-I` → 依赖的 `-L` → 原命令行 → 链接时加 `-Wl,--disable-new-dtags -Wl,-rpath,<目录>`
   → LTO 参数 → 链接时加链接参数。
4. `exec` 真实编译器，wrapper 不留进程。

**meson。** rpath 不在 meson 看到的参数里，meson 安装时会把它删掉（原型 §4.3：glib 8 条违规）。
合入原型的补丁 `packages/tools/meson/patches/keep-rpath-1.13.patch`：wrapper 环境里设
`PHPRT_KEEP_RPATH=1`，打过补丁的 meson 安装时不改写 rpath。一起搬的有：`packages/tools/patch/`
系统工具 recipe、`images.toml` 的 `patch` 映射、`{package_dir}` 占位符、补丁文件内容进 meson 签名
（按相对 Package 目录的路径记，不用原型的绝对路径）。

**安装后 patchelf 改写 rpath**：不动。

**签名。** wrapper 版本号（代码里的常量，改 wrapper 行为时加 1）、LTO / 链接参数、include / lib /
rpath 目录列表进节点签名。`ccwrap_audit` 不进签名。

**代码位置。** `src/ccwrap.rs`。原型的 sh 脚本、`crates/ccwrap`、进程池、调试开关不搬。

## 4. 步骤

每步开始前说明要改什么；做完报告改了什么、测试结果、提交号。每步单独提交。

| 步 | 内容 | 验证 |
| --- | --- | --- |
| 1 | wrapper 主函数：入口、vcheck、编译 / 链接判断、拼接、exec | 单元测试 |
| 2 | 软链接目录；节点环境里拿走 LTO / 链接参数交给 wrapper | 单元测试；libtirpc（autoconf）实编，调用里有 LTO 参数 |
| 3 | `-I` / `-L` / rpath 改由 wrapper 加；meson 补丁合入 | 单元测试；snappy（cmake）、cgif / glib（meson）实编，rpath 指向 opt、meson 安装后没被删 |
| 4 | 签名 | 单元测试：改 LTO 设置重建，不改复用 |
| 5 | 调用日志、泄漏审计、`ccwrap_audit` | 单元测试；net-snmp 去掉 `--without-nl` 复现 `-I/usr/include/libnl3` |
| 6 | 文档：`USER.md`、`phprt.toml` 注释、`DESIGN.md`、README | `check-docs.py` |
| 7 | 完整重建验收（§5） | 见 §5 |

## 5. 验收

全部完整重建（新 opt、新构建目录）。

| 场景 | 环境 | 看什么 |
| --- | --- | --- |
| php-full-ext | 宿主 | 成功；`php -m` 和合并前一致；总耗时和合并前对比 |
| greatsql | 宿主 | 成功 |
| FrankenPHP | 宿主 | 成功 |
| php@8.5 gd | OCI debian:13，开发构建和发行包 | 成功 |
| 上面所有产物 | — | `ldd` 里依赖库不落到 `/lib64`、`/usr/lib`；LTO 产物有 LTO 段 |
| 单元测试、fmt、clippy | — | 全过 |

## 6. 已确认

| 项 | 确认内容 |
| --- | --- |
| 实现 | Rust，合进 phprt 二进制，按 `argv[0]` 多入口 |
| 默认 | 开，没有关闭开关 |
| 名字 | `cc`、`gcc`、`c++`、`g++`、`clang`、`clang++` |
| 软链接 | 只在 `<build-dir>/ccwrap/` 建一份，不打包 |
| 范围 | 含 `-I` / `-L` / rpath 注入和 meson 补丁（2027-01-01 选 A） |
| 日志和审计 | 默认开；`phprt.toml` 顶层键 `ccwrap_audit = false` 关闭；没有命令行参数 |
| 审计允许的前缀 | opt、构建目录、产品树、下载目录；php gettext 的 `-L/usr/lib` 照实记录 |
| 开销 | 不单独测，看完整重建总耗时 |

## 7. 待确认

确认前不写代码。

1. **要不要重排上游命令行里原有的 `-I` / `-L`。** Spack 把系统目录（`/usr`、`/usr/local`）排到最后
   （`cc.sh` 第 221～229 行 `path_order`）。不重排时，§3 的拼法已经把依赖目录放在原命令行前面，
   但上游写的 `-I/usr/include/libnl3` 这类仍然会被用到，只能靠审计发现。建议：先不重排。
2. **meson 只用自建的**（原型 `src/tools.rs` 写死）。宿主 meson 没打补丁，用它 rpath 会被删。
   建议：meson 改成不走宿主优先。
3. **链接判断里 `-shared`、`-r`、`-o /dev/null`。** 按 §3 第 2 条，`-shared` 和 `-r` 本来就判为链接，
   不用特殊处理；`-o /dev/null` 的 configure 探测判为链接也只是多加 rpath，不影响结果。
   建议：不做特殊处理，原计划里这一条删掉。
4. **sccache。** 节点用 sccache 时 `CC` 是 `sccache gcc`（`src/build.rs` 第 1150 行起）。建议：
   wrapper 调 sccache，sccache 调真实编译器；要实测 sccache 不会再调回 wrapper。

## 8. 不做

- 防内存不足（准入服务、内存记录、cgroup）：增值功能，本计划完成后再问。
- 进程池代执行、sh wrapper、jcc、原型调试开关（`PHPRT_WRAP_RPATH`、`PHPRT_CCWRAP_BIN`、`PHPRT_POOL*`）。
- zig 工具链。
