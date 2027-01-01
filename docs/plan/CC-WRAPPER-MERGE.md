# 编译器 wrapper 合进 phprt：开发计划

状态：方案，未实现。

原型记录见 [CC-WRAPPER.md](CC-WRAPPER.md)。wrapper 的主要用途和 Spack 一样：依赖的 `-I` / `-L` /
`-Wl,-rpath` 由 wrapper 加在每次编译器调用上，不靠构建系统传 `CPPFLAGS` / `LDFLAGS`
（Spack `cc.sh` 第 13～20 行、第 880～950 行）。LTO / Linker 参数也由 wrapper 加。
防内存不足（准入服务）是增值功能，不在本计划。

## 目录

- [1. 范围](#1-范围)
- [2. 做法](#2-做法)
- [3. 步骤](#3-步骤)
- [4. 验收](#4-验收)
- [5. 已确认（2027-01-01）](#5-已确认2027-01-01)
- [6. 不做](#6-不做)

## 1. 范围

| 项 | 本计划 | 依据 |
| --- | --- | --- |
| Rust wrapper 合进 phprt 二进制（按 argv[0] 多入口） | 做 | 已确认 |
| 默认开启，没有关闭开关 | 做 | 已确认 |
| LTO / Linker 参数由 wrapper 追加在命令行最后 | 做 | 原型 §2、§3 |
| vcheck（`--version`、`-dumpversion`、`-print-*` 等不加参数） | 做 | 原型 §1 |
| 链接判断改进：`-shared`、`-r` 算链接；`-o /dev/null` 探测不算 | 做 | 原型 §7 |
| 调用日志、泄漏审计（只记录，不报错） | 做 | 原型 §4.5 |
| wrapper 进构建签名 | 做 | 原型 §7、§6 第 5 条 |
| 防内存不足（准入服务、内存记录、cgroup） | **不在本计划** | 增值功能；用户已能用 `--parallel` / `--nodes` 自己限制 |
| `-I` / `-L` / `-rpath` 改由 wrapper 注入，按 phprt 目录 → 其他 → 系统目录排序 | 做 | 2027-01-01 确认（选 A） |
| meson keep-rpath 补丁合进主线 | 做 | rpath 不在 meson 看到的参数里，安装时会被删（原型 §4.3、§4.7） |
| 安装后 patchelf 改写 rpath | 保留不动 | 依赖库复制进产品树后改 rpath，和 wrapper 不冲突 |

## 2. 做法

- **入口**：`src/main.rs` 在解析命令行之前看 `argv[0]` 的文件名；是 `cc`、`gcc`、`c++`、`g++`、
  `clang`、`clang++` 时进 `ccwrap::main`，不走 clap。
- **目录**：整个构建只用一个 `<build-dir>/ccwrap/`，每次运行开始时建一次，所有节点（dep / tool / 产品）
  共用，前置到 `PATH`。里面是指向当前 phprt（`current_exe`）的符号链接：`cc`、`gcc`、`c++`、`g++`、
  `clang`、`clang++`，和工具链无关。名字只用来分 C / C++，真实编译器由节点的内部环境变量决定，
  所以一份链接够所有节点和工具链用。链接先建到临时名再 `rename`，已存在且指向相同时不动。
  不打包：发行包里只有 `phprt`。OCI 里由容器里的 phprt 建，指向 `/phprt`。
- **内部环境变量**（phprt 自己设、wrapper 自己读，不对用户公开，文档不写；用户只看到 `--toolchain`）：`PHPRT_WRAP_CC` / `PHPRT_WRAP_CXX` 是真实编译器绝对路径（查 `PATH`
  时跳过 wrapper 目录）；`PHPRT_WRAP_COMPILE` / `PHPRT_WRAP_LINK` 是从 `CFLAGS` / `CXXFLAGS` /
  `LDFLAGS` 拿走的 LTO 和 `-fuse-ld=` 参数；另有节点的 include / lib / rpath 目录列表。
- **路径注入**：`build_env` 不再把依赖的 `-I` 写进 `CPPFLAGS`、`-L` 和构建期 rpath 写进 `LDFLAGS`，
  CMake 也不再往 `-DCMAKE_*_LINKER_FLAGS` 追加 rpath；改成目录列表交给 wrapper。wrapper 的拼接顺序
  照 Spack：命令行里的 `-I` / `-L` 按 phprt 目录（opt、构建目录、产品树）→ 其他 → 系统目录
  （`/usr`、`/usr/local` 等）重排，phprt 注入的目录排在同档最前；rpath 只在链接时加，
  `-Wl,--disable-new-dtags -Wl,-rpath,…`。`PKG_CONFIG_PATH` 不变。shared-opt 的入口 rpath 同样交给 wrapper。
- **meson 补丁**：搬原型的 `packages/tools/meson/patches/keep-rpath-1.13.patch`（判断
  `PHPRT_KEEP_RPATH=1`，wrapper 环境里始终设置）、`packages/tools/patch/` 系统工具 recipe、`images.toml`
  的 `patch` 映射、`{package_dir}` 占位符；补丁文件内容进 meson 的签名（按相对 Package 目录的路径记，
  不用原型的绝对路径）；meson 只用自建的（宿主 meson 没打补丁）。
- **执行**：wrapper 拼好参数后 `exec` 真实编译器，自己不留进程，不连 pool。
- **OCI**：容器里的 phprt 在 `/phprt`，符号链接指向它；和宿主同一套代码。
- **代码位置**：`src/ccwrap.rs`（环境设置 + wrapper 主函数）。原型的 sh 脚本、`crates/ccwrap`、
  `PHPRT_POOL*`、`PHPRT_CCWRAP_BIN`、`PHPRT_WRAP_RPATH` 调试开关不搬。

## 3. 步骤

1. **wrapper 主函数**：移植 `acc.rs` 的参数处理和 vcheck；改进链接判断；加单元测试（编译 / 链接 /
   vcheck / `-shared` / `-r` / `-o /dev/null` / 找不到真实编译器时报错退出 127）。
2. **环境设置**：移植 `ccwrap.rs` 的 `apply`，接到 `src/build.rs` 的 dep / tool `finish_env` 和产品节点
   `add_host_env` 之后；默认开启。
3. **路径注入**：`-I` / `-L` / rpath 从环境和 CMake 参数改由 wrapper 加（§2），meson 补丁同一步合入；
   单元测试覆盖排序和只在链接时加 rpath。
4. **签名**：wrapper 版本（常量，改 wrapper 逻辑时手工加 1）、`PHPRT_WRAP_COMPILE` / `LINK`、
   目录列表进节点签名；参数挪出环境变量后签名内容不能漏。
5. **调用日志和泄漏审计**：Rust 重写，写到批次日志目录（`ccwrap.log`、`ccwrap-leak.log`），
   默认开，`phprt.toml` 的 `ccwrap_audit = false` 关闭（§5）；改开关不触发重建（不进签名）。
   不单独测 wrapper 的调用开销：完整重建的总耗时已经包含这部分。原型 php 完整重建里，用和不用 wrapper
   相差约 2%，在单次测量的波动范围内（CC-WRAPPER.md §4.9）。要看的是 §4 完整重建的总耗时。
6. **文档**：`USER.md`（只写用户看得到的：编译器调用会经过 phprt、日志文件、`ccwrap_audit`；不写内部变量和软链接）、`phprt.toml` 注释、`DESIGN.md`、README 的 wrapper 一节；
   `CC-WRAPPER.md` 和本文件移到 `docs/history/completed/`。
7. **完整重建**：见 §4。

每一步单独提交，测试通过再进下一步。

## 4. 验收

全部是完整重建（新 opt、新构建目录）：

| 场景 | 环境 | 看什么 |
| --- | --- | --- |
| php-full-ext | 宿主 | 成功；wrapper 日志覆盖所有节点；LTO 产物有 LTO 段；`php -m` 和不带 wrapper 时一致 |
| greatsql | 宿主 | 成功（cmake 按名字找编译器） |
| FrankenPHP | 宿主 | 成功（go / cgo 走 `CC`） |
| php@8.5 gd | OCI debian:13 | 成功 |
| php@8.5 gd | 发行包 + OCI | 成功 |
| glib、cgif（meson）、snappy（cmake）、libtirpc（autoconf） | 宿主 | 产物 rpath 指向 opt；meson 安装后 rpath 没被删 |
| 所有产物 | — | `ldd` 里依赖库不落到 `/lib64`、`/usr/lib`；泄漏审计记录和原型对照 |
| 单元测试 / fmt / clippy | — | 全过 |

## 5. 已确认（2027-01-01）

1. **wrapper 认的名字**：`cc`、`gcc`、`c++`、`g++`、`clang`、`clang++`。
2. **调用日志和泄漏审计**：默认开，写进批次日志目录。`phprt.toml` 加开关关闭（和 `parallel` / `nodes`
   一样是顶层键，不写等于开）：

   ```toml
   # 编译器 wrapper 的调用日志和泄漏审计（写进批次日志目录）；false 关闭。wrapper 本身始终开。
   # ccwrap_audit = true
   ```

   只有配置文件开关，不加命令行参数。
3. **泄漏审计允许的前缀**：opt、构建目录、产品树、下载目录；php gettext 的 `-L/usr/lib`
   （原型 §4.5）照实记录，不处理。

## 6. 不做

- 防内存不足的准入服务、内存记录、cgroup 判断：增值功能，本计划完成后再确认要不要做。
- 进程池代执行、sh wrapper、jcc、原型里的调试开关（`PHPRT_WRAP_RPATH` 等）。
- zig 工具链。
