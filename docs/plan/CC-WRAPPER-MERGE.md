# 编译器 wrapper 合进 phprt：开发计划

原型记录见 [CC-WRAPPER.md](CC-WRAPPER.md)。本计划只做 wrapper 本身的功能；防内存不足（准入服务）
放到最后，属于增值功能，另行确认后再做。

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
| `-I` / `-L` / `-rpath` 改由 wrapper 注入 | 不在本计划 | 原型 §6 第 2 条，未确认 |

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
  `LDFLAGS` 拿走的 LTO 和 `-fuse-ld=` 参数。
- **执行**：wrapper 拼好参数后 `exec` 真实编译器，自己不留进程，不连 pool。
- **OCI**：容器里的 phprt 在 `/phprt`，符号链接指向它；和宿主同一套代码。
- **代码位置**：`src/ccwrap.rs`（环境设置 + wrapper 主函数）。原型的 sh 脚本、`crates/ccwrap`、
  `PHPRT_POOL*`、`PHPRT_CCWRAP_BIN`、`PHPRT_WRAP_RPATH` 调试开关不搬。

## 3. 步骤

1. **wrapper 主函数**：移植 `acc.rs` 的参数处理和 vcheck；改进链接判断；加单元测试（编译 / 链接 /
   vcheck / `-shared` / `-r` / `-o /dev/null` / 找不到真实编译器时报错退出 127）。
2. **环境设置**：移植 `ccwrap.rs` 的 `apply`，接到 `src/build.rs` 的 dep / tool `finish_env` 和产品节点
   `add_host_env` 之后；默认开启。
3. **签名**：wrapper 版本（常量，改 wrapper 逻辑时手工加 1）和 `PHPRT_WRAP_COMPILE` / `LINK` 进节点签名。
   参数从 `CFLAGS` 挪进 wrapper 后，签名里的 flags 内容不能因此漏掉。
4. **调用日志和泄漏审计**：Rust 重写，写到批次日志目录（`ccwrap.log`、`ccwrap-leak.log`），
   默认开，`phprt.toml` 的 `ccwrap_audit = false` 关闭（§5）；改开关不触发重建（不进签名）。
   不单独测 wrapper 的调用开销：完整重建的总耗时已经包含这部分。原型 php 完整重建里，用和不用 wrapper
   相差约 2%，在单次测量的波动范围内（CC-WRAPPER.md §4.9）。要看的是 §4 完整重建的总耗时。
5. **文档**：`USER.md`（只写用户看得到的：编译器调用会经过 phprt、日志文件、`ccwrap_audit`；不写内部变量和软链接）、`phprt.toml` 注释、`DESIGN.md`、README 的 wrapper 一节；
   `CC-WRAPPER.md` 和本文件移到 `docs/history/completed/`。
6. **完整重建**：见 §4。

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
- 进程池代执行、sh wrapper、jcc、原型里的调试开关。
