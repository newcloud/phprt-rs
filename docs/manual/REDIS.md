# Redis 手册

这篇只写 Redis 服务端产品的安装、feature、启动和 TLS。通用的下载、离线、代理、
全局安装、输出和 `scheme` 参数见 [USER.md](USER.md)，不在这里重复。

## 1. 安装

```bash
phprt install redis@7.4
phprt install redis@8.12
```

当前 catalog 的 7.4 线对应 7.4.12，8.12 线对应 8.12.2；安装树分别是
`.phprt/redis-7.4.12/`、`.phprt/redis-8.12.2/`。Redis 不生成项目入口，直接用
安装树里的二进制：

```bash
.phprt/redis-8.12.2/bin/redis-server --version
.phprt/redis-8.12.2/bin/redis-cli --version
```

安装的二进制和符号链接：

| 文件 | 说明 |
| --- | --- |
| `bin/redis-server` | 服务端 |
| `bin/redis-cli` | 命令行客户端 |
| `bin/redis-benchmark` | 基准测试工具 |
| `bin/redis-sentinel` | 指向 `redis-server` 的符号链接 |
| `bin/redis-check-rdb`、`bin/redis-check-aof` | 指向 `redis-server` 的符号链接 |

构建只包含 Redis 核心二进制。8.x 源码包里的 RediSearch / RedisJSON 等模块不构建；
上游的 `redis.conf` 也不安装，启动时用命令行参数或自备配置文件。

## 2. Feature

Product Bundle 默认启用 `tls` 和 `jemalloc`。用 `--feature` 在默认集合上加减：

```bash
phprt install redis@8.12 --feature=-tls        # 不编 TLS，也不引入 openssl 依赖
phprt install redis@8.12 --feature=-jemalloc   # 改用 libc malloc
phprt plan redis@8.12 --feature=-tls --feature=-jemalloc
```

| feature | 默认 | 说明 |
| --- | --- | --- |
| `tls` | 开 | 用 phprt 构建的 OpenSSL 3.5 编入 `redis-server` / `redis-cli` / `redis-benchmark`；关闭时构建参数为 `BUILD_TLS=no`，`openssl` 不进依赖图和安装树 |
| `jemalloc` | 开 | 用 Redis 源码包自带的 jemalloc；关闭时 `MALLOC=libc` |

默认开启 TLS 时，`libssl.so.3`、`libcrypto.so.3` 和它们依赖的 `libz.so.1` 会收到
安装树的 `lib/phprt/`，二进制通过 `$ORIGIN/../lib/phprt` 查找。

构建固定传 `USE_SYSTEMD=no`，避免 Redis 的 Makefile 自动探测宿主 libsystemd 并链接。
其它上游开关（调试、sanitizer、覆盖率、TCMalloc、TLS module 等）保持上游默认，不暴露。

## 3. 启动和验证

本地临时启动：

```bash
RUN=/tmp/redis-smoke
mkdir -p "$RUN"
.phprt/redis-8.12.2/bin/redis-server \
  --port 16379 --bind 127.0.0.1 --save "" --appendonly no --dir "$RUN" &

.phprt/redis-8.12.2/bin/redis-cli -p 16379 ping
.phprt/redis-8.12.2/bin/redis-cli -p 16379 set smoke hello
.phprt/redis-8.12.2/bin/redis-cli -p 16379 get smoke
```

需要持久化时去掉 `--save "" --appendonly no`，或传入自备的配置文件。

## 4. TLS

证书和私钥由使用者准备（需要包含客户端校验用的 CA 证书）。默认 feature 下：

```bash
T=.phprt/redis-8.12.2
$T/bin/redis-server --port 0 --tls-port 16380 --bind 127.0.0.1 \
  --tls-cert-file /path/server.crt \
  --tls-key-file /path/server.key \
  --tls-ca-cert-file /path/server.crt \
  --tls-auth-clients no &

$T/bin/redis-cli --tls --cacert /path/server.crt -h 127.0.0.1 -p 16380 ping
```

需要客户端证书校验时去掉 `--tls-auth-clients no`，给 `redis-cli` 加
`--cert` 和 `--key`。
