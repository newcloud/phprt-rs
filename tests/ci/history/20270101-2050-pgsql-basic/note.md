# 2027-01-01 20:50 pgsql 基础能力补齐

在 pgsql@18 最小构建基础上启用基础依赖与 contrib，安装目标切到 `world-bin` /
`install-world-bin`。

## 改动

- `packages/product/pgsql/package.toml` / bundle：增加 `icu` 73.2、`lz4` 1.10、
  `zstd` 1.6、`libxml2` 2.15、`libxslt` 1.1、`editline`（libedit 3.1）、`ncurses` 6.5、
  `libuuid` 1.0 的约束与默认线。
- `packages/product/pgsql/pgsql.star`：
  - `needs` 增加上述依赖；
  - configure 改为 `--with-icu`、`--with-lz4`、`--with-zstd`、`--with-libxml`、
    `--with-libxslt`、`--with-libedit-preferred`、`--with-uuid=e2fs`；
  - `make` 改为 `make world-bin` / `make install-world-bin`（含 src / config / contrib，
    不构建文档）。

## 验证

- `phprt install pgsql@18 --reinstall` 通过。
- `pg_config --configure` 包含上述全部选项。
- `pg_config --pgxs` / `--includedir-server` / `--sharedir` / `--pkglibdir` 可解析。
- `ldd` 确认 `postgres` / `psql` 的 ICU、LZ4、Zstd、libxml2、libedit、ncurses、OpenSSL、
  zlib 都来自安装树 `lib/phprt`，`psql` 的 libpq 来自安装树 `lib/`。
- 烟测通过：`initdb`、`pg_ctl`（预加载 `pg_stat_statements`）、`psql` 创建
  `pgcrypto` / `uuid-ossp` / `hstore` / `pg_trgm` / `pg_stat_statements`，
  并创建 ICU collation。
- `tests/ci/history/20270101-2050-pgsql-basic/test.sh` 通过。
