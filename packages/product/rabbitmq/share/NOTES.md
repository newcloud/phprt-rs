# RabbitMQ 服务端使用与启动测试说明

这里放 RabbitMQ 4.4 安装后的使用参考、配置模板和本地启动测试脚本，不修改 phprt
的安装树。

## 安装与运行前提

```bash
phprt install rabbitmq@4.4
```

安装树默认是 `.phprt/rabbitmq-4.4.2/`，保留官方通用 Unix 二进制发行包原样目录：

```text
sbin/             rabbitmq-server、rabbitmqctl、rabbitmq-plugins 等脚本
plugins/          插件源目录（只读）
escript/          命令行 escript 入口
etc/rabbitmq/     发行包自带目录
share/            手册页
INSTALL
LICENSE*
```

安装阶段只复制发行包，不需要、也不调用 `erl`。运行 RabbitMQ 需要宿主提供
**Erlang/OTP 27.0～29.x**（Erlang 26 已 EOL，不再支持）；`erl`、`escript`、`epmd`
通过 `PATH` 找到。phprt 不下载或管理 Erlang，详细版本检查命令和可选安装来源见
[`docs/manual/RABBITMQ.md`](../../../../docs/manual/RABBITMQ.md) 第 2 节。

用 PHP `amqp` 扩展验证时需要带 `amqp` 扩展的 PHP；PHP `amqp` 2.3 使用
`AMQPConnection` / `AMQPChannel` / `AMQPQueue` / `AMQPExchange`，不是 php-amqplib。

## 文件

```text
share/
├── NOTES.md                       本文件
├── rabbitmq.conf.example          单节点本机临时测试配置模板
├── rabbitmq.env.example           systemd --user / 本机持久运行的 EnvironmentFile 模板
├── rabbitmq.service.example       systemd --user 前台服务模板
├── amqp-smoke.php                 PHP amqp 扩展声明 durable 队列、发布、取回、删除
├── amqp-persistence.php           durable 队列持久消息的 publish / consume 测试脚本
├── start-test.sh                  临时节点启动、管理 API、PHP 收发、清理和树清单校验
└── persistence-test.sh            durable 队列与消息跨重启持久化测试
```

## 启动测试

```bash
PHP_BIN=/path/to/php-with-amqp bash start-test.sh
```

脚本要求 `PATH` 里的 Erlang/OTP 主版本为 27、28 或 29，并要求 `PHP_BIN` 带 `amqp`
扩展（缺任一项直接退出）。默认值：

| 环境变量 | 默认值 | 说明 |
| --- | --- | --- |
| `RABBITMQ_TREE` | `<repo>/.phprt/rabbitmq-4.4.2` | RabbitMQ 安装树 |
| `PHP_BIN` | `php` | 带 `amqp` 扩展的 PHP |
| `WORK` | `/tmp/opencode/rabbitmq-share-test` | 安装树外的临时目录，不能在安装树内 |
| `AMQP_PORT` | `16729` | AMQP 监听端口 |
| `MANAGEMENT_PORT` | `16730` | 管理 HTTP 端口 |
| `DIST_PORT` | `26729` | Erlang 分布监听端口 |
| `EPMD_PORT` | `14369` | 本次测试专用 epmd 端口 |

脚本执行顺序：

1. 检查 `erl` 版本、`epmd`、`curl`、PHP `amqp` 扩展；确认四个端口都未被占用、
   `WORK` 不在安装树内；
2. 在临时目录创建隔离的 `HOME`、配置目录、日志、Mnesia 数据目录和插件展开目录，
   渲染 `rabbitmq.conf.example`，写入只启用 management 插件的 `enabled_plugins`；
3. 记录安装树清单（目录/文件类型、路径、内容 sha256），用自定义节点名启动
   `rabbitmq-server`，等待 `rabbitmqctl status` 就绪；
4. 断言版本为 4.4.x、节点名一致，访问 `/api/overview` 确认 management 插件和版本；
5. 运行 `amqp-smoke.php`：声明 durable 队列，经默认交换机发布
   `hello-rabbitmq-php`，取回并断言消息体一致；
6. 用 `rabbitmqctl shutdown` 停止节点，清理本次启动的自定义端口 epmd，确认 epmd 端口
   释放；
7. 重新计算安装树清单并和启动前比较，最后删除临时目录。

失败时会把最后 80 行 `server.log` 打印到 stderr。成功时输出
`RABBITMQ_SHARE_TEST_OK`。

手动检查时可用模板和 `amqp-smoke.php`，完整环境变量列表见
[`docs/manual/RABBITMQ.md`](../../../../docs/manual/RABBITMQ.md) 第 3、4 节。

## 持久化测试

```bash
PHP_BIN=/path/to/php-with-amqp bash persistence-test.sh
```

脚本默认使用 `RABBITMQ_TREE=<repo>/.phprt/rabbitmq-4.4.2`、临时目录
`/tmp/opencode/rabbitmq-persistence-test`、AMQP 端口 `16929`、分布端口 `26929`、
epmd 端口 `14389`。它复用同一个树外数据目录和节点名：第一次启动节点，用 PHP
`amqp` 扩展声明 durable 队列并通过默认交换机发布一条 `delivery_mode=persistent`
（`AMQP_DELIVERY_MODE_PERSISTENT`）的消息；停止节点后重新启动同一节点，再从该队列
取出并校验消息内容一致，最后删除队列、停止节点、清理本次 epmd 和临时目录，并比较
安装树清单。成功时输出 `RABBITMQ_PERSISTENCE_TEST_OK`。

## systemd --user 模板与持久配置

`rabbitmq.env.example` 和 `rabbitmq.service.example` 是安装树外持久运行的本机模板：

```bash
TREE=$PWD/.phprt/rabbitmq-4.4.2
RUN=$HOME/.local/share/rabbitmq
mkdir -p "$RUN"/{home,conf/conf.d,log,data}
sed -e "s|@TREE@|$TREE|g" \
    -e "s|@HOME_DIR@|$RUN/home|g" \
    -e "s|@CONF_DIR@|$RUN/conf|g" \
    -e "s|@LOG_DIR@|$RUN/log|g" \
    -e "s|@DATA_DIR@|$RUN/data|g" \
    -e "s|@NODE_NAME@|rabbit@localhost|g" \
    -e "s|@EPMD_PORT@|14369|g" \
    packages/product/rabbitmq/share/rabbitmq.env.example > "$RUN/rabbitmq.env"
chmod 600 "$RUN/rabbitmq.env"
# 把配置写入 $RUN/conf/rabbitmq.conf，确认 $RUN/conf/enabled_plugins 为 []. 或所需插件列表
sed -e "s|@TREE@|$TREE|g" -e "s|@ENV_FILE@|$RUN/rabbitmq.env|g" \
    packages/product/rabbitmq/share/rabbitmq.service.example > "${XDG_CONFIG_HOME:-$HOME/.config}/systemd/user/rabbitmq.service"
systemctl --user daemon-reload
systemctl --user enable --now rabbitmq.service
```

模板固定使用 `Type=simple`、`ExecStart=@TREE@/sbin/rabbitmq-server`、
`EnvironmentFile=@ENV_FILE@` 和 `LimitNOFILE=65536`；环境文件把 `HOME`、cookie、配置、
日志、Mnesia/Khepri 数据、feature flags、pid、插件展开目录和 epmd 端口全部指向安装树外。
运行前需要创建好这些目录并在 `$RUN/conf/rabbitmq.conf` 写端口和监听配置；
`rabbitmq.env` 含运行路径和 cookie 的 HOME 位置，建议 `chmod 600`。停止用
`systemctl --user stop rabbitmq.service`，日志用 `journalctl --user -u rabbitmq.service`。
模板已用 `systemd-analyze verify` 验证；实际 `systemctl --user start` 未在本次宿主运行，
因为宿主没有 Erlang/OTP，模板的启动行为与上面的前台 `rabbitmq-server` 测试一致。

## 实测结果

测试日期：2027-01-01。环境：podman 容器 Fedora 43，Erlang/OTP 29.2.1（来自
`https://yum1.rabbitmq.com/erlang/el/9/x86_64/` 仓库，额外安装 `libomp`），
RabbitMQ 4.4.2 官方通用 Unix 包，PHP 8.5.14 + `amqp` 2.3.0（`librabbitmq` 0.18.1）。
安装树和 PHP 树只读挂载，在容器内执行：

```bash
PHP_BIN=/php/bin/php bash /repo/packages/product/rabbitmq/share/start-test.sh
```

输出：

```text
RabbitMQ version: 4.4.2
Node name: rabbit_share_2@localhost
php=8.5.14 amqp=2.3.0 queue=phprt_rmq_share_2_666 received=hello-rabbitmq-php
erlang_otp=29 amqp_port=16729 management_port=16730 dist_port=26729 epmd_port=14369
RABBITMQ_SHARE_TEST_OK
```

持久化测试在同一批 podman 环境中使用已有 PHP 8.5.14 + `amqp` 2.3.0 树运行：

```text
published=persist-hello-rabbitmq-php-10017
consumed=persist-hello-rabbitmq-php-10017
queue=phprt_rmq_persist_4047_10657 payload=persist-hello-rabbitmq-php-10017 restart=ok
RABBITMQ_PERSISTENCE_TEST_OK
```

另外在 podman 中手工验证过：只读安装树上 `rabbitmqctl status` / `list_queues` /
`list_exchanges` 正常；`rabbitmq-plugins --offline enable rabbitmq_management` 只写
树外 `enabled_plugins`；management API `/api/overview` 用 `guest:guest` 返回
RabbitMQ 4.4.2 JSON；PHP AMQP 发布和取回 `hello-rabbitmq-php` 成功；停止后没有残留
`beam.smp`、`rabbitmq-server` 或自定义端口 epmd 进程，相关端口无监听，临时目录已删除；
安装树清单在启动前后一致（只读挂载也阻止了写入，但脚本仍用清单比较确认）。
`rabbitmq.service.example` 渲染后通过宿主 `systemd-analyze verify`（退出码 0）。

## 未覆盖与注意事项

- `start-test.sh` 和 `persistence-test.sh` 只测试单节点、回环地址、无 TLS/SASL 的
  PHP AMQP 基本收发和持久化重启；多节点集群、TLS/SASL、联邦/Shovel、MQTT/STOMP、
  publisher confirms、跨版本升级和性能调优未覆盖。
- `rabbitmq.service.example` 只做了 `systemd-analyze verify`，未在宿主 `systemctl --user`
  下实际启动（宿主没有 Erlang/OTP）；需要时在已提供 Erlang 的宿主机按上面的步骤启用。
- `rabbitmq.conf.example` 和脚本使用临时端口与临时数据目录，不能直接当生产配置；
  生产要按环境调整监听地址、数据目录、权限、`ulimit -n`（官方建议较高文件描述符上限，
  例如 65536）和账号（默认 `guest` 仅本机可用）。
- RabbitMQ 4.4 默认禁止 non-exclusive、transient 队列；测试脚本使用 durable 队列。
- 脚本只清理本次自定义 `EPMD_PORT` 上的 epmd，不 `pkill` 宿主其他 epmd。
- RabbitMQ 4.4 的启动日志可能显示 `Timeout: 60.0 seconds ...` 这类提示，`rabbitmqctl`
  命令仍可正常返回，不要仅凭提示判定失败。
