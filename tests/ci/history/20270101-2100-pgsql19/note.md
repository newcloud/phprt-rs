# 2027-01-01 21:00 pgsql@19 构建与烟测

`pgsql@19` 与 `pgsql@18` 共用 recipe、profile 和同一套依赖线，完成源码构建与运行烟测。

## 依赖线（兼容优先，其次最新补丁）

- OpenSSL 3.5.10、zlib-ng-compat 2.3.3、ICU 73.2、LZ4 1.10.0、Zstd 1.6.0、
  libxml2 2.15.4、libxslt 1.1.45、ncurses 6.5、libedit 3.1-20240808、libuuid 1.0.3。
- 未直接上未验证的 OpenSSL 4.0 / ICU 77+ 线；当前选的是已验证兼容线及其最新补丁。

## 验证

- 源码包 `postgresql-19.0.tar.bz2` 下载 sha256 与 `source.toml` 一致。
- `phprt install pgsql@19` 通过，安装树 `.phprt/pgsql-19.0`。
- `postgres --version` → `PostgreSQL 19.0`。
- `pg_config --configure` 包含 `--with-icu`、`--with-lz4`、`--with-zstd`、
  `--with-libxml`、`--with-libxslt`、`--with-libedit-preferred`、`--with-uuid=e2fs`。
- `ldd` 确认 ICU / LZ4 / Zstd / libxml2 / OpenSSL / zlib / libedit 来自安装树
  `lib/phprt`，`psql` 的 libpq 来自安装树 `lib/`。
- 烟测通过：`initdb`、`pg_ctl`（预加载 `pg_stat_statements`）、`psql` 创建
  `pgcrypto` / `uuid-ossp` / `hstore` / `pg_trgm` / `pg_stat_statements` 和 ICU collation。
- `tests/ci/history/20270101-2100-pgsql19/test.sh` 通过。
