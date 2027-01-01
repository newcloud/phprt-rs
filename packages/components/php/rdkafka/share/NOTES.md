# PHP rdkafka 扩展使用与连接测试说明

`rdkafka` 是 PHP 的 Kafka 客户端扩展，构建时依赖 `librdkafka`。phprt 负责编译并
把扩展装进 PHP 安装树；Kafka 服务端、topic、数据目录和运行期配置由使用者维护。

## 安装与确认

在 PHP 安装时选中 `rdkafka` 组件（当前版本线 `6.0`，补丁 `6.0.5`；依赖
`librdkafka` `2.16`）：

```bash
phprt install php@8.5 --component rdkafka
```

安装后用该 PHP 树确认扩展：

```bash
PHP=.phprt/php-8.5.14/bin/php
"$PHP" -m | grep rdkafka
"$PHP" -r 'echo phpversion("rdkafka"), "\n";'
```

也可以在不使用 phprt 的 PHP 环境里使用，只要该 PHP 已加载 `rdkafka` 扩展
（`extension_loaded("rdkafka")` 为 true）。

Kafka broker 需要 Java 17+；PHP 进程本身只加载 `rdkafka` 扩展，不要求 PHP 进程
设置 Java。phprt 不负责启动 Kafka，也不生成 topic 或客户端配置文件。

## 文件

```text
share/
├── NOTES.md              本文件
├── php-kafka-smoke.php   生产一条消息并从同 topic 读回的 PHP 脚本
└── test.sh               自动启动临时 Kafka（或在已有 broker 上）跑 PHP 测试
```

## 连接测试

最省事的方式是让 `test.sh` 启动临时单节点 KRaft broker。需要指定带 `rdkafka`
扩展的 PHP：

```bash
PHP_BIN=/path/to/php-with-rdkafka bash test.sh
```

`test.sh` 默认使用 `KAFKA_TREE=<repo>/.phprt/kafka-4.4.0`，临时目录
`/tmp/opencode/rdkafka-share-test`，端口 `19192`（broker）和 `19193`（controller）。
可以通过环境变量覆盖：

```bash
PHP_BIN=/path/to/php-with-rdkafka \
KAFKA_TREE=/abs/path/kafka-4.4.0 \
WORK=/tmp/rdkafka-test \
BROKER_PORT=29192 \
CONTROLLER_PORT=29193 \
KAFKA_TOPIC=php-smoke \
bash test.sh
```

如果 Kafka 已经在运行，直接指定 `KAFKA_BOOTSTRAP`，脚本不会启动或停止 broker：

```bash
PHP_BIN=/path/to/php-with-rdkafka \
KAFKA_BOOTSTRAP=127.0.0.1:9092 \
KAFKA_TOPIC=php-smoke \
bash test.sh
```

使用已有 broker 时，topic 需要事先存在或允许自动创建。也可以不经过 `test.sh`，
直接调用 PHP 脚本：

```bash
KAFKA_BOOTSTRAP=127.0.0.1:9092 KAFKA_TOPIC=php-smoke \
  /path/to/php-with-rdkafka share/php-kafka-smoke.php
```

`test.sh` 启动临时 broker 时会复制安装树里的 `config/server.properties` 到临时
目录，改 `log.dirs` 和端口后执行 `kafka-storage.sh format --standalone`；测试结束
后停止 broker 并删除临时目录。成功时最后输出 `RDKAFKA_SHARE_TEST_OK`。

## PHP 脚本做了什么

`php-kafka-smoke.php` 使用 rdkafka 6.x API：

1. 检查 `rdkafka` 扩展已加载；
2. `RdKafka\Conf` 设置 `bootstrap.servers`、`socket.timeout.ms`、`message.timeout.ms`，
   注册 delivery report 回调；
3. `RdKafka\Producer` 创建 topic 对象，调用
   `produce(RD_KAFKA_PARTITION_UA, 0, $payload)`，再用 `flush(10000)` 等投递确认；
4. 用新的随机 consumer group、`auto.offset.reset=earliest`、
   `enable.auto.commit=false` 创建 `RdKafka\KafkaConsumer`；
5. `subscribe([$topicName])` 后循环 `consume(1000)`，过滤超时/分区 EOF，比较
   payload 与刚发送的 JSON 完全一致，成功后关闭 consumer 并输出
   `PHP_KAFKA_SMOKE_OK`。

## 实测结果

测试日期：2027-01-01。环境：PHP 8.5.14（ZTS，已有 full-ext 安装树），rdkafka
6.0.5，librdkafka 2.16.0（运行期与构建期一致），Kafka 4.4.0 单节点 KRaft，宿主
OpenJDK 25.0.3，`PLAINTEXT` 临时端口 `19192` / `19193`。

运行 `PHP_BIN=<full-ext-php> bash test.sh` 输出：

```text
php=8.5.14 ZTS
rdkafka=6.0.5
[produce] bootstrap=127.0.0.1:19192 topic=php-smoke payload={"source":"php",...}
[produce] 已确认投递 offset=0
[consume] group=php-smoke-<pid>-<随机值> 开始订阅
[consume] 收到匹配消息 partition=0 offset=0 payload={"source":"php",...}
PHP_KAFKA_SMOKE_OK
RDKAFKA_SHARE_TEST_OK
```

安装树里的 `config/server.properties` 未被修改；临时 broker 已停止，临时目录已删除。

## 注意事项与未覆盖项

- 当前只实测了 `PLAINTEXT` 单节点 KRaft；TLS/SASL、事务、消费者组重平衡和
  Admin API 没有覆盖。`AdminClient` 类在当前实测的这棵树里不存在，建 topic 使用
  Kafka 安装树里的命令行工具。
- 临时 broker 启动需要宿主 `java` 和完整的 Kafka 安装树；只跑 PHP 脚本连接已有
  broker 时不需要它们。
- 默认 PHP 物理路径可能没有 `rdkafka` 扩展（例如常规 `php@8.5` 树未选中该组件），
  此时用 `PHP_BIN` 指向已经装入扩展的 PHP，或先按上面的命令安装组件。
- Kafka 官方二进制包安装树约 135 MB，包含 `site-docs/`；测试脚本不会修改安装树的
  配置或数据目录。
