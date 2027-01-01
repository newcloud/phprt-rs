# 2027-01-01 22:00 RabbitMQ 4.4 官方二进制包产品与 share

给 phprtv3 新增 `rabbitmq@4.4` 服务端产品（补丁 4.4.2），只安装官方通用 Unix 二进制包；
按 A + C 方式由宿主提供 Erlang/OTP，文档给出安装指引，并在 share 中用 PHP `amqp`
扩展做真实收发测试。

## 新增文件

- `packages/product/rabbitmq/`（`package.toml`、`source.toml`、`rabbitmq.star`、`_profile.star`）
- `packages/product/rabbitmq/share/`（`NOTES.md`、`rabbitmq.conf.example`、`amqp-smoke.php`、`start-test.sh`）
- `bundles/product/rabbitmq/rabbitmq@4.4.toml`
- `docs/manual/RABBITMQ.md`，并更新 `docs/manual/README.md`、`docs/README.md`
- `docs/history/completed/RABBITMQ-PRODUCT.md`（原 `docs/plan/RABBITMQ-PRODUCT.md` 归档并修正事实）
- 本测试脚本与记录

## 实现要点

- 官方包 `rabbitmq-server-generic-unix-4.4.2.tar.xz` 通过 gh-proxy 下载到
  `/tmp/opencode/rabbitmq-dl/`，实际 sha256
  `0760d7f6e6701efce0cd2dd54a74eb17676b82934247b46cf674137c98d99280`；解压后顶层目录是
  `rabbitmq_server-4.4.2/`（不是计划初稿写的 `rabbitmq_4.4.2/`）。
- `build = script(...)` 只执行 `sh -c 'mkdir -p "$prefix"; cp -a . "$prefix"/'`；
  没有 configure、编译、链接，没有 `toolchain`、`env` 和依赖。
- profile `tools` 只有 `sh`，`verify` 只检查 `sbin/` 三个脚本可执行、`plugins/` 和
  `plugins/rabbit_common-*/ebin/rabbit_common.app` 存在，不调用 `erl`。
- `rabbitmq.star` 声明产物 `sbin/rabbitmq-server`、`sbin/rabbitmqctl`、
  `sbin/rabbitmq-plugins`、`plugins/rabbit_common-*/ebin/rabbit_common.app`。
- `[product_build.lto] enabled = false`。
- `source.toml` 的 `[upstream]` 从 GitHub Releases API 匹配
  `rabbitmq-server-generic-unix-<版本>.tar.xz`，版本从资产文件名提取并保留后缀，
  预发布由 Rust 侧过滤。
- share 的 `start-test.sh` 检查 `erl` 主版本 27～29、`epmd`、`curl` 和带 `amqp` 扩展的
  `PHP_BIN`；在树外临时目录渲染配置、启用 management 插件、自定义节点名和
  AMQP/管理/分布/epmd 端口；运行 `amqp-smoke.php`（durable 队列、默认交换机发布、
  取回校验、删除队列）；停止节点、清理自定义端口 epmd、比对安装树清单并删除临时目录。

## 验证结果

- 宿主没有 `erl`；`phprt install rabbitmq@4.4 --offline` 成功（复用缓存里的 patchelf），
  安装树 `.phprt/rabbitmq-4.4.2/`，`plan` 无 `erl`/`erlc`/`escript`，
  `show rabbitmq@4.4` 显示 4.4.2，`catalog update --dry-run rabbitmq` 显示
  `4.4 无更新 4.4.2`。
- `python3 scripts/check-bundles.py` 通过；`cargo test -p phprt-upstream` 45 个测试通过。
- 在 podman Fedora 43 容器中安装 Erlang/OTP 29.2.1（来自
  `https://yum1.rabbitmq.com/erlang/el/9/x86_64/`）和 `libomp`；使用只读安装树运行
  `start-test.sh`（`PHP_BIN=/php/bin/php`，PHP 8.5.14 + `amqp` 2.3.0）：
  `RABBITMQ_SHARE_TEST_OK`，输出见 `packages/product/rabbitmq/share/NOTES.md`。
- 测试后自定义端口 14369 的 epmd 已 kill，无 `beam.smp`/`rabbitmq-server` 残留，
  无待测端口监听，临时目录已删除；测试容器和临时镜像已清理。
- 手工在 podman 中也验证过只读安装树上的 `rabbitmqctl status` / `list_queues` /
  `list_exchanges`、management API `/api/overview` 和 PHP 发布取回 `hello-rabbitmq-php`。

## 环境与未处理项

- Erlang/OTP 9 代码仓库仅用于测试，未写入产品交付物；宿主和仓库中不包含 Erlang。
- 运行验证使用测试容器内的 Erlang 29.2.1 和仓库已有的 PHP 8.5.14 + amqp 2.3.0 备份树。
- 未测试多节点集群、TLS/SASL、联邦/Shovel、MQTT/STOMP、持久化恢复、systemd 集成
  和性能调优；这些不属于本次安装封装范围。
- `python3 scripts/check-docs.py check` 仍因仓库中既有的
  `docs/history/completed/PARENT-CONSTRAINTS.md` 指向缺失的 `../../plan/STATIC-LTO.md`
  失败；新增/修改的 RabbitMQ 文档链接另行检查无误，未改动无关文档。
