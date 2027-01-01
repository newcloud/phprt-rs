# Build Flow 接入声明独立成 buildflow.toml；jobserver 按矩阵接入：开发计划

状态：第 1～5 步已完成（进度见 §6）；§7 验收：libvips 两种池已通过（`tests/ci/history/20270101-jobserver-step4-matrix/`），
php-full-ext、OCI debian:13 gd 未做。做完后本文件移到 `docs/history/completed/`。

本文件是开发依据：只做这里写了的事；开发中遇到和本文件不一样的情况，先停下来问，再改本文件。

## 目录

- [1. 问题](#1-问题)
- [2. 目标](#2-目标)
- [3. buildflow.toml](#3-buildflowtoml)
- [4. jobserver 怎么传](#4-jobserver-怎么传)
- [5. script 的算力标记（待定）](#5-script-的算力标记待定)
- [6. 步骤](#6-步骤)
- [7. 验收](#7-验收)
- [8. 不做](#8-不做)
- [9. 已定](#9-已定)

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
- Build Flow 的接入声明（`[flow.*.linker]`、`[flow.meson.ccwrap]`）现在和编译器 / Linker 能力表一起放在
  `packages/toolchain.toml`；jobserver 也是 Flow 层面的事实，放进去会让这个文件更杂。

## 2. 目标

- `packages/toolchain.toml` 里的全部 `[flow.*]` 移到新文件 `packages/buildflow.toml`（只移动，不复制；
  包括 meson 的 `[flow.meson.linker]` 和 `[flow.meson.ccwrap]`）。`toolchain.toml` 只留 `[linkers.*]`、
  `[compilers.*]` 和 LTO 配方。
- 共享 jobserver 按宿主 make 版本只用一种形式；每种 Flow 按 `buildflow.toml` 的矩阵决定接 jobserver
  还是给固定份额。
- 传参方式是执行期的事，不进签名（和现在的 `MAKEFLAGS` 一样）。

## 3. buildflow.toml

```toml
# Build Flow 接入声明：每种 Flow 怎么接 Linker、编译器 wrapper 和共享 jobserver。
# 参数怎么拼是按 method 实现的固定机制，在 Rust 里；这里只声明用哪个 method、模板和变量名。
# 编译器、Linker、LTO 的能力表在 toolchain.toml。

# 共享 jobserver 的形式按宿主 make 版本定：4.4 起用 fifo（make 会原样传给它调的子进程），
# 更早只用 pipe。
[jobserver]
fifo_min_make = "4.4"

[flow.autoconf.linker]                 # 原样从 toolchain.toml 移来
method   = "env"
name     = "LDFLAGS"
template = "-fuse-ld={linker}"

[flow.autoconf.jobserver]              # 编译由 make 执行
tool      = "make"
protocols = ["fifo", "pipe"]

[[flow.cmake.linker.rules]]            # 原样移来（两条 rules）
# ...

[flow.cmake.jobserver]                 # 没有 recipe 指定 -G：Unix Makefiles，cmake --build 调 make
tool      = "make"
protocols = ["fifo", "pipe"]

[flow.meson.linker]                    # 原样移来
method   = "env"
name     = "LDFLAGS"
template = "-fuse-ld={linker}"

[flow.meson.ccwrap]                    # 原样移来
tool_feature = "keep_rpath"

[flow.meson.jobserver]                 # 编译由 ninja 执行；min_version 指 ninja 的版本
tool        = "ninja"
protocols   = ["fifo"]
min_version = "1.13"
fallback    = { method = "arg", template = "-j{share}" }

[flow.script.linker]                   # 原样移来
method   = "env"
name     = "LDFLAGS"
template = "-fuse-ld={linker}"

# script 的命令不固定：以 make 开头的命令按 make 对待（进编译闸门、拿令牌），其他命令默认不管。
[flow.script.jobserver]
tool      = "make"
protocols = ["fifo", "pipe"]
```

**支持表**（和上面的配置一一对应；数据来自 §4.1 实测和 ninja 手册）：

| Build Flow | 编译由谁执行 | fifo 池（make ≥ 4.4） | pipe 池（make ≤ 4.3） |
| --- | --- | --- | --- |
| autoconf | make | 接 | 接 |
| cmake（Unix Makefiles） | make | 接 | 接 |
| meson | ninja ≥ 1.13 | 接 | 不接，`-j{share}` |
| meson | ninja < 1.13 | 不接，`-j{share}` | 不接，`-j{share}` |
| script | make（以 `make` 开头的命令） | 接 | 接 |

每个节点走哪一格在构建前就确定：池的形式看宿主 make 版本，ninja 版本看工具解析结果（meson recipe 必须声明
`ninja`）。表里没有「探测失败」一格。

- `tool`：这个 Flow 的编译由哪个程序执行；`min_version` 按它探测。
- `protocols`：这个程序认的形式。池的形式在列表里就只传这一种；不在，或版本低于 `min_version`，按 `fallback`
  给固定份额；没写 `fallback` 时报错（加载时校验：`protocols` 不含 `pipe` 的 Flow 必须写 `fallback`）。
- `{share}`：本节点分到的份额（算法见 §9）。
- 加载：`ccwrap::FlowRules`、`linker::Table` 改读 `buildflow.toml` 的 `[flow.*]`；`toolchain.toml` 里再出现
  `[flow.*]` 报错，提示移到 `buildflow.toml`。

## 4. jobserver 怎么传

只传一种形式，不同时写两种：ninja 解析 `MAKEFLAGS` 时最后一个认得的生效（ninja `src/jobserver.cc`），
pipe 写在后面 ninja 就忽略；make 4.3 把 `--jobserver-fds` / `--jobserver-auth` 当同一个选项，见到 `fifo:`
直接报错退出（§4.1 实测）。

| 宿主 make | 池 | autoconf / cmake / script 的 make | meson（ninja 1.13+） |
| --- | --- | --- | --- |
| 4.4 及以上（本机 Fedora 43、debian:13 都是 4.4.1） | fifo | `-j --jobserver-auth=fifo:PATH` | 同一个 fifo |
| 4.3 及以下 | pipe | `-j --jobserver-fds=R,W --jobserver-auth=R,W`（现在的形式） | `-j{share}` |

- FIFO 服务端自己写（mkfifo + 写 `parallel - 1` 个令牌；放 `<build-dir>/jobserver/`，进程结束删）。
  `jobserver` crate 只能建管道服务端；客户端（phprt 自己的编译闸门、configure 让核）用 crate 的
  `Client::from_env` 打开 `fifo:` 形式。
- pipe 池沿用现在的 `Client::new`。
- meson 的编译步骤标签改成 `build`（和 `cmake --build` 一致），进编译闸门。
- make 4.3 及以下时，make 里再调 ninja 的情况管不住（ninja 忽略 pipe），写进文档。

### 4.1 实测结果

记录在 `tests/ci/history/20270101-jobserver-probe/`。16 个各 0.5 s 的任务、上限 4：

| 池 | make 4.4 | make 4.4 → ninja | make 4.3 | make 4.3 → ninja | ninja 1.13 |
| --- | --- | --- | --- | --- | --- |
| fifo | 限住 | 限住 | 退出码 2：`invalid --jobserver-auth string 'fifo:…'` | 同左 | 限住 |
| pipe | 限住 | 没限住（16） | 限住 | 没限住（16） | 没限住（16），打警告 |

- 结论和 §4 的表一致：make ≥ 4.4 用 fifo 池，make、ninja、make 里再调 ninja 都限住；make ≤ 4.3 只能用 pipe 池，
  ninja 给份额。
- 两种形式一起写：fifo 在后 make 4.3 报错退出，pipe 在后 ninja 忽略；没有一种写法都满足，确认「只传一种」。

## 5. script 的算力标记（待定）

现有 28 个 `script(...)` recipe：24 个只有 `make`（或 `cmake` + `make`），2 个有 `go build` / `go install`
（libcoraza、xcaddy），2 个直接调 `gcc`（libcoraza、frankenphp），1 个没识别出构建命令（kafka）。
以 `make` 开头的命令已经归为 `build` 步骤（`src/build.rs` `dep_cmd_label`），进闸门、拿令牌。

**默认**：不写任何东西。`make` 开头的命令照上表；其他命令不管，按编译量很小处理。

**可选标记**（待定，不在本计划实现）：写在 `script(...)` 的单条命令上，命令运行期间从令牌池替它扣令牌，
做法同 configure 让核：

| 标记 | 运行期间扣的令牌 | 适合 |
| --- | --- | --- |
| 不写 | 0 | 很小的编译量（默认） |
| `small` | 1 | 单线程的小编译，如直接调一次 `gcc` |
| `medium` | 份额的一半 | 中等的多线程编译 |
| `large` | 一整份份额 | 大的多线程编译，如 `go build` |
| `exclusive` | 独占：别的节点都结束才开始，它在跑时不启动别的节点 | 很吃内存的链接、要用满整机的编译 |

- 标记是 recipe 声明的约束，写在 recipe 里，不进 `buildflow.toml`。
- 扣令牌只让别的节点少跑，不限制这条命令自己开多少线程；`go build` 要真限核还得 `-p {share}`，
  由 recipe 自己写或以后加字段，待定。
- 写在单条命令上，不写在整个 Flow 上：同一个 script 里常是 `cp`、`sed`，最后一条才是编译。

## 6. 步骤

| 步 | 内容 | 验证 | 进度 |
| --- | --- | --- | --- |
| 1 | `[flow.*]` 从 `toolchain.toml` 移到 `buildflow.toml`，加载代码改读新文件；文档里的路径一起改。不改行为 | 现有单元测试全过；`plan` 输出和改前一致 | 已完成 `f361fde` |

第 1 步顺带修的 bug：tool feature 的签名里 `{package_dir}` 被展开成绝对路径，meson `+keep_rpath` 的签名随资源目录位置变，
连带 cgif / glib / libvips 的 build_id 也变（复制一份资源目录 `plan` 就能复现）。改成算签名时 `{package_dir}` 保留原文，
补丁内容照旧按 `package_file_digests` 进签名。已有的 meson keep_rpath 工具目录和这三个包的 opt 条目 build_id 会变一次。
| 2 | 实测：make 4.3 见到 `fifo:` 的行为；make 4.4 把 fifo 传给子进程；ninja 1.13 用 fifo 能限住并发 | 小项目 + 计数脚本；结果写进本文件 | 已完成 `aeb169a`（结果见 §4.1） |
| 3 | 探测宿主 make 版本；FIFO 服务端；phprt 的闸门 / 让核改用同一个池 | 单元测试；现有分层并发测试 | 已完成 `c209eb1` |
| 4 | `[flow.*.jobserver]` 加载、校验；按矩阵传 jobserver 或份额；meson 编译步骤进闸门 | 单元测试 | 已完成 `54a8f10`、`13b4cfc`（测试串行） |
| 5 | 文档：USER.md §10.3.1、DESIGN.md、RECIPES.md、`buildflow.toml` 注释 | `check-docs.py` | 已完成 `6d27dbb` |

## 7. 验收

- libvips runtime-lib 完整重建：日志里没有 `Ignoring jobserver`；`system.tsv` 里编译进程数不超过 `--parallel`。
- php-full-ext 完整重建：成功，总耗时和改前对比。
- OCI debian:13 跑一次 gd。
- 单元测试、fmt、clippy 全过。

## 8. 不做

- §5 的算力标记（待定）。
- 防内存不足的准入服务。
- 让 phprt 当 ninja 的 `--jobserver-pool`。
- cmake 的 Ninja 生成器（现在没有 recipe 用）。

## 9. 已定

1. 份额 `{share}` = `parallel / make_slots`（向下取整，最少 1）；本机 `parallel` 23、`make_slots` 3，份额 7。
   走份额的节点编译前先从池里拿 `share` 个令牌、编译结束还回（和 configure 让核同一机制，只是个数不同），
   同时给命令传 `-j{share}`；总数不超过 `parallel`。
2. `fallback_arg = "-j{share}"`；「先拿令牌再跑」由 Rust 固定实现，配置只写参数模板。
3. `[jobserver] fifo_min_make = "4.4"` 放 `buildflow.toml` 顶层。没有 `[jobserver]` 时用 pipe 池（现在的行为）。
4. make 版本：宿主必须有 make，取 `make --version` 第一行 `GNU Make <版本>`；只在实际分层并发构建时取，
   `plan` 不取。
5. fifo 只管本次运行：`<build-dir>/jobserver/<哈希>.fifo`，哈希取「进程号 + 开始时间 + 项目根」的前 16 位；
   每次分层并发构建开始时建、结束时删。用 `--image` 时由容器里的 phprt 自己建。
