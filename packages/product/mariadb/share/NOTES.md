# MariaDB 产品包内说明

本目录是 `packages/product/mariadb/` 的使用与验证记录，不会自动复制进安装树。
核心产品当前只构建 server/client，不含 systemd、jemalloc、mariabackup 等 feature。

## 安装和版本

```bash
phprt install mariadb@11.4    # 11.4.14，安装树 .phprt/mariadb-11.4.14
phprt install mariadb@12.3    # 12.3.4，安装树 .phprt/mariadb-12.3.4
```

- 依赖全部为 managed：`fmt` 11（11.2.0）、`openssl` 3.5、`pcre2` 10.49、
  `zlib`（`zlib-ng-compat` 2.3）、`libaio` 0.3、`liburing` 2.15、`libxcrypt` 4.5、
  `libedit` 3.1、`ncurses` 6.5。
- 依赖库复制到安装树 `lib/phprt/`；`bin/*`、`lib/*.so*`、`lib/plugin/*.so*` 通过
  `$ORIGIN` rpath 定位。
- 安装布局 `INSTALL_LAYOUT=STANDALONE`：`bin/`（`mariadbd`、`mariadb` 等）、
  `lib/`、`lib/plugin/`、`share/`、`support-files/`、`scripts/mariadb-install-db`。
- 核心阶段用 `-DINSTALL_MYSQLTESTDIR= -DINSTALL_SQLBENCHDIR=` 不安装 MTR 测试树和
  sql-bench；否则 `mariadb-test/lib/My/SafeProcess/my_safe_process` 会被安装并在审计时
  暴露构建期 opt rpath。

## 依赖接线要点

| 依赖 | 配置方式 | 依据 |
| --- | --- | --- |
| fmt | `-DWITH_LIBFMT=system -DLIBFMT_INCLUDE_DIR={dep:fmt}/include` | `sql/item_strfunc.cc` 以 `FMT_HEADER_ONLY` 只包含 `fmt/args.h`，不链接 `libfmt`；上游 bundled 会在线下载 |
| pcre2 | `-DWITH_PCRE=system` + pkg-config + `-DPCRE2_INCLUDE_DIR` | 11.4/12.3 bundled 版本同为 10.49，和 managed 一致 |
| zlib | `-DWITH_ZLIB=system -DZLIB_ROOT=... -DZLIB_INCLUDE_DIR=... -DZLIB_LIBRARY=...`，并加 `-DWITH_EXTERNAL_ZLIB=ON` | 让 server 和 libmariadb 共用 managed zlib |
| openssl | `-DWITH_SSL={dep:openssl}` | 11.4 用 `<prefix>/include/openssl/ssl.h` 识别前缀 |
| libaio / liburing | `LIBAIO_INCLUDE_DIRS` / `LIBAIO_LIBRARIES`、`URING_INCLUDE_DIRS` / `URING_LIBRARIES` | tpool 两套后端都会编译；运行时 `linux_aio=auto` 先 io_uring 再回退 libaio |
| libxcrypt | `-DLIBCRYPT={dep:libxcrypt}/lib/libcrypt.so`，头文件路径加入 C/CXX flags | `configure.cmake` 的 `MY_SEARCH_LIBS(crypt crypt LIBCRYPT)` 和 `crypt.h` 检查 |
| libedit / ncurses | `-DWITH_READLINE=OFF`，把 `READLINE_*` 指到不存在的占位路径强制走 libedit；设置 `LIBEDIT_*` 和 `CURSES_*` | `WITH_READLINE=OFF` 会先找系统 readline，不占位会命中宿主；ncurses 头文件在 `include/ncurses/`，`curses.h` 探测还要带 `-I{dep:ncurses}/include/ncurses` |

## 核心构建关闭项

- `WITH_WSREP=OFF`、`WITH_EMBEDDED_SERVER=OFF`、`WITH_UNIT_TESTS=OFF`、
  `WITH_MARIABACKUP=NO`、`WITH_SYSTEMD=no`、`WITH_NUMA=OFF`、`WITH_SAFEMALLOC=OFF`、
  `ENABLE_DTRACE=OFF`、`CLIENT_PLUGIN_ZSTD=OFF`。
- 大插件/引擎关闭：ColumnStore、RocksDB、Mroonga、CONNECT、OQGraph、Sphinx、
  Spider、DuckDB、S3、Videx（仅 12.3）。
- 认证/密钥关闭：`PLUGIN_AUTH_PAM`、`PLUGIN_AUTH_PAM_V1`、`PLUGIN_AUTH_GSSAPI`、
  `PLUGIN_CRACKLIB_PASSWORD_CHECK`、`PLUGIN_AWS_KEY_MANAGEMENT`、
  `PLUGIN_HASHICORP_KEY_MANAGEMENT`；libmariadb 侧显式
  `AUTH_GSSAPI_PLUGIN_TYPE=OFF`、`CLIENT_PLUGIN_AUTH_GSSAPI_CLIENT=OFF`，避免
  `auth_gssapi_client.so` 链接宿主 `libgssapi_krb5`；`CLIENT_PLUGIN_CLIENT_ED25519=OFF`。
- 压缩 provider 全部关闭：`PLUGIN_PROVIDER_{LZ4,BZIP2,LZMA,LZO,SNAPPY}=NO`。
- 测试/示例插件关闭：auth_examples、daemon_example、example/debug key management、
  func_test、fulltext、type_test、test_versioning、test_sql_service；
  `CMAKE_DISABLE_FIND_PACKAGE_{CURL,LibXml2,Boost,Judy,GSSAPI,BZip2,LibLZMA,LZ4,LZO,Snappy}=ON`
  防止宿主库被 `find_package` 拾取。
- `libarchive` 不是 mariabackup 的依赖（11.4/12.3 `extra/mariabackup` 不引用它），
  核心关闭 mariabackup 只是范围选择；后续 feature 打开 `WITH_MARIABACKUP=ON` 时不需要
  新增 libarchive。

## 实测记录

- 2027-01-01：11.4.14 核心产品 `phprt install mariadb@11.4 --no-refresh` 成功，写入
  `.phprt/mariadb-11.4/state.json`；`phprt audit mariadb@11.4` 通过。
  `share/smoke-test.sh .phprt/mariadb-11.4.14` 在临时 datadir/端口完成
  `mariadb-install-db`、启动 `mariadbd`、`SELECT VERSION()`（`11.4.14-MariaDB` / `MariaDB Server`）、InnoDB 建库建表插入查询和
  `version_malloc_library=system` 验证。
- 2027-01-01：12.3.4 核心产品 `phprt install mariadb@12.3 --no-refresh` 成功，写入
  `.phprt/mariadb-12.3/state.json`；`phprt audit mariadb@12.3` 通过。
  `share/smoke-test.sh .phprt/mariadb-12.3.4` 同样通过（`12.3.4-MariaDB` /
  `MariaDB Server`、InnoDB 建库建表读写、`version_malloc_library=system`）。
- 两个系列的安装树都只保留核心文件：没有 `mariadb-test/` 和 `sql-bench/`；依赖库在
  `lib/phprt/`，`mariadbd` 和 `lib/libmariadb.so.3` 的 rpath 为安装树内相对路径。
  核心 `SHOW ENGINES` 实测：11.4 为 InnoDB(默认)/MyISAM/Aria/SEQUENCE/ARCHIVE/
  BLACKHOLE/FEDERATED；12.3 为 InnoDB(默认)/MyISAM/Aria/SEQUENCE，ARCHIVE/
  BLACKHOLE/FEDERATEDX 以 `.so` 模块安装在 `lib/plugin/` 但默认未加载（12.3 的
  `plugin.cmake` 对 FEATURE_SET 设置的静态默认处理与 11.4 不同，本次不额外改上游
  默认）。
