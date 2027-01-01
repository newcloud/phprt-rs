# 构建工具的 jobserver 支持矩阵：开发计划

状态：方案，未实现。

本文件是开发依据：只做这里写了的事；开发中遇到和本文件不一样的情况，先停下来问，再改本文件。

## 目录

- [1. 问题](#1-问题)
- [2. 目标](#2-目标)
- [3. 矩阵配置](#3-矩阵配置)
- [4. 做法](#4-做法)
- [5. 步骤](#5-步骤)
- [6. 验收](#6-验收)
- [7. 不做](#7-不做)
- [8. 待确认](#8-待确认)

## 1. 问题

分层并发用一个共享 jobserver 限制整机编译任务总数（`crates/build/src/parallel.rs`）。它是 `jobserver`
crate 0.1.35 的 `Client::new`：匿名管道，`configure_make` 给子进程设
`MAKEFLAGS=-j --jobserver-fds=R,W --jobserver-auth=R,W`（crate `src/lib.rs` 第 406～420 行）。

- GNU make 认管道形式，正常拿令牌。
- ninja 1.13 起是 jobserver 客户端，但 Posix 上只认 FIFO 形式 `--jobserver-auth=fifo:PATH`
  （GNU make 4.4 起支持）；看到管道形式只打印警告、按自己的默认并行度跑（ninja 手册「GNU Jobserver
  support」）。本机 libvips 测试里 cgif、glib、libvips 的日志都有
  `ninja: warning: Ignoring jobserver: Pipe-based protocol is not supported!`。
- meson 编译步骤的标签是 `meson`，不是 `make` / `build`，不进编译闸门
  （`parallel.rs` 第 117 行 `is_make`）。
- 结果：meson 节点不受 `--parallel` 限制。glib 编译 10.9 s 墙钟、137.7 s CPU（本机 24 核）。

## 2. 目标

- 每种构建工具按矩阵配置决定怎么限并发：支持 jobserver 的按它认的形式传；不支持的给一个固定份额 `-j<N>`。
- phprt 的 jobserver 同时提供 FIFO 和管道两种形式，同一个令牌池：make（任意版本）和 ninja 1.13+ 都从里面拿。
- 传参方式是执行期的事，不进签名（和现在的 `MAKEFLAGS` 一样）。

## 3. 矩阵配置

写在 `packages/toolchain.toml`（和 linker / LTO / ccwrap 的能力表同一文件）。键是构建工具，值是它认的
jobserver 形式；不支持的写份额方式。示例（取值待确认，见 §8）：

```toml
# 构建工具怎么接 phprt 的共享 jobserver。protocols 按顺序取第一个该工具版本支持的；
# 都不支持时按 fallback 给固定份额。
[jobserver.make]
protocols = ["pipe"]                 # GNU make 全版本认管道；4.4 起也认 fifo

[jobserver.ninja]
protocols = ["fifo"]                 # ninja 1.13 起
min_version = "1.13"
fallback = "share"                   # 低于 1.13：-j<份额>

[jobserver.go]
fallback = "share"                   # go build 不认 jobserver：-p <份额>
```

- 「份额」= 本节点在编译闸门里分到的并发数。默认 `parallel / make_slots`（向下取整，最少 1）。
- 步骤属于哪个构建工具：按 Build Flow 和命令推：autoconf / `make` → make；meson → ninja；cmake → 看生成器
  （现在没有 recipe 指定 `-G`，是 Unix Makefiles，即 make）；script 按命令首词。
- 份额怎么传给工具：每个工具一个固定方式，写在矩阵里（ninja `-j N`，go `-p N`），由 Rust 按方式拼。

## 4. 做法

**同一个池两种形式。** phprt 建一个命名 FIFO（放在批次目录或 `<build-dir>/jobserver/`，进程结束删），
往里写 `parallel - 1` 个令牌；再把同一个 FIFO 打开成读、写两个 fd，继承给子进程当管道形式用。
`MAKEFLAGS` 两个都写：`-j --jobserver-auth=fifo:PATH --jobserver-fds=R,W`；make 4.3 及以前认 `--jobserver-fds`，
ninja 和 make 4.4 认 `--jobserver-auth=fifo:`（ninja 解析规则：最后一个认得的生效，见 ninja `src/jobserver.cc`）。
具体拼法要先用 make 4.3 / 4.4、ninja 1.13 各实测一次（§5 第 1 步），不行再改。

**phprt 自己取令牌**（编译闸门、configure 让核）改用同一个 FIFO。`jobserver` crate 的 `Client::from_env`
能打开 `fifo:` 形式，但 `Client::new` 只建管道；服务端要自己写（mkfifo + 写令牌），客户端可以继续用 crate。

**meson / ninja 步骤进编译闸门**：`is_make` 认 meson 的 `compile` 步骤（标签改成 `build`，和 cmake --build 一致）。

**不支持的工具**：执行前按矩阵给命令加份额参数；工具版本低于 `min_version` 也走份额。版本从
工具解析结果取（ninja 走 tools 探测）。

## 5. 步骤

| 步 | 内容 | 验证 |
| --- | --- | --- |
| 1 | 实测：make 4.3 / 4.4、ninja 1.13 对「FIFO + 管道同时写」的 `MAKEFLAGS` 各自用哪个 | 小项目 + 计数脚本，同时跑的任务数不超过令牌数 |
| 2 | FIFO 服务端；phprt 的闸门 / 让核改用它 | 单元测试；现有分层并发测试 |
| 3 | 矩阵配置加载、校验（未知工具 / 形式报错） | 单元测试 |
| 4 | 步骤归属构建工具、按矩阵传 jobserver 或份额；meson 编译步骤进闸门 | 单元测试 |
| 5 | 文档：USER.md §10.3.1、DESIGN.md、toolchain.toml 注释 | `check-docs.py` |

## 6. 验收

- libvips runtime-lib 完整重建：日志里没有 `Ignoring jobserver`；`system.tsv` 里编译进程数不超过 `--parallel`。
- php-full-ext 完整重建：成功，总耗时和改前对比。
- OCI debian:13（make 4.4、ninja 版本看镜像）各跑一次 gd。
- 单元测试、fmt、clippy 全过。

## 7. 不做

- 防内存不足的准入服务。
- 让 phprt 当 ninja 的 `--jobserver-pool`。
- cargo / go 之外的其他工具，等有 recipe 用到再加。

## 8. 待确认

1. 矩阵放 `packages/toolchain.toml` 还是单独文件。
2. 份额取 `parallel / make_slots` 还是别的（比如固定 `parallel`，只靠闸门控节点数）。
3. go 要不要现在就进矩阵（现在只有 libcoraza 的 `go build`、xcaddy 的 `go install`）。
4. make 版本要不要探测：管道形式全版本通用，现在不探测；只在 ninja 上按 `min_version` 判。
