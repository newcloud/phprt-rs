2026-12-19 21:30 优先清单常用扩展验证（APCu / Imagick / Memcached / MongoDB /
AMQP / rdkafka / PCOV / OpenTelemetry）。

本轮变更：
- 新增 `mongodb` 2.6.0（PIE 包 `mongodb/mongodb-extension`，源码包自带 libbson /
  libmongoc；使用树内 OpenSSL / zlib，关闭 SASL / Snappy / Zstd / 客户端字段加密）；
  支持 PHP 8.2～8.6。
- 新增 `opentelemetry` 1.5.0（PIE 包 `open-telemetry/ext-opentelemetry`，PECL 包
  `opentelemetry-1.5.0.tgz`，无外部库依赖）；支持 PHP 8.0～8.6。
- `amqp` 新增 2.3.0 线（PECL `amqp-2.3.0.tgz`），默认线从 2.2 升到 2.3，支持
  PHP 7.4～8.6。
- APCu / Imagick / Memcached / rdkafka / PCOV 已有 recipe，继续沿用当前版本线
  （最新稳定版尚不支持 PHP 8.6，所以仍在 8.5 及以下）。

下载方式：本轮源码用 aria2c 并发下载（GitHub 直连慢时走本机代理），完整包校验
sha256 后写入 source.toml；MongoDB 的 PECL 下载较慢，使用官方 GitHub release
资产并校验 sha256。

统一脚本 `test.sh` 结果（2026-12-19 21:32）：
- PHP 8.5：`apcu`（store/fetch 实测）、`imagick`、`memcached`、`rdkafka`、`pcov`
  全部编译、加载并通过类/函数检查；
- PHP 8.6：`amqp`（`AMQPConnection`）、`mongodb`（`MongoDB\\Driver\\Manager`）、
  `opentelemetry`（`opentelemetry` 扩展）全部编译、加载并通过检查；
- `php_74_package` 回归测试通过（amqp 2.3 已补进 7.4 bundle 默认线）。

没测：各扩展真实连接/服务端功能；8.6 上 APCu / Imagick / Memcached / rdkafka 仍
受上游版本兼容限制；parallel 需要 ZTS，且 phprt 组件级 thread_safety 约束尚未
实现，本轮未接入。
