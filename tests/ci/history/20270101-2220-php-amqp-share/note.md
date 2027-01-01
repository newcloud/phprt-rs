# 2027-01-01 22:20 PHP amqp 组件 share 与真实 phprt 构建链路

补齐 `packages/components/php/amqp/share/`，并用 phprt 在隔离的临时项目根重新构建
带 `amqp` 的 PHP 8.5.14，与 RabbitMQ 4.4.2 做真实 AMQP 收发。

## 新增文件

- `packages/components/php/amqp/share/NOTES.md`
- `packages/components/php/amqp/share/php-amqp-smoke.php`
- `packages/components/php/amqp/share/test.sh`
- 本测试脚本与记录

## 实现要点

- `php-amqp-smoke.php` 用 PHP `amqp` 2.3 的 `AMQPConnection` / `AMQPChannel` /
  `AMQPQueue` / `AMQPExchange`：声明 durable 队列（避免 RabbitMQ 4.4 禁止的
  transient non-exclusive 队列），经默认交换机发布带随机 nonce 的 JSON，取回并比较
  消息体完全一致后删除队列。`connect()` 和 `publish()` 返回 `void`，不依赖返回值，
  用异常和实际收到的消息判断。
- `test.sh` 默认启动临时 RabbitMQ：检查 `PHP_BIN` 有 `amqp` 扩展、`PATH` 中的
  Erlang/OTP 为 27～29，以隔离 `HOME`/配置/日志/Mnesia/插件展开目录、自定义节点名和
  AMQP/分布/epmd 端口启动，测试停止节点、清理本次 epmd 和临时目录并比较 RabbitMQ
  安装树清单；支持 `RABBITMQ_ADDR=host:port` 连接已有节点，此时不启动/停止节点且不
  需要 Erlang。
- 测试失败时输出最后 80 行 server.log；成功输出 `PHP_AMQP_SHARE_TEST_OK`。

## 真实 phprt 构建与联动验证

在隔离临时项目根 `/tmp/opencode/php-amqp-test-root`（不修改仓库 `.phprt` 的已装
PHP 树）运行：

```text
phprt install php@8.5 --component amqp \
  --root /tmp/opencode/php-amqp-test-root \
  --resources /home/z/testphp/phprtv3 \
  --download-dir /home/z/testphp/downloads \
  --build-dir /tmp/opencode/php-amqp-build \
  --opt-dir /home/z/testphp/phprtv3/.phprt/opt \
  --offline --no-refresh
```

结果：

- 安装成功，PHP 8.5.14（NTS），`amqp 2.3.0`，`rabbitmq-c 0.18.2`。
- `amqp` 按默认 `shared` 模式构建为 `amqp.so` 并产生 `etc/conf.d/20-amqp.ini`；
  `librabbitmq.so.4`、`libssl.so.3`、`libcrypto.so.3`、`libz.so.1` 都来自新 PHP 树的
  `lib/phprt/`（`ldd` 验证），不需要 `LD_LIBRARY_PATH`。
- 新生成的 `myphp-8.5` 可直接加载 `amqp`，`--ri amqp` 显示
  `Version => 2.3.0`、`librabbitmq version => 0.18.2`。
- podman Fedora 43 容器内安装 Erlang/OTP 29.2.1，把新 PHP 树、RabbitMQ 4.4.2 安装树和
  仓库只读挂载进容器运行 `test.sh`：
  - 默认临时 RabbitMQ 路径输出 `PHP_AMQP_SHARE_TEST_OK`，队列
    `php_amqp_share_709_2b67ee18` 取回 JSON 一致；
  - `RABBITMQ_ADDR=127.0.0.1:16839` 连接已有节点也输出 `PHP_AMQP_SHARE_TEST_OK`。
- 测试后容器内没有残留的非僵尸 `beam.smp`/`rabbitmq-server`/`epmd` 进程，没有待测
  端口监听，临时目录已删除；RabbitMQ 安装树清单前后一致。

## 环境与未覆盖项

- 测试用 PHP 构建在宿主完成，RabbitMQ 运行及 PHP 连接在 podman Fedora 43 容器内完成；
  容器和临时构建目录测试后清理。
- 只验证了 shared 模式；static 模式本次未重新构建。
- 未覆盖 TLS/SSL、SASL、ACL/vhost 权限、其他 exchange 类型、consumer 预取/确认、
  publisher confirms 和事务。
