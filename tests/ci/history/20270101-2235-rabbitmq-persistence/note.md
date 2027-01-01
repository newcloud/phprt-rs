# 2027-01-01 22:35 RabbitMQ 持久化与 systemd --user share

给 RabbitMQ 4.4 产品 share 补上安装树外的持久运行模板和 durable 队列/消息跨重启验收。

## 新增文件

- `packages/product/rabbitmq/share/rabbitmq.env.example`
- `packages/product/rabbitmq/share/rabbitmq.service.example`
- `packages/product/rabbitmq/share/amqp-persistence.php`
- `packages/product/rabbitmq/share/persistence-test.sh`
- 更新 `packages/product/rabbitmq/share/NOTES.md` 与 `docs/manual/RABBITMQ.md`
- 本测试脚本与记录

## 实现要点

- `rabbitmq.env.example`：systemd EnvironmentFile 模板，把 `HOME`、cookie、配置、日志、
  Mnesia/Khepri 数据、feature flags、pid、插件展开目录和自定义 epmd 端口全部指向安装树外；
  `rabbitmq.service.example` 用 `Type=simple` 前台执行 `rabbitmq-server`，设置
  `LimitNOFILE=65536`、`TimeoutStopSec=60` 和失败重启。
- `persistence-test.sh`：在树外临时目录用同一节点名、同一数据目录启动节点，通过 PHP
  `amqp` 扩展声明 durable 队列并发布 `AMQP_DELIVERY_MODE_PERSISTENT` 消息；停止节点、
  清理本次 epmd 后复用同一数据目录重启，确认队列和消息存在并取回校验，随后删除队列、
  停止节点、清理 epmd 和临时目录并比较安装树清单。
- `amqp-persistence.php` 支持 `publish` / `consume` 两个动作；`AMQPQueue::get()` 空队列
  返回 `null`（不是 `false`），脚本按 `false === null` 判断；`publish` 动作不删除队列，
  只有 `consume` 在读取校验后删除队列。
- `persistence-test.sh` 失败时同时打印 `server.log` 和节点日志，成功输出
  `RABBITMQ_PERSISTENCE_TEST_OK`。

## 验证结果

- podman Fedora 43 容器内安装 Erlang/OTP 29.2.1，RabbitMQ 4.4.2 安装树只读挂载，
  PHP 8.5.14 + `amqp` 2.3.0（仓库 full-ext 树）运行：
  `published=persist-hello-rabbitmq-php-10017`、重启后
  `consumed=persist-hello-rabbitmq-php-10017`、`RABBITMQ_PERSISTENCE_TEST_OK`。
- 宿主 systemd 258 渲染 `rabbitmq.service.example` 和 `rabbitmq.env.example` 后执行
  `systemd-analyze verify` 退出码 0。
- 测试后容器内无残留非僵尸节点/epmd 进程、无待测端口监听，临时目录已删除；RabbitMQ
  安装树清单前后一致。

## 未覆盖项

- 宿主没有 Erlang，systemd --user 模板只做了 `systemd-analyze verify`，没有实际
  `systemctl --user start` 启动验证。
- 未覆盖多节点集群、TLS/SASL、联邦/Shovel、MQTT/STOMP、跨版本升级和性能调优；
  持久化测试只验证单节点 clean shutdown 重启和 classic durable 队列的持久消息。
