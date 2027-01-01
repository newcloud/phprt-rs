# RabbitMQ 手册

这篇写 RabbitMQ 服务端产品的安装、Erlang 运行前提、运行期目录隔离和本机验证。
通用的下载、离线、代理、全局安装、输出和 `scheme` 参数见 [USER.md](USER.md)，
不在这里重复。

## 1. 安装

```bash
phprt install rabbitmq@4.4
```

当前只有 4.4 线，对应 4.4.2；安装树是 `.phprt/rabbitmq-4.4.2/`。RabbitMQ 使用官方
通用 Unix 二进制发行包 `rabbitmq-server-generic-unix-4.4.2.tar.xz`，不做源码编译，
也不打包 Erlang/OTP。安装树保留发行包原样布局：

```text
sbin/             rabbitmq-server、rabbitmqctl、rabbitmq-plugins 等脚本
plugins/          插件目录（含 management 等插件，只读源目录）
escript/          命令行 escript 入口
etc/rabbitmq/     安装包自带目录（phprt 不写这里）
share/            手册页
INSTALL
LICENSE*
```

RabbitMQ 不生成项目入口，直接用安装树里的脚本：

```bash
ls .phprt/rabbitmq-4.4.2/sbin/rabbitmq-*
```

recipe 只执行解压后的整体复制，`plan` 不引入 `erl`、Erlang/OTP 或编译工具；安装在
没有 `erl` 的宿主机上也能完成。

## 2. Erlang/OTP 运行前提

RabbitMQ 4.4 只安装服务端二进制，**Erlang/OTP 由宿主或运行环境提供**，phprt 不下载、
不安装、不管理 Erlang。安装、`plan` 和安装后 `verify` 都不调用 `erl`。

4.4.2 要求 **Erlang/OTP 27.0 ～ 29.x**；Erlang 26 已 EOL，不再支持。启动脚本通过
`PATH` 调用 `erl`、`escript` 和 `epmd`，所以把 Erlang 的 `bin` 放进 `PATH` 即可。
集群部署时建议所有节点使用同一 Erlang 大版本。

检查当前 `PATH` 的版本：

```bash
erl -noshell -eval 'io:format("~s~n", [erlang:system_info(otp_release)]), halt().'
```

输出应为 `27`、`28` 或 `29`。

### 可选安装来源（文档指引，phprt 不执行）

以下命令和仓库配置需要 root 权限或修改宿主包管理器配置，由使用者按环境和发行版
自行执行。发行版自带仓库的 Erlang 往往过旧或不在支持范围内，安装后先用上面的命令
确认版本。

- **Fedora / RHEL / CentOS Stream / Rocky / Alma / Oracle Linux 等 RPM 发行版**：
  使用 Team RabbitMQ 的 zero-dependency Erlang RPM。官方
  [install-rpm](https://www.rabbitmq.com/docs/install-rpm) 给出 `/etc/yum.repos.d/`
  的完整仓库配置；Fedora 41～43、RHEL 9/10 等 modern 发行版使用
  `https://yum1.rabbitmq.com/erlang/el/9/$basearch` 与
  `https://yum2.rabbitmq.com/erlang/el/9/$basearch`（另有 `noarch` 仓库）。仓库来源
  见 [rabbitmq/erlang-rpm](https://github.com/rabbitmq/erlang-rpm)。
- **Debian / Ubuntu**：使用 Team RabbitMQ 的 apt 仓库
  （`deb1.rabbitmq.com/rabbitmq-erlang/<发行版>` / `deb2.rabbitmq.com/rabbitmq-erlang/<发行版>`）
  或 Launchpad 上的 Team RabbitMQ Erlang PPA；完整步骤见官方
  [install-debian](https://www.rabbitmq.com/docs/install-debian) 的
  “Install Erlang”部分。
- **其他环境**：从 [erlang.org](https://www.erlang.org/downloads) 获取预编译包，或用
  [kerl](https://github.com/kerl/kerl) 从源码构建；也可在运行环境（例如自带 Erlang 的
  容器镜像）里提供 `erl`、`escript`、`epmd`。phprt 不替使用者选择或安装。

## 3. 运行期目录隔离

通用 Unix 包默认把配置、日志和数据目录放在 `$RABBITMQ_HOME`（安装树）里，直接启动会写
安装树。运行时需要把可变路径全部重定位到安装树外。推荐使用模板和脚本：
[`packages/product/rabbitmq/share/`](../../packages/product/rabbitmq/share/NOTES.md)。

已验证可用于重定位的环境变量：

| 变量 | 通用 Unix 包默认位置 | 说明 |
| --- | --- | --- |
| `HOME` | 真实用户 home | 隔离 `~/.erlang.cookie`，避免读写真实 home |
| `RABBITMQ_CONF_ENV_FILE` | `$RABBITMQ_HOME/etc/rabbitmq/rabbitmq-env.conf` | 启动脚本读取的 shell 配置 |
| `RABBITMQ_CONFIG_FILE` | `$RABBITMQ_HOME/etc/rabbitmq/rabbitmq.conf` | 主配置 |
| `RABBITMQ_CONFIG_FILES` | `$RABBITMQ_HOME/etc/rabbitmq/conf.d` | 附加配置目录 |
| `RABBITMQ_ADVANCED_CONFIG_FILE` | `$RABBITMQ_HOME/etc/rabbitmq/advanced.config` | Erlang term 配置 |
| `RABBITMQ_ENABLED_PLUGINS_FILE` | `$RABBITMQ_HOME/etc/rabbitmq/enabled_plugins` | 启用插件清单 |
| `RABBITMQ_LOG_BASE` | `$RABBITMQ_HOME/var/log/rabbitmq` | 日志目录 |
| `RABBITMQ_MNESIA_BASE` | `$RABBITMQ_HOME/var/lib/rabbitmq/mnesia` | 数据根目录；feature flag 文件也在这里 |
| `RABBITMQ_MNESIA_DIR` | `$RABBITMQ_MNESIA_BASE/$RABBITMQ_NODENAME` | 本节点数据目录 |
| `RABBITMQ_FEATURE_FLAGS_FILE` | `$RABBITMQ_MNESIA_BASE/$RABBITMQ_NODENAME-feature_flags` | feature flag 文件；随 `RABBITMQ_MNESIA_BASE` 移出安装树 |
| `RABBITMQ_PID_FILE` | `$RABBITMQ_MNESIA_DIR.pid` | pid 文件 |
| `RABBITMQ_PLUGINS_DIR` | `$RABBITMQ_HOME/plugins` | 指向安装树内只读插件源目录 |
| `RABBITMQ_PLUGINS_EXPAND_DIR` | `$RABBITMQ_MNESIA_BASE/$RABBITMQ_NODENAME-plugins-expand` | 插件展开目录，必须可写且在图外 |
| `ERL_EPMD_PORT` | `4369` | 独立 epmd 端口，避免影响宿主已有 Erlang 服务 |

`RABBITMQ_NODENAME` 用测试专用节点名（如 `rabbit_smoke@localhost`）；监听地址和端口
写在渲染后的 `rabbitmq.conf` 中，例如：

```conf
listeners.tcp.default = 127.0.0.1:5679
management.tcp.ip = 127.0.0.1
management.tcp.port = 15679
distribution.listener.interface = 127.0.0.1
distribution.listener.port_range.min = 25679
distribution.listener.port_range.max = 25679
```

`rabbitmq.conf` 的 `distribution.listener.*` 对应 Erlang 分布监听；`rabbitmqctl` 也
通过 `ERL_EPMD_PORT` 和分布端口连接节点。默认 `guest` 账号只允许本机连接。

## 4. 本机启动和验证

### 使用 share 脚本（推荐）

```bash
PHP_BIN=/path/to/php-with-amqp \
bash packages/product/rabbitmq/share/start-test.sh
```

脚本需要 `PATH` 中有 Erlang/OTP 27～29 的 `erl`，以及带 `amqp` 扩展的 PHP（用 `PHP_BIN`
指定）。它在 `/tmp/opencode/rabbitmq-share-test` 创建临时目录，渲染
`rabbitmq.conf.example`，使用独立节点名、自定义 AMQP/管理/分布/epmd 端口启动单节点，
检查 `rabbitmqctl status` 和管理 HTTP API，再运行 PHP `amqp` 扩展真实收发一条 durable
队列消息，最后停止节点、清理本次 epmd、删除临时目录并比对安装树启动前后的清单。
成功后最后输出 `RABBITMQ_SHARE_TEST_OK`。

可用环境变量覆盖：`RABBITMQ_TREE`、`WORK`、`AMQP_PORT`（默认 16729）、
`MANAGEMENT_PORT`（默认 16730）、`DIST_PORT`（默认 26729）、`EPMD_PORT`（默认 14369）。
详情见 [`packages/product/rabbitmq/share/NOTES.md`](../../packages/product/rabbitmq/share/NOTES.md)。

durable 队列和持久消息跨重启验证见 `packages/product/rabbitmq/share/persistence-test.sh`：

```bash
PHP_BIN=/path/to/php-with-amqp \
bash packages/product/rabbitmq/share/persistence-test.sh
```

它在树外临时数据目录启动节点、发布 `delivery_mode=persistent` 消息、停止并复用同一数据
目录重启后取回校验，成功输出 `RABBITMQ_PERSISTENCE_TEST_OK`。

`share/rabbitmq.env.example` 和 `share/rabbitmq.service.example` 是安装树外持久运行与
systemd --user 启动模板：`EnvironmentFile` 把 cookie、配置、日志、Mnesia/Khepri 数据、
feature flags、pid、插件展开目录和 epmd 端口都指向安装树外，服务用 `Type=simple`
前台执行 `rabbitmq-server`，并设置 `LimitNOFILE=65536`。模板通过 `systemd-analyze verify`；
实际 `systemctl --user start` 需要宿主提供 Erlang/OTP，本次未在无 Erlang 的宿主上启动验证。
步骤见 [`packages/product/rabbitmq/share/NOTES.md`](../../packages/product/rabbitmq/share/NOTES.md)。

TLS、独立用户/VHost/队列权限和 guest 非回环拒绝的自动测试见
`packages/product/rabbitmq/share/tls-acl-test.sh`：

```bash
PHP_BIN=/path/to/php-with-amqp \
bash packages/product/rabbitmq/share/tls-acl-test.sh
```

脚本用临时 `openssl` CA/服务端证书启动 TLS-only 节点（`listeners.tcp = none`、
`listeners.ssl.default`、`ssl_options.cacertfile` / `certfile` / `keyfile`），验证
PHP `amqp` 的 `AMQP_CA_CERT` / `AMQP_VERIFY` 连接、`phprt_tls` 用户在 `/phprt-test`
的队列名前缀权限放行、越权 vhost/队列和错误 CA 被拒绝，成功输出
`RABBITMQ_TLS_ACL_TEST_OK`。

### 手工启动示意

以下步骤只演示最小流程；实际启动前必须按上一节把所有运行期路径指向安装树外：

```bash
T=.phprt/rabbitmq-4.4.2
RUN=/tmp/rabbitmq-smoke
mkdir -p "$RUN"/{home,etc/conf.d,log,mnesia,plugins-expand}
printf '[rabbitmq_management].\n' > "$RUN/etc/enabled_plugins"
# 按上面的配置示例写 "$RUN/etc/rabbitmq.conf"，端口按本机空闲端口调整

export HOME="$RUN/home"
export RABBITMQ_NODENAME="rabbit_smoke@localhost"
export RABBITMQ_CONF_ENV_FILE="$RUN/etc/rabbitmq-env.conf"
export RABBITMQ_CONFIG_FILE="$RUN/etc/rabbitmq.conf"
export RABBITMQ_CONFIG_FILES="$RUN/etc/conf.d"
export RABBITMQ_ADVANCED_CONFIG_FILE="$RUN/etc/advanced.config"
export RABBITMQ_ENABLED_PLUGINS_FILE="$RUN/etc/enabled_plugins"
export RABBITMQ_LOG_BASE="$RUN/log"
export RABBITMQ_MNESIA_BASE="$RUN/mnesia"
export RABBITMQ_MNESIA_DIR="$RUN/mnesia/$RABBITMQ_NODENAME"
export RABBITMQ_PID_FILE="$RUN/rabbitmq.pid"
export RABBITMQ_PLUGINS_DIR="$T/plugins"
export RABBITMQ_PLUGINS_EXPAND_DIR="$RUN/plugins-expand"
export ERL_EPMD_PORT=14369

"$T/sbin/rabbitmq-server" >"$RUN/server.log" 2>&1 &
"$T/sbin/rabbitmqctl" await_startup
"$T/sbin/rabbitmqctl" status
curl -fsS -u guest:guest http://127.0.0.1:15679/api/overview
```

停止节点并清理本次启动的自定义端口 epmd：

```bash
"$T/sbin/rabbitmqctl" shutdown
ERL_EPMD_PORT=14369 epmd -kill
```

不要直接 `pkill epmd`，那会影响宿主上其他 Erlang 服务。RabbitMQ 4.4 默认禁止
non-exclusive、transient 队列；验证消息时使用 durable 或 exclusive 队列。

### PHP AMQP 收发

PHP `amqp` 2.3 使用 C 扩展的 `AMQPConnection` / `AMQPChannel` / `AMQPQueue` /
`AMQPExchange` 类（不是 php-amqplib）。`connect()` 和 `publish()` 返回 `void`，不要用
返回值判断成功，要用异常和实际收消息校验：

```bash
AMQP_HOST=127.0.0.1 AMQP_PORT=5679 AMQP_QUEUE=phprt_rmq_smoke \
  "$PHP_BIN" packages/product/rabbitmq/share/amqp-smoke.php
```

脚本声明 `AMQP_DURABLE` 队列，经默认交换机发布 `hello-rabbitmq-php`，取回断言消息体
一致后删除队列；输出包含 `amqp=2.3.0` 和 `received=hello-rabbitmq-php`。PHP `amqp`
组件的安装、API 要点和独立的连接测试见
[`packages/components/php/amqp/share/NOTES.md`](../../packages/components/php/amqp/share/NOTES.md)。

## 5. 版本与更新

`source.toml` 指向 GitHub Release 的官方通用 Unix 包地址，并记录 sha256。
`phprt catalog update rabbitmq` 从 GitHub Releases API 查询 `rabbitmq-server-generic-unix-*.tar.xz`
资产，只匹配 4.4.x 稳定补丁；`phprt update rabbitmq@4.4` 按更新后的 catalog 升级安装。
升级补丁只替换发行包，不会改动安装树外的临时数据目录。

## 6. 生产注意事项与未覆盖项

- phprt 安装本身不生成或初始化 systemd unit、数据目录、cookie、账号或集群配置；
  share 提供了 systemd --user 和持久运行模板，但需使用者按部署环境准备目录、配置和
  权限后手动启用。
- 生产部署前确认 `ulimit -n`（RabbitMQ 官方建议较高文件描述符上限，例如 65536）、
  数据目录和 cookie 权限、`guest` 仅本机可用，并创建独立账号和权限。
- 已实测单节点、回环地址、临时端口、management 插件、PHP AMQP 基本收发、durable
  队列/持久消息跨重启恢复、TLS 服务端证书（服务端 CA 校验与错误 CA 拒绝）、独立用户/
  vhost/队列权限和 guest 非回环拒绝；systemd 模板只通过 `systemd-analyze verify`，未实际
  `systemctl --user start`。多节点集群、mTLS 客户端证书、SASL、TLS 调优、management TLS、
  联邦/Shovel、MQTT/STOMP、跨版本升级和性能调优未覆盖，需要按官方文档另行配置验证。
