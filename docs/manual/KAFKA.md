# Kafka 手册

这篇只写 Kafka 服务端产品的安装、Java 运行环境和 KRaft 快速验证。通用的下载、
离线、代理、全局安装、输出和 `scheme` 参数见 [USER.md](USER.md)，不在这里重复。

## 1. 安装

```bash
phprt install kafka@4.4
```

当前只有 4.4 线，对应 4.4.0；安装树是 `.phprt/kafka-4.4.0/`。Kafka 使用 Apache
官方二进制发行包 `kafka_2.13-4.4.0.tgz`，不做源码编译，也不需要 Gradle、Maven、
Scala 等构建工具。安装树保留发行包原样目录：

```text
bin/
config/
libs/
licenses/
site-docs/
LICENSE
NOTICE
```

Kafka 不生成项目入口，直接用安装树里的脚本：

```bash
.phprt/kafka-4.4.0/bin/kafka-topics.sh --version
```

## 2. Java 运行环境

安装本身不需要 Java：recipe 只复制已经解压的官方发行包，`tools` 里只声明 `sh`，
安装校验也只检查文件是否存在和可执行，不调用 `java`。

运行 Kafka 的脚本仍然需要 Java。Kafka 4.4 的服务端、Connect 和命令行工具要求
Java 17+；通过 `JAVA_HOME` 或 `PATH` 里的 `java` 提供。phprt 不下载、不安装、
不托管 JDK/JRE；需要自带的 JDK 时应单独准备或另行接入。

## 3. KRaft 快速验证

Kafka 4.4 使用 KRaft，不需要 ZooKeeper。先复制一份配置到临时目录，不要直接改
安装树里的 `config/`：

```bash
T=.phprt/kafka-4.4.0
RUN=/tmp/kafka-smoke
rm -rf "$RUN"
mkdir -p "$RUN/data"
cp "$T/config/server.properties" "$RUN/server.properties"
sed -i "s|^log.dirs=.*|log.dirs=$RUN/data|" "$RUN/server.properties"

CLUSTER_ID=$("$T/bin/kafka-storage.sh" random-uuid)
"$T/bin/kafka-storage.sh" format --standalone -t "$CLUSTER_ID" -c "$RUN/server.properties"
"$T/bin/kafka-server-start.sh" "$RUN/server.properties" &
```

默认配置使用 9092（broker）和 9093（controller）端口；端口被占用时改临时配置里的
`listeners`、`advertised.listeners` 和 `controller.quorum.bootstrap.servers`。
broker 就绪后，在另一个终端验证建 topic、生产和消费：

```bash
T=.phprt/kafka-4.4.0
"$T/bin/kafka-topics.sh" --bootstrap-server 127.0.0.1:9092 \
  --create --topic smoke-topic --partitions 1 --replication-factor 1
printf 'hello-kafka\n' | "$T/bin/kafka-console-producer.sh" \
  --bootstrap-server 127.0.0.1:9092 --topic smoke-topic
"$T/bin/kafka-console-consumer.sh" --bootstrap-server 127.0.0.1:9092 \
  --topic smoke-topic --from-beginning --max-messages 1
```

最后一条应输出 `hello-kafka`。验证完成后结束启动的 broker 进程并删除 `$RUN`。

phprt 不修改发行包里的配置，不创建 systemd 单元，也不管理 Kafka 数据目录；
持久化路径、监听地址、账号和集群配置都由使用者维护。

## 4. 版本与更新

`source.toml` 指向 Apache 归档发布地址
`https://archive.apache.org/dist/kafka/4.4.0/kafka_2.13-4.4.0.tgz`，并记录
sha256。`phprt catalog update kafka` 查询 Apache 归档目录列表，把 4.4.x 新补丁写回
`source.toml`；`phprt update kafka@4.4` 再按更新后的 catalog 升级安装。升级补丁只替换
发行包，不会改动已有的临时数据目录。
