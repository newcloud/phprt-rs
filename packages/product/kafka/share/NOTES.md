# Kafka 服务端使用与启动测试说明

这里放 Kafka 4.4 安装后的使用参考和本地启动测试脚本，不修改 phprt 的安装树。

## 安装与运行前提

```bash
phprt install kafka@4.4
```

安装树默认是 `.phprt/kafka-4.4.0/`，保留 Apache 官方二进制发行包的目录：

```text
bin/
config/
libs/
licenses/
site-docs/
LICENSE
NOTICE
```

安装阶段只复制发行包，不需要 Java、Gradle、Maven 或 Scala。运行 Kafka 的脚本
需要宿主提供 Java 17+；`JAVA_HOME` 或 `PATH` 里的 `java` 都可以。phprt 不下载
或管理 JDK，也不检查宿主 Java 是否满足运行要求。

Kafka 4.4 使用 KRaft，不需要 ZooKeeper。数据目录、cluster id、监听地址、账号和
集群配置都由使用者维护；phprt 不生成 systemd unit，也不改写安装树里的 `config/`。

## 文件

```text
share/
├── NOTES.md                                   本文件
├── server.single-node.properties.example      单节点 KRaft 临时测试配置模板
└── start-test.sh                              格式化、启动、建 topic、收发测试
```

## 启动测试

```bash
bash start-test.sh
```

脚本默认使用 `KAFKA_TREE=<repo>/.phprt/kafka-4.4.0`，在
`/tmp/opencode/kafka-share-test` 下创建临时数据目录，使用 `19092`（broker）和
`19093`（controller）。也可以用环境变量覆盖：

```bash
KAFKA_TREE=/abs/path/kafka-4.4.0 \
WORK=/tmp/kafka-test \
BROKER_PORT=29092 \
CONTROLLER_PORT=29093 \
TOPIC=kafka-share-smoke \
bash start-test.sh
```

脚本执行顺序：

1. 读取 `server.single-node.properties.example`，渲染临时 `server.properties`；
2. `kafka-storage.sh random-uuid` 生成 cluster id，并用 `--standalone` 格式化临时数据目录；
3. 后台启动 `kafka-server-start.sh`，等待 broker 就绪；
4. 创建单分区 topic；
5. 用 `kafka-console-producer.sh` 发送 `hello-kafka`，用
   `kafka-console-consumer.sh` 从最早 offset 读取一条并断言内容；
6. 退出时停止 broker 并删除临时目录（无论成功或失败）。

成功时最后输出 `KAFKA_SHARE_TEST_OK`。脚本不保存 broker 日志到仓库；失败时会把
最后的日志片段打印到 stderr。

需要手工检查时，可直接使用安装树里的脚本：

```bash
T=.phprt/kafka-4.4.0
"$T/bin/kafka-topics.sh" --version
```

## 实测结果

测试日期：2027-01-01。环境：Kafka 4.4.0 官方二进制发行包，宿主 OpenJDK 25.0.3，
单节点 KRaft，`PLAINTEXT` 监听本机临时端口。运行 `start-test.sh` 输出：

```text
kafka=4.4.0
cluster_id=<本次随机 cluster id>
topic=kafka-share-smoke consumed=hello-kafka
KAFKA_SHARE_TEST_OK
```

安装树里的 `config/server.properties` 未被修改；测试完成后 broker 已停止，临时数据目录已删除。

## 未覆盖与注意事项

- 只测试了单节点 KRaft 和 `PLAINTEXT`；多节点、SASL/TLS、Connect、消费者组和
  生产持久化配置都需要按实际环境另行验证。
- `server.single-node.properties.example` 使用 `log.dirs=@WORK@/data` 和复制因子 1，
  仅用于临时测试，不能直接作为生产配置。
- 官方发行包自带 `site-docs/`，安装树总大小约 135 MB；phprt 不裁剪官方内容。
- 如果 `start-test.sh` 报 broker 启动失败，先看打印出来的 `server.log` 片段或检查
  `java -version`、端口占用和临时目录权限。
