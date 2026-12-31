# 主线分层并发验收（2026-12-31）

`test.sh <产品@系列> <标签> [参数]`：独立根目录完整重建（opt、产品树、构建目录都是新的），24 核，`--parallel` 默认 23。

| 安装 | 方式 | 耗时 | 编译 / 复用 |
| --- | --- | --- | --- |
| php@8.5 `--component gd` | 自动（8 节点） | 203.3 s | 23 / 0 |
| php@8.5 `--component gd` | `--nodes 1` | 389.0 s | 23 / 0 |
| php-full-ext@8.5 | 自动（8 节点） | 442.3 s | 94 / 0 |
| php-full-ext@8.5 | `--nodes 1` | 1101.7 s | 94 / 0 |
| php@8.5 `--component gd`，4 核 8 GB（cgroup） | `--parallel 4 --nodes 1` | 462.4 s | 23 / 0 |
| php@8.5 `--component gd`，4 核 8 GB（cgroup） | `--parallel 4`（自动 2 节点） | 407.7 s | 23 / 0 |

两次 gd 都是 46 个模块、含 gd；`node-times.tsv` 分别写了 23 / 94 行。原型同场景：串行 393.1 s / 204.1 s，full-ext 426～464 s。

4 核 8 GB：`systemd-run --user --scope -p MemoryMax=8G -p MemorySwapMax=0 taskset -c 0-3`。

jobserver 检查（`jobserver-check.sh`，php@8.5 gd 198.7 s，每秒采样 181 次）：有 make 在跑的 118 次里
106 次所有 make 都带 `--jobserver-auth`，其余是 recipe 里跑 shell 命令的外层 make；编译器进程
（cc1 / cc1plus / lto1 / ld / collect2 等）最多 25、平均 5.4，一个链接任务会同时有 2～3 个进程。

FrankenPHP：第一次失败（xcaddy 与 go 同时跑，strip go 时 Text file busy），修复见 `114b65e`；
重跑 62 s 成功，`frankenphp version` v2.11.9，`php-cli` 输出 `8.5.14 1`。
