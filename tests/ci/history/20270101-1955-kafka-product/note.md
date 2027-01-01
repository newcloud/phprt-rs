# 2027-01-01 19:55 Kafka 4.4 官方二进制包产品

给 phprtv3 新增 `kafka` 服务端产品（`kafka@4.4`，补丁 `4.4.0`），只安装 Apache
官方二进制发行包，不编译源码。

## 新增文件

- `packages/product/kafka/`（`package.toml`、`source.toml`、`kafka.star`、`_profile.star`）
- `bundles/product/kafka/kafka@4.4.toml`
- `docs/manual/KAFKA.md`，并更新手册索引
- 本测试脚本与记录

## 实现要点

- 下载 `kafka_2.13-4.4.0.tgz`（Apache 归档地址，129 MB），sha256
  `5d46df16e8dbd228fed83c3e6fc4306916cf3d9156184a7fc2462e9ad9711a7d`；已与官方
  `.sha512` 核对一致。
- `build = script(...)` 只执行 `sh -c 'mkdir -p "$prefix"; cp -a . "$prefix"/'`；
  没有 configure / 编译 / 链接，也没有依赖和 feature。
- profile 的 `tools` 只有 `sh`，不声明 Java/JVM 或 Maven/Gradle/Scala；`verify` 只检查
  脚本可执行和 `libs/` 存在，不调用 `java`。Java 仅作为运行阶段的外部环境写在文档里。
- 安装树保留发行包原样布局：`bin/`、`config/`、`libs/`、`licenses/`、`site-docs/`、
  `LICENSE`、`NOTICE`。
- `[product_build.lto] enabled = false`；recipe 不声明 `toolchain`、`env` 和 `runtime`。
- `source.toml` 的 `[upstream]` 从 Apache 归档目录列表取 `4.4.x/` 版本目录，再拼接成
  `kafka_2.13-<版本>.tgz` 地址。

## 验证结果

- `phprt install kafka@4.4` 成功，安装树 `.phprt/kafka-4.4.0/`；构建日志里实际只执行
  一条 `sh -c` 复制命令，没有编译命令。
- `phprt plan kafka@4.4` 不包含 `java` / `mvn` / `gradle` / `scala` 工具。
- 烟测：复制配置到临时目录、改临时端口和 `log.dirs`、`kafka-storage.sh format
  --standalone`、启动单节点 KRaft broker，`kafka-topics.sh` 建 topic、describe，
  `kafka-console-producer.sh` 发送 `hello-kafka`，`kafka-console-consumer.sh` 读到
  `hello-kafka`；安装树里的 `config/server.properties` 前后哈希不变。
- `kafka-topics.sh --version` 输出 `4.4.0`。
- `python3 scripts/check-bundles.py`、`phprt catalog update --dry-run kafka`
  （显示 4.4 无更新）、`cargo test -p phprt-upstream` 通过。

`test.sh` 通过并输出 `kafka 4.4.0 OK`。

## 环境与未处理项

- 运行验证使用宿主 OpenJDK 25.0.3；Kafka 4.4 的服务端和工具要求 Java 17+，phprt
  不提供或管理 JDK。
- `phprt plan` 仍显示框架默认的 gcc 编译器探测和自动注入的 `patchelf` store 工具
  （所有 product-local 产品都有），但本次安装实际复用了已有 patchelf，没有编译任何
  源码；recipe 本身没有 `toolchain` 和编译器工具声明。
- 安装树包含官方 `site-docs/`（总大小约 135 MB）；没有裁剪官方发行包内容。
- 未测试多节点 KRaft、SASL/TLS 和 Connect；这些属于运行配置，不在本次安装封装范围。
