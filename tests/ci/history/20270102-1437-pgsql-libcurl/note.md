# 2027-01-02 14:37 pgsql libcurl / libpq OAuth feature

新增默认关闭的 `pgsql` 产品 feature `libcurl`：PG 18/19 通过 `--with-libcurl`
启用 libpq OAuth 2.0 Device Authorization 客户端流程，依赖 managed libcurl 8.24。

## 文件

- `packages/product/pgsql/pgsql.star`：`libcurl` feature
  - `needs = ["libcurl"]`
  - `configure = ["--with-libcurl"]`
  - `verify`：`pg_config --configure` 包含 `--with-libcurl`
- `packages/product/pgsql/package.toml`：18 / 19 允许线 `libcurl = ["8.24"]`
- `bundles/product/pgsql/pgsql@18.toml` / `pgsql@19.toml`：
  `[deps] libcurl = "8.24"`、`[dep_sources] libcurl = "managed"`
- `packages/product/pgsql/share/libcurl-oauth-test.sh`：OAuth 模块烟测脚本
- `docs/plan/PGSQL-PRODUCT.md`、`docs/manual/PGSQL.md`：方案和手册

## 验证

### 1. pgsql@18 + libcurl

```bash
phprt install pgsql@18 --feature libcurl --reinstall
TREE=.phprt/pgsql-18.7 PORT=55451 RUN=/tmp/opencode/pgsql-libcurl-18 \
  bash packages/product/pgsql/share/libcurl-oauth-test.sh
```

结果：

- 构建成功；libcurl 8.24 及传递依赖 libidn2 2.3.8 / nghttp2 1.64.0 / libunistring 1.5
  作为 dep 构建并安装
- `pg_config --configure` 含 `--with-libcurl`
- `include/server/pg_config.h`：`USE_LIBCURL 1`、`HAVE_LIBCURL 1`、
  `HAVE_THREADSAFE_CURL_GLOBAL_INIT 1`
- 产物 `lib/libpq-oauth-18.so`、`lib/libpq-oauth.a`
- `ldd lib/libpq-oauth-18.so`：`libcurl.so.4`、`libssl.so.3`、`libnghttp2.so.14`、
  `libidn2.so.0` 均解析到 `.phprt/pgsql-18.7/lib/phprt/`，无 `not found`
- `ldd lib/libpq.so` 不含 `libcurl`（OAuth 模块隔离）
- `lib/pkgconfig/libpq.pc` 的 `Requires.private` 含 `libcurl`
- `psql` 启动临时实例、查询 `oauth_validator_libraries` 与 1000 行表读写通过
- share 脚本输出 `LIBCURL_OK`

### 2. pgsql@19 + libcurl

```bash
phprt install pgsql@19 --feature libcurl --reinstall
TREE=.phprt/pgsql-19.0 PORT=55452 RUN=/tmp/opencode/pgsql-libcurl-19 \
  bash packages/product/pgsql/share/libcurl-oauth-test.sh
```

结果：

- 构建成功；`pg_config.h` 定义 `USE_LIBCURL 1`、`HAVE_LIBCURL 1`
- PG 19 的 OAuth 模块文件名是 `lib/libpq-oauth.so`（不是 PG 18 的
  `libpq-oauth-18.so`）；另有 `lib/libpq-oauth.a`
- 模块的 `libcurl.so.4` 等依赖解析到产品树；`libpq.so` 不直接链接 libcurl
- share 脚本输出 `LIBCURL_OK`

### 3. 默认关闭检查

```bash
phprt install pgsql@18 --feature= --toolchain gcc --reinstall
phprt install pgsql@19 --feature= --toolchain gcc --reinstall
```

结果（18 / 19 一致）：

- `pg_config --configure` 不含 `--with-libcurl`
- `pg_config.h` 中 `USE_LIBCURL` / `HAVE_LIBCURL` 未定义
- 不生成 `lib/libpq-oauth*.so` / `lib/libpq-oauth.a`
- `libpq.so` 不链接 libcurl
- 对默认树运行 `libcurl-oauth-test.sh` 退出码 2，提示先启用 `libcurl` feature

## 说明

- 依赖选择：libcurl 8.24（该线最新），平台默认
  `[dep_options.libcurl]` 启用 `ssl` / `nghttp2` / `zlib` / `libidn2`；
  PG configure 要求 `libcurl >= 7.61.0` 且支持异步 DNS，8.24 满足。
- PG 18/19 configure 在未启用 `--with-python` 时提示
  `*** OAuth support tests require --with-python to run`；当前 pgsql 未启用 Python，
  本次没有运行上游 OAuth 端到端测试（需要 mock OAuth 授权服务器和测试模块）。
- 本次烟测未连接真实 OAuth 授权服务器，只验证构建产物、模块链接隔离、libcurl 树内
  解析和 libpq 基本连接；端到端 OAuth Device Authorization 流程未验证。
- 本次验证只做 gcc 工具链；feature 本身与编译器族无关。
