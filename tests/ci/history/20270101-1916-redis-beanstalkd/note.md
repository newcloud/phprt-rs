# 2027-01-01 19:16 Redis / Beanstalkd 产品

给 phprtv3 新增 `redis`（7.4 / 8.12）和 `beanstalkd`（1.13）服务端产品，完成编译、
默认 feature 构建和运行烟测。

## 新增文件

- `packages/product/redis/`（`package.toml`、`source.toml`、`redis.star`、`_profile.star`）
- `packages/product/beanstalkd/`（`package.toml`、`source.toml`、`beanstalkd.star`、`_profile.star`）
- `bundles/product/redis/redis@7.4.toml`、`redis@8.12.toml`
- `bundles/product/beanstalkd/beanstalkd@1.13.toml`
- `docs/manual/REDIS.md`、`docs/manual/BEANSTALKD.md`，并更新手册索引

## 实现要点

- Redis 用 `script` 构建：只编核心 `redis-server` / `redis-cli` / `redis-benchmark`，
  手工安装并建 sentinel / check 符号链接；8.x 源码包的模块不编。固定
  `USE_SYSTEMD=no`。
  - feature `tls`（默认开）：`needs = ["openssl"]`，传 `tls {dep:openssl}`，
    关闭时传 `no-tls`；`openssl` 3.5 仅在开启时进依赖图。
  - feature `jemalloc`（默认开）：关闭时传 `libc`。
  - 运行时 `lib_dir = "lib/phprt"`，默认构建复制 OpenSSL 和 zlib 到安装树，
    `redis-server` / `redis-cli` rpath 指向 `$ORIGIN/../lib/phprt`。
- Beanstalkd 纯 Makefile 构建，`USE_SYSTEMD=no`；手动指定 binlog 目录后可持久化重启。

## 遇到的问题与处理

1. **Beanstalkd 1.13 在 GCC 15 下编译失败**：上游 Makefile 无条件加
   `-Wall -Werror -Wformat=2`，`tube.c:15` 的 `strncpy` 触发
   `-Wstringop-truncation`，`main.c:75` 的旧式声明 `handle_sigterm_pid1()` 触发
   `-Wincompatible-pointer-types`（GCC 14 起默认 error）。recipe 通过 `CC` 追加
   `-Wno-error=incompatible-pointer-types -Wno-error=stringop-truncation` 把这两类告警
   降回警告；`-Werror` 和其余告警仍保留。
2. **Redis source.toml 的 upstream 引用**：给 `7.4` / `8.12` 线补了
   `upstream = "redis74"` / `"redis812"`，否则 `cargo test -p phprt-upstream` 会报
   该线没有 upstream。
3. **修复既有 pgsql 的 upstream 引用**：`packages/product/pgsql/source.toml` 定义了
   `[upstreams.pg18]` / `[upstreams.pg19]` 但版本线没有写 `upstream = ...`，导致
   `cargo test -p phprt-upstream` 失败。补上两行引用后测试通过；这是本次任务之外的
   既有问题，改动仅两行。
4. **TLS 烟测证书**：宿主没有 `openssl` 命令行程序（OpenSSL dep 构建带 `no-apps`），
   测试改用宿主 `certtool` 生成自签证书，`redis-cli --tls` 完成握手和读写。

## 验证结果

- `phprt install beanstalkd@1.13`、`redis@7.4`、`redis@8.12` 均成功；
  `redis-server --version` 分别显示 7.4.12 / 8.12.2 和 `malloc=jemalloc`。
- Redis 默认构建：`ldd` 显示 `libssl.so.3` / `libcrypto.so.3` 解析到安装树
  `lib/phprt/`；明文和 TLS 两种模式均完成 `PING` / `SET` / `GET`。
- Redis 关闭 feature 构建验证：在 `/tmp/opencode/redis-mini` 用 `redis@7.4
  --feature=-tls --feature=-jemalloc` 实际构建并启动，`redis-server --version` 显示
  `malloc=libc`，`ldd` 无 `libssl` / `libcrypto`，`redis-cli --help` 无 `--tls`，
  明文 `PING` / `SET` / `GET` 通过。
- Beanstalkd：启动、`put` / `reserve-with-timeout` / `delete` 协议交互、带 binlog
  重启均通过；`ldd` 只依赖 libc。
- `python3 scripts/check-bundles.py`、`phprt audit redis@8.12`、
  `phprt audit beanstalkd@1.13`、`cargo test -p phprt-upstream` 均通过。

`test.sh` 通过并输出 `SMOKE_OK`。

## 未测 / 限制

- 未编译 Redis 8.x 源码包里的 RediSearch / RedisJSON 等模块，也不在本次范围。
- RabbitMQ（缺 Erlang/OTP 工具链）和 Kafka（缺 JVM 工具链）未纳入；NATS / NSQ
  是 Go 服务端且源码包不 vendor 依赖，未纳入。
- Beanstalkd 1.13 的两处 GCC 15 告警只是降级为警告，上游未修复；编译日志仍会打印
  这些警告，不影响产物。
