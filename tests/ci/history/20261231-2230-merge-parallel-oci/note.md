# 分层并发在 OCI 构建环境里（2026-12-31）

`test.sh [dev]`：debian:13（`docker.m.daocloud.io/library/debian:13`），每次新根目录、新实例，
完整重建 `php@8.5 --component gd`。不带参数时先测开发构建，再用 `scripts/package.sh` 打包、解压后用包里的 `phprt` 测。

| phprt | 结果 | 总耗时 | 编译 / 复用 |
| --- | --- | --- | --- |
| 开发构建（`--resources` 指向仓库） | 第一次失败：`--resources 指向的目录 … 缺少 packages/ 或 bundles/` | 0.7 s | — |
| 开发构建（修复后） | `分层并发，同时最多 8 个节点，共 24 个`；PHP 8.5.14 NTS，46 个模块含 gd | 926.7 s | 24 / 0 |
| 发行包 `phprt-0.4.4-x86_64-unknown-linux-gnu.tar.gz` | 同上 | 987.9 s | 24 / 0 |

- 总耗时大部分是新实例里 `apt-get` 装 binutils / gcc / g++ / cmake / make / perl 等；发行包那次编译本身从
  21:55:30 开始，约 172 s 结束（宿主 203 s）。
- 发行包内容：`phprt`、`phprt.toml`、`packages/`、`bundles/`、`docs/`、`LICENSE`，不含 phprt-logview。
- 失败原因：转发进容器的参数去掉了 `--root` / `--download-dir` 等宿主路径，漏了 `--resources`；
  容器里资源目录挂在 `/packages`、`/bundles`，由 `/phprt` 同级找到。主线原有问题，与分层并发无关。
