# 2027-01-01 18:05 pgsql 产品初步编译

给 phprtv3 新增 `pgsql@18` / `pgsql@19` 产品的最小实现，完成 `pgsql@18` 初步编译和运行烟测。

## 范围

- 新增 `packages/product/pgsql/`（`package.toml`、`source.toml`、`pgsql.star`、`_profile.star`）
- 新增 `bundles/product/pgsql/pgsql@18.toml`、`pgsql@19.toml`
- 阶段 1 只启用 OpenSSL 3.5 + zlib（zlib-ng-compat 2.3），其余能力暂时关闭：
  ICU、LZ4、Zstd、libxml2、libxslt、readline、contrib（`make` / `make install`）

## 遇到的问题与处理

1. **源码下载慢**：`ftp.postgresql.org` 直连下载超时。复用已有
   `/home/z/testphp/downloads/libpq/postgresql-18.7.tar.bz2`，复制到
   `/home/z/testphp/downloads/pgsql/postgresql-18.7.tar.bz2` 后 phprt 走缓存成功。
2. **运行时审计失败**：PostgreSQL 安装的 ELF 不只在 `bin/*`、`lib/*.so*`，
   `lib/pgxs/src/test/...` 下还有回归测试二进制，保留了构建期 opt rpath。
   在 `_profile.star` 的 `runtime.rpath` 里补上对应 glob，并把 `bin/*` 的 rpath
   加上 `$ORIGIN/../lib`，让 `psql` 等工具命中安装树内的 `libpq` 而不是宿主 `/lib64/libpq.so.5`。
3. **rpath 验证**：`postgres`、`psql`、`initdb` 的 `ldd` 均解析到安装树内
   `lib/phprt`（OpenSSL/zlib）和 `lib/`（libpq）。

## 验证结果

```text
$ .phprt/pgsql-18.7/bin/postgres --version
postgres (PostgreSQL) 18.7

$ ldd .phprt/pgsql-18.7/bin/psql
libpq.so.5 => .phprt/pgsql-18.7/bin/../lib/libpq.so.5
libssl.so.3 => .phprt/pgsql-18.7/bin/../lib/phprt/libssl.so.3
libcrypto.so.3 => .phprt/pgsql-18.7/bin/../lib/phprt/libcrypto.so.3
libz.so.1 => .phprt/pgsql-18.7/bin/../lib/phprt/libz.so.1
```

`test.sh` 通过：`initdb`、`pg_ctl start`、`psql` 建表写入读回、`pg_ctl stop`。

## 后续

按 `docs/plan/PGSQL-PRODUCT.md` 继续：打开 ICU / LZ4 / Zstd / libxml2 / libxslt /
libedit 等能力，参考同类工具分析 `world-bin` / `install-world-bin` / contrib /
可重定位做法，并补文档与正式验收。
