# PHP amqp 扩展使用与 RabbitMQ 连接测试说明

`amqp` 是 PHP 的 AMQP 客户端扩展（PECL `amqp`），构建时依赖 `rabbitmq-c`。phprt
负责编译扩展并装进 PHP 安装树；RabbitMQ 服务端、账号、队列和运行期配置由使用者维护。
服务端产品见 [`packages/product/rabbitmq/share/NOTES.md`](../../../../product/rabbitmq/share/NOTES.md)。

## 安装与确认

在 PHP 安装时选中 `amqp` 组件（当前版本线 `2.3`，补丁 `2.3.0`；依赖
`rabbitmq-c` 的 `0.18` 线）：

```bash
phprt install php@8.5 --component amqp
```

已安装 `php@8.5` 时也可以增量加入：

```bash
phprt add php@8.5 amqp
```

组件 recipe 支持 `static` / `shared` 两种模式，默认按当前安装意图选择；本说明和
`test.sh` 用的是默认 `shared` 构建：扩展装为 `lib/php/extensions/*/amqp.so`，
`etc/conf.d/20-amqp.ini` 加载它，`librabbitmq.so.4` 和依赖库复制到 PHP 树的
`lib/phprt/`，通过 `$ORIGIN` RPATH 解析，不需要设置 `LD_LIBRARY_PATH`。

安装后用该 PHP 树确认：

```bash
PHP=.phprt/php-8.5.14/bin/php
"$PHP" -m | grep -x amqp
"$PHP" --ri amqp | grep -E '^(Version|librabbitmq version)'
"$PHP" -r 'var_dump(extension_loaded("amqp"), class_exists("AMQPConnection"), phpversion("amqp"));'
```

也可以使用 phprt 生成的项目入口（如 `./myphp-8.5`），它会设置 `PHPRC`、
`PHP_INI_SCAN_DIR` 和扩展目录。

## PHP amqp 2.3 API 要点

- 使用 C 扩展类 `AMQPConnection`、`AMQPChannel`、`AMQPQueue`、`AMQPExchange`，
  不是 php-amqplib 的 `AMQPStreamConnection`。
- `AMQPConnection::connect()` 和 `AMQPExchange::publish()` 返回 `void`，不要用返回值
  判断成功；连接失败会抛 `AMQPException`，发布是否成功要通过队列实际收到消息验证。
- RabbitMQ 4.4 默认禁止 non-exclusive、transient 队列；声明队列时使用 durable
  （`$queue->setFlags(AMQP_DURABLE)`）或 exclusive 队列。
- 简单投递使用默认交换机（`$exchange->setName('')`），用队列名作为 routing key。

## 文件

```text
share/
├── NOTES.md               本文件
├── php-amqp-smoke.php     声明 durable 队列、发布、取回校验、删除队列
└── test.sh                启动临时 RabbitMQ（或连接已有节点）并运行 PHP 脚本
```

## 连接测试

最省事的方式是让 `test.sh` 启动临时单节点 RabbitMQ。需要指定带 `amqp` 扩展的 PHP：

```bash
PHP_BIN=/path/to/php-with-amqp bash packages/components/php/amqp/share/test.sh
```

`test.sh` 默认使用 `RABBITMQ_TREE=<repo>/.phprt/rabbitmq-4.4.2`、临时目录
`/tmp/opencode/php-amqp-share-test`、AMQP 端口 `16829`、Erlang 分布端口 `26829`、
自定义 epmd 端口 `14379`，可用环境变量覆盖：

```bash
PHP_BIN=/tmp/php-amqp/myphp-8.5 \
RABBITMQ_TREE=/abs/path/rabbitmq-4.4.2 \
WORK=/tmp/amqp-test \
AMQP_PORT=26829 \
DIST_PORT=26839 \
EPMD_PORT=14389 \
AMQP_USER=guest \
AMQP_PASSWORD=guest \
AMQP_VHOST=/ \
bash packages/components/php/amqp/share/test.sh
```

临时启动节点需要 `PATH` 中有 Erlang/OTP 27～29 的 `erl`/`epmd`，脚本会像
`packages/product/rabbitmq/share/start-test.sh` 一样把配置、日志、Mnesia、插件展开目录和
cookie 放到临时目录，使用独立节点名和自定义端口，退出时停止节点、清理本次 epmd、删除
临时目录并比对 RabbitMQ 安装树清单。

如果 RabbitMQ 已经在运行，直接指定 `RABBITMQ_ADDR=host:port`，脚本不会启动或停止节点，
也不需要 Erlang；此时不会创建临时目录：

```bash
PHP_BIN=/path/to/php-with-amqp \
RABBITMQ_ADDR=127.0.0.1:5672 \
AMQP_USER=guest \
AMQP_PASSWORD=guest \
AMQP_VHOST=/ \
bash packages/components/php/amqp/share/test.sh
```

也可以直接调用 PHP 脚本：

```bash
AMQP_HOST=127.0.0.1 AMQP_PORT=5672 \
AMQP_USER=guest AMQP_PASSWORD=guest AMQP_VHOST=/ \
  /path/to/php-with-amqp packages/components/php/amqp/share/php-amqp-smoke.php
```

`php-amqp-smoke.php` 会检查扩展、建立连接、声明一条 durable 队列（默认队列名为
`php_amqp_share_<pid>_<nonce>`）、经默认交换机发布一条带随机 nonce 的 JSON 消息、
从队列取回并比较消息体完全一致，最后删除队列；成功时输出 `PHP_AMQP_SMOKE_OK`。
`test.sh` 成功时最后输出 `PHP_AMQP_SHARE_TEST_OK`。

## 实测结果

测试日期：2027-01-01。先用 phprt 在隔离的临时项目根重新构建 PHP：

```bash
phprt install php@8.5 --component amqp \
  --root /tmp/opencode/php-amqp-test-root \
  --resources /home/z/testphp/phprtv3 \
  --download-dir /home/z/testphp/downloads \
  --build-dir /tmp/opencode/php-amqp-build \
  --opt-dir /home/z/testphp/phprtv3/.phprt/opt \
  --offline --no-refresh
```

结果：PHP 8.5.14（NTS），`amqp 2.3.0`，`librabbitmq 0.18.2`；新构建的
`myphp-8.5` 可加载扩展，`amqp.so` 的 `ldd` 显示 `librabbitmq.so.4`、`libssl.so.3`、
`libcrypto.so.3`、`libz.so.1` 均来自该 PHP 树的 `lib/phprt/`。

然后用 podman Fedora 43 容器提供 Erlang/OTP 29.2.1，把新 PHP 树和 RabbitMQ 4.4.2
安装树只读挂载进容器运行 `test.sh`：

默认临时节点路径输出：

```text
php=8.5.14 NTS
amqp=2.3.0
connected=127.0.0.1:16829 vhost=/
queue=php_amqp_share_709_2b67ee18 durable=1
received={"source":"php-amqp-share","nonce":"2b67ee18"}
PHP_AMQP_SMOKE_OK
PHP_AMQP_SHARE_TEST_OK
```

`RABBITMQ_ADDR=127.0.0.1:16839` 连接已有临时 RabbitMQ 节点也通过，输出包含：

```text
connected=127.0.0.1:16839 vhost=/
queue=php_amqp_share_1419_1e4c84e3 durable=1
received={"source":"php-amqp-share","nonce":"1e4c84e3"}
PHP_AMQP_SMOKE_OK
PHP_AMQP_SHARE_TEST_OK
```

测试结束后容器内没有残留的非僵尸 `beam.smp`/`rabbitmq-server`/`epmd` 进程，没有待测
端口监听，临时目录已删除；RabbitMQ 安装树清单在测试前后一致。

## 注意事项与未覆盖项

- 只实测了本机回环地址、默认 `guest` 用户、单节点 RabbitMQ、durable 队列和默认交换机；
  TLS/SSL 连接（`amqp.cacert` / `amqp.cert` / `amqp.key` 等）、SASL、ACL/vhost 权限、
  exchange-to-exchange 绑定、consumer 预取与确认模式没有覆盖。需要 TLS 时按扩展
  `--ri amqp` 里的 `amqp.*` INI 选项配置并加载证书。
- 本次新构建验证的是默认 `shared` 模式；组件 recipe 同时支持 `static`，本次没有重新
  构建 static 模式。
- `AMQPExchange::publish()` 返回 `void`，脚本通过队列取回并比较消息体来判断投递；
  没有使用 publisher confirms 或事务。
- 临时节点测试需要 Erlang/OTP 27～29 和 RabbitMQ 安装树；只验证已有节点时设置
  `RABBITMQ_ADDR` 即可，不需要 Erlang。
- RabbitMQ 4.4 默认禁止 non-exclusive transient 队列，别把示例队列标志改成
  `AMQP_AUTODELETE` / 普通 transient 后仍按本脚本的方式测试。
