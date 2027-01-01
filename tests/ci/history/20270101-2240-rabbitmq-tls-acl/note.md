# 2027-01-01 22:40 RabbitMQ TLS 与账号/VHost 权限验收

给 RabbitMQ 4.4 产品 share 补 TLS 和账号/VHost/队列权限自动测试，并给
`amqp-smoke.php` 增加可选 TLS 参数。

## 新增/修改

- `packages/product/rabbitmq/share/tls-acl-test.sh`
- `packages/product/rabbitmq/share/amqp-smoke.php`：支持可选 `AMQP_CA_CERT`、
  `AMQP_CERT`、`AMQP_KEY`、`AMQP_VERIFY`
- `packages/product/rabbitmq/share/NOTES.md`、`docs/manual/RABBITMQ.md` 更新说明与实测
- 本测试脚本与记录

## 实现要点

- `tls-acl-test.sh` 用 `openssl` 生成临时 CA、服务端证书（CN=localhost，
  SAN=DNS:localhost,IP:127.0.0.1）、错误 CA；配置 `listeners.tcp = none`、
  `listeners.ssl.default = 127.0.0.1:16939`、`ssl_options.cacertfile/certfile/keyfile`、
  `ssl_options.verify = verify_peer`、`ssl_options.fail_if_no_peer_cert = false`。
- 启动后用 `rabbitmqctl add_user/add_vhost/set_permissions` 建立临时用户
  `phprt_tls`（密码 `s3cret`）、vhost `/phprt-test`、configure 正则 `^phprt_amqp_`、
  write/read `.*`。
- 正向：`guest` 本机 TLS 收发成功；`phprt_tls` 在 `/phprt-test` 允许队列名收发成功。
- 负向：`phprt_tls` 访问 `/` 被拒绝；使用不匹配前缀的队列名被拒绝；使用错误 CA 被
  拒绝；`TLS_BIND=0.0.0.0` 时使用非回环地址连接并将 `AMQP_VERIFY=0`、`guest` 被拒绝。
- 停止节点、清理自定义端口 epmd 和临时目录，比较 RabbitMQ 安装树清单；成功输出
  `RABBITMQ_TLS_ACL_TEST_OK`。

## 验证结果

podman Fedora 43 + Erlang/OTP 29.2.1 + OpenSSL 3.5.9，RabbitMQ 4.4.2 安装树只读挂载，
PHP 8.5.14 + `amqp` 2.3.0：

```text
tls_guest_localhost: php=8.5.14 amqp=2.3.0 queue=phprt_amqp_tls_guest_1075_23170 received=hello-rabbitmq-php
tls_acl_allowed: php=8.5.14 amqp=2.3.0 queue=phprt_amqp_tls_user_1075_6541 received=hello-rabbitmq-php
acl_denied_vhost=denied
acl_denied_queue=denied
tls_wrong_ca=denied
guest_remote_denied=denied
tls_port=16939 bind=0.0.0.0 user=phprt_tls vhost=/phprt-test
RABBITMQ_TLS_ACL_TEST_OK
```

测试后容器内无残留节点/epmd 进程，无待测端口监听，临时目录已删除，RabbitMQ 安装树
清单前后一致。

## 未覆盖项

- 服务端证书只验证了 PHP `amqp` 的 CA 校验和错误 CA 拒绝；未验证客户端证书（mTLS），
  但 `amqp-smoke.php` 支持 `AMQP_CERT` / `AMQP_KEY` 参数。
- 未覆盖 SASL EXTERNAL、TLS 版本/密码套件调优、management TLS、多节点集群、联邦/Shovel、
  MQTT/STOMP、publisher confirms、跨版本升级和性能调优。
- `guest_remote_denied` 在隔离容器内用非回环地址连接并关闭客户端证书校验验证来源限制，
  未做真实跨主机网络拓扑和防火墙配置测试。
