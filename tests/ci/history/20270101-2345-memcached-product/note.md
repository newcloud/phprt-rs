# 2027-01-01 23:45 Memcached 服务端产品与 PHP memcached share

新增 Memcached 1.6 服务端产品（`memcached@1.6`，补丁 1.6.47）、`libevent@2.1` 依赖
和产品/PHP 扩展两侧 share。

## 新增/修改

- `packages/dep/libevent/`（`package.toml`、`source.toml`、`libevent.star`）
- `packages/product/memcached/`（`package.toml`、`source.toml`、`memcached.star`、`_profile.star`）
- `bundles/product/memcached/memcached@1.6.toml`
- `packages/product/memcached/share/`（`NOTES.md`、`start-test.sh`、`memcached.service.example`）
- `packages/components/php/memcached/share/`（`NOTES.md`、`php-memcached-smoke.php`、`php-memcached-session.php`、`session-memcached.ini.example`、`test.sh`）
- `docs/manual/MEMCACHED.md`，并更新 `docs/manual/README.md`、`docs/README.md`
- `docs/history/completed/MEMCACHED-PRODUCT.md`（由 `docs/plan/MEMCACHED-PRODUCT.md` 归档并补充落地结果）
- 本测试脚本与记录

## 实现要点

- `libevent 2.1.13-stable`（源码 sha256 `f7e9383b8c0baa81b687e5b5eecc01beefaf1b19b64151d95ed61647fe7a315c`）：
  autoconf 构建，配置 `--disable-openssl --disable-samples --disable-libevent-regress
  --disable-doxygen-doc`，shared/static 变体各声明 `lib/libevent.so` / `lib/libevent.a`。
- `memcached 1.6.47`（源码 sha256 `1a8ecf423b528147f8fb7a1ef36228e09e705ca58f8f8aa2efc09e7d43b5b13e`）：
  autoconf 构建，`needs = ["libevent"]`，配置 `--with-libevent={dep:libevent}` 和
  `--disable-docs`；不启用 TLS/SASL/seccomp/proxy，不新增产品 feature，extstore
  保持上游默认。profile `tools` 为 make/ar/ranlib/pkg-config/sh，verify 用
  `{tree}/bin/memcached -V`。
- 产品 share：`start-test.sh` 在临时端口前台启动 memcached，用 bash `/dev/tcp`
  走文本协议验证 `version` / `set` / `get` / `delete` 和删除后 `get` 返回 `END`；
  `memcached.service.example` 是 systemd --user 前台模板（`-U 0` 关闭 UDP）。
- 扩展 share：`test.sh` 默认启动临时 Memcached（或连接 `MEMCACHED_ADDR`），要求
  `PHP_BIN` 带 memcached 扩展，运行 `Memcached` 类读写和
  `session.save_handler=memcached` 的写入/读回/更新测试；session prefix 和
  `session.save_path=host:port` 写法经实测确认。

## 验证结果

- `phprt plan memcached@1.6` 仅含 `libevent 2.1.13 (shared)` 和
  `memcached 1.6.47`，无 TLS/SASL/seccomp/OpenSSL 依赖；`--static` 可解析为静态
  libevent。
- `phprt install memcached@1.6 --offline --no-refresh` 成功，安装树
  `.phprt/memcached-1.6.47/`；`memcached -V` 输出 `memcached 1.6.47`；`ldd` 中
  `libevent-2.1.so.7` 来自安装树 `lib/phprt/`。
- 产品 `start-test.sh` 输出 `MEMCACHED_SHARE_TEST_OK`；systemd 模板
  `systemd-analyze verify` 退出码 0。
- 在隔离临时根 `phprt install php@8.5 --component memcached --offline --no-refresh`
  成功：PHP 8.5.14 NTS + shared `memcached 3.4.0` + `libmemcached-awesome 1.1.5`
  （`Session support => yes`），`memcached.so` 的 libmemcached* 来自 PHP 树
  `lib/phprt/`；扩展 `test.sh` 输出 `PHP_MEMCACHED_SHARE_TEST_OK`，smoke 和
  session 都通过。
- 同一扩展 `test.sh` 用仓库已有 full-ext 静态 PHP 8.5.14 树也输出
  `PHP_MEMCACHED_SHARE_TEST_OK`。
- `phprt catalog update --dry-run memcached` -> `1.6 无更新 1.6.47`；
  `libevent` -> `2.1 无更新 2.1.13`；`cargo test -p phprt-upstream` 45 个通过；
  `python3 scripts/check-bundles.py` 通过。

## 未覆盖项与清理

- 未覆盖 TLS、SASL、seccomp、proxy、extstore、UDP、二进制协议、多实例客户端哈希、
  igbinary/msgpack、session locking、性能调优；`--static` 只验证方案，未实际构建。
- systemd 模板仅 `systemd-analyze verify`，未实际 `systemctl --user start`。
- 测试用临时 PHP 根、构建目录和缓存下载目录测试后清理；仓库安装树保留。
