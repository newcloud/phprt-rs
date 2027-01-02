# MariaDB 产品包内说明

本目录是 `packages/product/mariadb/` 的使用与验证记录，不会自动复制进安装树。
当前已实现核心产品（默认安装）以及默认关闭的 `systemd`、`jemalloc`、
`mariabackup`、四个压缩 provider feature（`provider-lz4`、`provider-bzip2`、
`provider-lzma`、`provider-snappy`）、客户端 zstd 压缩插件 `client-zstd`、RocksDB
存储引擎 `rocksdb`、CONNECT 存储引擎 `connect`、Spider 存储引擎 `spider` 和 Mroonga
全文检索存储引擎 `mroonga`；其他可选插件尚未作为 feature 接入。

## 安装和版本

```bash
phprt install mariadb@11.4    # 11.4.14，安装树 .phprt/mariadb-11.4.14
phprt install mariadb@12.3    # 12.3.4，安装树 .phprt/mariadb-12.3.4
```

- 依赖全部为 managed：`fmt` 11（11.2.0）、`openssl` 3.5、`pcre2` 10.49、
  `zlib`（`zlib-ng-compat` 2.3）、`libaio` 0.3、`liburing` 2.15、`libxcrypt` 4.5、
  `libedit` 3.1、`ncurses` 6.5；启用压缩 provider feature 时另有
  `lz4` 1.10、`bzip2` 1.0、`xz` 5.8、`snappy` 1.3；启用 `client-zstd` 或 `rocksdb`
  时另有 `zstd` 1.6（1.6.0），`rocksdb` 还复用这四个库和核心 zlib；启用 `connect`
  时另有 `libxml2` 2.15（2.15.4）并复用核心 zlib；`spider` 和 `mroonga` 不新增依赖库
  （Mroonga 使用源码内置 Groonga）。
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
| lz4 | `-DPLUGIN_PROVIDER_LZ4=DYNAMIC` + `-DLZ4_INCLUDE_DIRS={dep:lz4}/include -DLZ4_LIBRARIES={dep:lz4}/lib/liblz4.so` | managed lz4 1.10.0；插件 `provider_lz4.so` |
| bzip2 | `-DPLUGIN_PROVIDER_BZIP2=DYNAMIC` + `-DBZIP2_INCLUDE_DIR={dep:bzip2}/include -DBZIP2_LIBRARIES={dep:bzip2}/lib/libbz2.so` | managed bzip2 1.0.8；插件 `provider_bzip2.so` |
| xz（liblzma） | `-DPLUGIN_PROVIDER_LZMA=DYNAMIC` + `-DLIBLZMA_INCLUDE_DIR={dep:xz}/include -DLIBLZMA_LIBRARY={dep:xz}/lib/liblzma.so` | managed xz 5.8.5；插件 `provider_lzma.so` |
| snappy | `-DPLUGIN_PROVIDER_SNAPPY=DYNAMIC` + `-DSNAPPY_INCLUDE_DIRS={dep:snappy}/include -DSNAPPY_LIBRARIES={dep:snappy}/lib/libsnappy.so` | managed snappy 1.3.1；插件 `provider_snappy.so` |
| zstd（客户端压缩） | `-DCLIENT_PLUGIN_ZSTD=DYNAMIC` + `-DZSTD_INCLUDE_DIRS={dep:zstd}/include -DZSTD_LIBRARIES={dep:zstd}/lib/libzstd.so` | `libmariadb/cmake/FindZStd.cmake`；managed zstd 1.6.0；插件 `zstd.so` |
| rocksdb（存储引擎） | `-DPLUGIN_ROCKSDB=DYNAMIC -DWITH_ROCKSDB_{LZ4,BZip2,Snappy,ZSTD}=ON` + 四组 `LZ4_*` / `BZIP2_*` / `SNAPPY_*` / `ZSTD_*` 查找变量 | `storage/rocksdb/build_rocksdb.cmake` 的 `check_lib()`；`MYSQL_ADD_PLUGIN` 输出 `ha_rocksdb.so` |
| connect（存储引擎） | `-DPLUGIN_CONNECT=DYNAMIC -DCMAKE_DISABLE_FIND_PACKAGE_LibXml2=OFF -DCONNECT_WITH_LIBXML2=ON -DCONNECT_WITH_{ODBC,MONGO,JDBC}=OFF` + `-DLIBXML2_INCLUDE_DIR={dep:libxml2}/include/libxml2 -DLIBXML2_LIBRARY={dep:libxml2}/lib/libxml2.so` | 标准 `FindLibXml2`；managed libxml2 2.15.4；`MYSQL_ADD_PLUGIN` 输出 `ha_connect.so` |
| spider（存储引擎） | `-DPLUGIN_SPIDER=DYNAMIC`（无 needs；要求 `PLUGIN_PARTITION` 非 NO） | `storage/spider/CMakeLists.txt` 只有 `MYSQL_ADD_PLUGIN(spider ... STORAGE_ENGINE MODULE_ONLY)`；输出 `ha_spider.so` |
| mroonga（全文检索存储引擎） | `-DPLUGIN_MROONGA=DYNAMIC` + `GRN_WITH_{ZLIB,LZ4,MECAB,KYTEA,LIBSTEMMER,ZEROMQ,LIBEVENT,MESSAGE_PACK}=no`、`GRN_WITH_MRUBY=OFF` | 源码内置 Groonga（`vendor/groonga`，`GRN_EMBED=ON`）；关闭宿主可选库探测；输出 `ha_mroonga.so` |
| providers 包装头 | `CMAKE_C_FLAGS` / `CMAKE_CXX_FLAGS` 加 `-iquote{build}/include/providers` | phprt wrapper 把依赖 `-I` 放在最前，会覆盖 `include/providers/{lz4.h,bzlib.h,lzma.h,snappy-c.h}`；`-iquote` 让服务端的带引号 include 优先命中包装头，插件用尖括号取真实依赖头 |

## 核心构建关闭项

- `WITH_WSREP=OFF`、`WITH_EMBEDDED_SERVER=OFF`、`WITH_UNIT_TESTS=OFF`、
  `WITH_MARIABACKUP=NO`、`WITH_SYSTEMD=no`、`WITH_NUMA=OFF`、`WITH_SAFEMALLOC=OFF`、
  `ENABLE_DTRACE=OFF`。
- `CLIENT_PLUGIN_ZSTD=OFF`：未启用 `client-zstd` feature 时由 feature `disable` 写入。
- 大插件/引擎关闭：ColumnStore、OQGraph、Sphinx、DuckDB、S3、Videx（仅 12.3）。
- Spider 未启用 feature 时：`PLUGIN_SPIDER=NO`。
- Mroonga 未启用 feature 时：`PLUGIN_MROONGA=NO`。
- CONNECT 未启用 feature 时：`PLUGIN_CONNECT=NO`、`CONNECT_WITH_{LIBXML2,ODBC,MONGO,JDBC}=OFF`。
- RocksDB 未启用 feature 时：`PLUGIN_ROCKSDB=NO`、`WITH_ROCKSDB_{LZ4,BZip2,Snappy,ZSTD}=OFF`。
- 认证/密钥关闭：`PLUGIN_AUTH_PAM`、`PLUGIN_AUTH_PAM_V1`、`PLUGIN_AUTH_GSSAPI`、
  `PLUGIN_CRACKLIB_PASSWORD_CHECK`、`PLUGIN_AWS_KEY_MANAGEMENT`、
  `PLUGIN_HASHICORP_KEY_MANAGEMENT`；libmariadb 侧显式
  `AUTH_GSSAPI_PLUGIN_TYPE=OFF`、`CLIENT_PLUGIN_AUTH_GSSAPI_CLIENT=OFF`，避免
  `auth_gssapi_client.so` 链接宿主 `libgssapi_krb5`；`CLIENT_PLUGIN_CLIENT_ED25519=OFF`。
- LZO 始终关闭：`PLUGIN_PROVIDER_LZO=NO` 且 `CMAKE_DISABLE_FIND_PACKAGE_LZO=ON`。
- `LZ4` / `BZIP2` / `LZMA` / `SNAPPY` provider 未启用对应 feature 时在 feature
  `disable` 里写 `PLUGIN_PROVIDER_*=NO`，不生成插件目标；`provider-lzma` 另外写
  `CMAKE_DISABLE_FIND_PACKAGE_LibLZMA=ON`。LZ4/BZip2/Snappy 不设置
  `CMAKE_DISABLE_FIND_PACKAGE_*`，因为 `rocksdb` feature 也要用 `FIND_PACKAGE` 查找它们。
- 测试/示例插件关闭：auth_examples、daemon_example、example/debug key management、
  func_test、fulltext、type_test、test_versioning、test_sql_service；
  `CMAKE_DISABLE_FIND_PACKAGE_{CURL,Boost,Judy,GSSAPI,LZO}=ON`（LibLZMA 由未选中
  的 `provider-lzma` 关闭；LibXml2 只在 CONNECT 子目录里查找，CONNECT 关闭时该子目录
  直接返回）防止宿主库被 `find_package` 拾取。
- `libarchive` 不是 mariabackup 的依赖（11.4/12.3 `extra/mariabackup` 不引用它），
  核心关闭 mariabackup 只是范围选择；后续 feature 打开 `WITH_MARIABACKUP=ON` 时不需要
  新增 libarchive。

## systemd feature

`systemd` 是默认关闭的产品 feature：

```bash
phprt install mariadb@11.4 --feature systemd
phprt install mariadb@12.3 --feature systemd
```

- 依赖检查：`packages/tools/pkg-config/pkg-config.star` 的 `feature_checks.libsystemd`
  运行 `pkg-config --exists libsystemd`；缺包时提示 Fedora/RHEL `systemd-devel`，
  Debian/Ubuntu `libsystemd-dev`（`packages/images.toml` 的
  `"pkg-config:libsystemd"` 映射）。MariaDB 的 `cmake/systemd.cmake` 用的是
  `libsystemd.pc`（不是 GreatSQL 的 `systemd.pc`），并检查
  `systemd/sd-daemon.h`、`sd_listen_fds`、`sd_notify`、`sd_notifyf`。
- 配置：feature 选中时追加 `-DWITH_SYSTEMD=yes`；未选中时 `disable` 追加
  `-DWITH_SYSTEMD=no`，不会自动探测宿主库。`mariadbd` 因此动态链接
  `libsystemd.so.0`，并在 `NOTIFY_SOCKET` 存在时发送 `READY=1` / `STOPPING=1`。
- STANDALONE 安装产物（不写宿主 `/usr/lib/systemd/system`，因为
  `INSTALL_SYSTEMD_UNITDIR` 未定义）：
  - `support-files/systemd/mariadb.service`
  - `support-files/systemd/mariadb@.service`
  - `support-files/systemd/mariadb@.socket`
  - `support-files/systemd/mariadb-extra@.socket`
  - `support-files/systemd/mysql.service`、`mysqld.service`（指向 `mariadb.service`
    的符号链接）
  - `bin/mariadb-service-convert`
- unit 内容基于 STANDALONE 编译期路径：`User=mysql` / `Group=mysql` /
  `Type=notify`，`ReadWritePaths=-<tree>/data`；`INSTALL_RUNDIR` 回退到 socket 目录
  `/tmp`，所以 `EnvironmentFile=-/tmp/mariadb-wsrep-new-cluster`（文件不存在时忽略）；
  默认 socket `/tmp/mysql.sock`；因为 liburing 可用，unit 带 `LimitMEMLOCK=524288`。
  正式使用前要按实际 datadir/socket 写 drop-in 或把 unit 复制/链接到 systemd unit
  目录并 `systemctl daemon-reload`。11.4 的 `mariadb.service` ExecStart 通过
  `/bin/sh` 包一层可选的 `galera_recovery` 调用；12.3 直接 `ExecStart=<tree>/bin/mariadbd`；
  两者的 `mariadb@.service` 都把 `scripts/mariadb-install-db` 作为 `ExecStartPre`。
- 独立验证脚本 `share/systemd-test.sh <tree>`：
  - `systemd-analyze verify --man=no` 检查 `mariadb.service` 和 `mariadb@.service`；
    `--man=no` 是因为 `Documentation=man:mariadbd(8)` 在宿主 `MANPATH` 找不到页面，
    把 `<tree>/man` 加入 `MANPATH` 时普通 verify 也通过。
  - 绑定临时 Unix datagram socket 作为 `NOTIFY_SOCKET`，启动 `mariadbd` 并断言收到
    `READY=1` 和 `STOPPING=1`，同时查询 `SELECT VERSION()`。
- 实测结果：
  - 11.4.14：独立临时项目根 `phprt ... install mariadb@11.4 --feature systemd` 安装
    通过；`systemd-analyze verify --man=no` 通过；sd_notify 收到
    `READY=1`/`STATUS=Taking your SQL requests now...` 与 `STOPPING=1`；核心 SQL 烟测
    仍通过。
  - 12.3.4：独立临时项目根 `phprt ... install mariadb@12.3 --feature systemd` 安装
    通过；`systemd-analyze verify --man=no`、`READY=1`/`STOPPING=1` sd_notify 和核心
    SQL 烟测均通过，`mariadbd` 同样链接 `libsystemd.so.0`。

## jemalloc feature

`jemalloc` 是默认关闭的产品 feature：

```bash
phprt install mariadb@11.4 --feature jemalloc
phprt install mariadb@12.3 --feature jemalloc
```

- 依赖：`packages/dep/jemalloc` 已构建 5.4 线（5.4.0，基础 shared 库，未启用 prof）；
  `package.toml` 的 `[deps."11.4"]`/`[deps."12.3"]` 和两个 Bundle 的 `[deps]` 写
  `jemalloc = "5.4"` / `managed`。feature `jemalloc` 只声明 `needs = ["jemalloc"]`，
  phprt 把它加入依赖闭包并复制 10 个共享库到 `lib/phprt/`，安装树得到
  `lib/phprt/libjemalloc.so -> libjemalloc.so.2`。
- MariaDB 11.4/12.3 的 `WITH_JEMALLOC` 是死代码（`CHECK_JEMALLOC` 无调用点，
  `MALLOC_LIBRARY` 固定为 `system`），所以 feature 不做编译期链接：
  `readelf -d bin/mariadbd` 没有 jemalloc `DT_NEEDED`。启动时必须设置
  `LD_PRELOAD="$TREE/lib/phprt/libjemalloc.so"`；`version_malloc_library` 由
  `mysys/guess_malloc_library.c` 通过 dlsym `mallctl` 探测得到
  `jemalloc 5.4.0-0-g7a34f18502e7b222724097cdcd499b437d189acc`。
- 独立验证脚本 `share/jemalloc-runtime-test.sh <tree>`：
  - 检查 `mariadbd` 没有链接 jemalloc、`lib/phprt/libjemalloc.so` 存在；
  - 以 `LD_PRELOAD` 初始化临时 datadir 并启动 `mariadbd`；
  - 检查 `/proc/<pid>/maps` 有 4 段 `libjemalloc.so.2` 映射；
  - 检查 `SELECT @@version_malloc_library` 以 `jemalloc 5.4.0` 开头；
  - 执行 InnoDB 建库建表插入查询。
- 若同时启用 `systemd` feature，可用 drop-in
  `share/mariadb.service.d-jemalloc.conf.example` 设置
  `Environment=LD_PRELOAD=@TREE@/lib/phprt/libjemalloc.so`；unit 默认 `User=mysql`，
  要保证 `mysql` 用户能读取安装树里的库。本次未用 `systemd-run --user` 真正拉起
  transient service，只验证了 systemd unit 语法/sd_notify 以及独立进程的 LD_PRELOAD。
- 实测结果：
  - 11.4.14：独立临时项目根 `install mariadb@11.4 --feature jemalloc` 成功；
    `jemalloc-runtime-test.sh` 通过（maps=4，`version_malloc_library=jemalloc 5.4.0-0-g7a34f...`，
    InnoDB SQL 正常）；不预加载时 `smoke-test.sh` 仍得到 `version_malloc_library=system`。
  - 12.3.4：独立临时项目根 `install mariadb@12.3 --feature jemalloc` 成功；
    `jemalloc-runtime-test.sh` 同样通过（maps=4，`version_malloc_library` 以
    `jemalloc 5.4.0` 开头，InnoDB SQL 正常），不预加载时 `smoke-test.sh` 仍为
    `version_malloc_library=system`。

## mariabackup feature

`mariabackup` 是默认关闭的产品 feature：

```bash
phprt install mariadb@11.4 --feature mariabackup
phprt install mariadb@12.3 --feature mariabackup
```

- 依赖：无新增依赖或 Bundle 改动；11.4/12.3 的 `extra/mariabackup` 不引用
  libarchive，`HAVE_SYSTEM_REGEX` 由 glibc 的 `regcomp` 满足。
- 配置：核心默认写 `-DWITH_MARIABACKUP=NO`；feature 选中时写
  `-DWITH_MARIABACKUP=ON`。产物为 `bin/mariadb-backup` 和 `bin/mbstream`，默认核心
  安装树不含这两个文件。
- 用法：`mariadb-backup --no-defaults --backup --target-dir=... --datadir=... --socket=...
  --user=root`，随后 `--prepare --target-dir=...`；停服后
  `--copy-back --target-dir=... --datadir=<空目录>`。流式备份用
  `--backup --stream=mbstream > backup.mbstream`，配合 `mbstream -x -C <目录>` 和
  `--prepare`。
- 独立验证脚本 `share/mariabackup-test.sh <tree>`：
  1. 检查 `bin/mariadb-backup`、`bin/mbstream` 可执行并打印版本；
  2. 启动临时 `mariadbd`，建 InnoDB 表写入两行；
  3. 在线 `--backup`、`--prepare`；
  4. 再做 `--stream=mbstream` 备份，`mbstream -x` 解包后 `--prepare`；
  5. 备份后写入第三行，停服，`--copy-back` 到新空 datadir，启动恢复后的服务并断言
     数据只包含备份时的两行。
- 实测结果：
  - 11.4.14：独立临时项目根 `install mariadb@11.4 --feature mariabackup` 成功；
    `mariabackup-test.sh` 通过（完整备份/恢复得到 `1:before-backup,2:row2`，mbstream
    流式备份/解包/准备通过）。
  - 12.3.4：独立临时项目根 `install mariadb@12.3 --feature mariabackup` 成功；
    `mariabackup-test.sh` 同样通过（完整备份/恢复得到 `1:before-backup,2:row2`，
    mbstream 流式备份/解包/准备通过），`smoke-test.sh` 核心 SQL 验证正常。

## 压缩 provider feature

四个压缩 provider 是独立的默认关闭 feature：

```bash
phprt install mariadb@11.4 --feature provider-lz4,provider-bzip2,provider-lzma,provider-snappy
phprt install mariadb@12.3 --feature provider-lz4,provider-bzip2,provider-lzma,provider-snappy
```

- 依赖：`lz4` 1.10（1.10.0）、`bzip2` 1.0（1.0.8）、`xz` 5.8（5.8.5）、`snappy` 1.3
  （1.3.1）已用 `phprt install --type=runtime-lib` 逐个验收（0 违规），并加入
  `package.toml` 两系列和两个 Bundle 的 `[deps]` / `[dep_sources]`（`managed`）。
- 配置：四个 feature 分别声明 `needs` 为 `lz4` / `bzip2` / `xz` / `snappy`，启用时写
  `PLUGIN_PROVIDER_*=DYNAMIC` 和上面的显式查找变量；未选中时 `disable` 写
  `PLUGIN_PROVIDER_*=NO`（`provider-lzma` 另写 `CMAKE_DISABLE_FIND_PACKAGE_LibLZMA=ON`）。
  `PLUGIN_PROVIDER_LZO` 始终 `NO`。
- 产物：`lib/plugin/provider_{lz4,bzip2,lzma,snappy}.so`；每个插件只 `DT_NEEDED`
  它自己的压缩库（`liblz4.so.1`、`libbz2.so.1.0`、`liblzma.so.5`、`libsnappy.so.1`），
  库在 `lib/phprt/`，插件 rpath 为 `$ORIGIN:$ORIGIN/..:$ORIGIN/../phprt`；`mariadbd`
  本身不链接这四个库。安装树不含 `provider_*.cnf`，启动后需要手工
  `INSTALL PLUGIN provider_lz4 SONAME 'provider_lz4.so'`（其余三个同理）。
- 用法：加载插件后 `INFORMATION_SCHEMA.PLUGINS` 状态为 `ACTIVE`，
  `SHOW GLOBAL STATUS LIKE 'Innodb_have_*'` 为 `ON`；设置
  `SET GLOBAL innodb_compression_algorithm='lz4'`（或 `bzip2` / `lzma` / `snappy`），
  再创建 `PAGE_COMPRESSED=1` 的 InnoDB 表即可使用对应压缩算法。
- 独立验证脚本 `share/compression-providers-test.sh <tree>`：检查四个插件文件存在，
  启动临时 `mariadbd`，逐个 `INSTALL PLUGIN`、核对 `ACTIVE` 和 `Innodb_have_* = ON`、
  切换 `innodb_compression_algorithm`，创建 `PAGE_COMPRESSED=1` 表写入两行并核对查询
  结果，最后复位算法。
- 实测结果：
  - 11.4.14：独立临时项目根 `install mariadb@11.4 --feature provider-lz4,provider-bzip2,provider-lzma,provider-snappy`
    和 `audit` 通过；`compression-providers-test.sh` 四个 provider 全部通过，核心
    `smoke-test.sh` 通过。
  - 12.3.4：独立临时项目根 `install mariadb@12.3 --feature provider-lz4,provider-bzip2,provider-lzma,provider-snappy`
    和 `audit` 通过；`compression-providers-test.sh` 四个 provider 全部通过，核心
    `smoke-test.sh` 通过。
- 边界：LZO 没有 managed 依赖，未提供 `provider-lzo`，保持关闭；未启用 feature 时
  provider 插件不安装，默认 plan 仍关闭四个 `PLUGIN_PROVIDER_*`（`provider-lzma` 还
  禁止探测宿主 LibLZMA）。

## client-zstd feature

`client-zstd` 是默认关闭的产品 feature：

```bash
phprt install mariadb@11.4 --feature client-zstd
phprt install mariadb@12.3 --feature client-zstd
```

- 依赖：`packages/dep/zstd` 已有 1.6 线（1.6.0），已用
  `phprt install --type=runtime-lib zstd@1.6` 验证 shared 产物（0 违规）；`package.toml`
  两系列和两个 Bundle 加 `zstd = ["1.6"]` / `managed`。
- 配置：启用时写 `CLIENT_PLUGIN_ZSTD=DYNAMIC`、`ZSTD_INCLUDE_DIRS={dep:zstd}/include`、
  `ZSTD_LIBRARIES={dep:zstd}/lib/libzstd.so`；未选中时写 `CLIENT_PLUGIN_ZSTD=OFF`。
- 产物：`lib/plugin/zstd.so`，只 `DT_NEEDED` `libzstd.so.1`，解析到安装树
  `lib/phprt/`（rpath `$ORIGIN:$ORIGIN/..:$ORIGIN/../phprt`）；`mariadbd` 和
  `lib/libmariadb.so.3` 本身不链接 libzstd。
- 用法/边界：libmariadb 在服务器宣告 `CLIENT_ZSTD_COMPRESSION` 能力时自动加载 `zstd`
  插件（连接 MySQL 8 等支持 zstd 压缩协议的服务器）；MariaDB 11.4/12.3 服务端本身不
  宣告该能力，连接 MariaDB 服务端时仍用 zlib 压缩。应用也可通过 libmariadb 的
  `mysql_client_find_plugin(..., "zstd", MARIADB_CLIENT_COMPRESSION_PLUGIN)` 直接加载。
- 独立验证脚本 `share/client-zstd-test.sh <tree>`：
  1. 检查 `lib/plugin/zstd.so` 存在、`DT_NEEDED` 含 `libzstd.so.1`，且 `ldd` 解析到
     安装树 `lib/phprt/`；
  2. 检查 `bin/mariadbd` 与 `lib/libmariadb.so.3` 没有 `libzstd` 的 `DT_NEEDED`；
  3. 用安装树头文件和 `libmariadb` 编译小程序（安装树不含私有头 `ma_compress.h`，
     测试脚本按源码结构补最小声明到临时目录），通过 `MYSQL_PLUGIN_DIR` 指向
     `<tree>/lib/plugin` 加载插件，初始化上下文，对 8192 字节重复数据做
     compress / decompress 往返并校验压缩后更小、内容一致。
- 实测结果：
  - 11.4.14 / 12.3.4：独立临时项目根 `install mariadb@... --feature client-zstd` 和
    `audit` 通过；`client-zstd-test.sh` 均通过（`zstd plugin loaded: name=zstd
    version=0.1.0 compress=8192->25`）；核心 `smoke-test.sh` 通过。
- 未验证：具体 MySQL 8 服务端的 zstd 协议协商（当前环境只有 MariaDB 服务端）；本次只
  验证了插件加载、安装树依赖隔离和实际 zstd 压缩/解压往返。

## rocksdb feature

`rocksdb` 是默认关闭的产品 feature：

```bash
phprt install mariadb@11.4 --feature rocksdb
phprt install mariadb@12.3 --feature rocksdb
```

- 依赖：复用 `lz4` 1.10、`bzip2` 1.0、`snappy` 1.3、`zstd` 1.6（均 managed）和核心
  zlib，没有新增依赖线。
- 配置：启用时写 `PLUGIN_ROCKSDB=DYNAMIC`、`WITH_ROCKSDB_{LZ4,BZip2,Snappy,ZSTD}=ON`
  及四组 managed 查找变量；未选中时写 `PLUGIN_ROCKSDB=NO` 和四个 `WITH_ROCKSDB_*=OFF`。
  源码中 `storage/rocksdb` 显式移除 `include/providers`，直接使用真实压缩库。
- 产物：`lib/plugin/ha_rocksdb.so`、`bin/sst_dump`、`bin/mariadb-ldb`、
  `bin/myrocks_hotbackup` 和 man 页。`ha_rocksdb.so` 的 `DT_NEEDED` 包含
  `liblz4.so.1`、`libbz2.so.1.0`、`libsnappy.so.1`、`libzstd.so.1`、`libz.so.1`，
  rpath 为 `$ORIGIN:$ORIGIN/..:$ORIGIN/../phprt`，全部解析到安装树 `lib/phprt/`；
  `mariadbd` 和 `lib/libmariadb.so.3` 不直接链接这些库。
- 用法：`INSTALL SONAME 'ha_rocksdb';` 后
  `SELECT SUPPORT FROM information_schema.ENGINES WHERE ENGINE='ROCKSDB';` 为 `YES`，
  建表用 `ENGINE=ROCKSDB`，数据目录下有 `#rocksdb/`。
- 独立验证脚本 `share/rocksdb-test.sh <tree>`：
  1. 检查插件与三个工具产物存在、插件链接的五个库都解析到安装树 `lib/phprt/`、
     `mariadbd`/`libmariadb.so.3` 不直接链接 lz4/bz2/snappy/zstd；
  2. 启动临时 `mariadbd`，`INSTALL SONAME 'ha_rocksdb'`，断言插件 `ACTIVE`、引擎
     `SUPPORT=YES`；
  3. 创建 `ENGINE=ROCKSDB` 表，插入 3 行、更新 1 行、删除 1 行，查询为
     `2\t1:one,2:updated`，并检查数据目录存在 `#rocksdb`；
  4. 停止并重启服务，确认表数据仍为 `2\t1:one,2:updated`。
- 实测结果：
  - 11.4.14 / 12.3.4：独立临时项目根 `install mariadb@... --feature rocksdb` 和
    `audit` 通过；`rocksdb-test.sh` 通过（`rocksdb OK: plugin=ACTIVE, engine=YES,
    restart persistence=OK`）；核心 `smoke-test.sh` 通过；`sst_dump --help`、
    `mariadb-ldb --help` 返回 0，`myrocks_hotbackup` 存在可执行。
- 未验证：六种压缩算法的切换写入，以及 `sst_dump` / `mariadb-ldb` /
  `myrocks_hotbackup` 对真实 RocksDB 数据的操作（当前只验证可执行、前两个 `--help`）。
- 参数调整：接入 `rocksdb` 时发现未启用的 provider feature 的
  `CMAKE_DISABLE_FIND_PACKAGE_{LZ4,BZip2,Snappy}=ON` 会让 RocksDB 的 `check_lib()`
  找不到这三个 managed 库；已从这三个 provider 移除该开关，只保留
  `PLUGIN_PROVIDER_*=NO`，未选中时不会生成 provider 插件。

## connect feature

`connect` 是默认关闭的产品 feature：

```bash
phprt install mariadb@11.4 --feature connect
phprt install mariadb@12.3 --feature connect
```

- 依赖：`packages/dep/libxml2` 的 2.15.4 已用
  `phprt install --type=runtime-lib libxml2@2.15` 验证 shared 产物（0 违规）；
  `package.toml` 两系列和两个 Bundle 加 `libxml2 = ["2.15"]` / `managed`，复用核心 zlib。
- 配置：启用时写 `PLUGIN_CONNECT=DYNAMIC`、`CMAKE_DISABLE_FIND_PACKAGE_LibXml2=OFF`、
  `CONNECT_WITH_LIBXML2=ON`，并把 `LIBXML2_INCLUDE_DIR` 指到
  `{dep:libxml2}/include/libxml2`、`LIBXML2_LIBRARY` 指到
  `{dep:libxml2}/lib/libxml2.so`，同时 `CONNECT_WITH_{ODBC,MONGO,JDBC}=OFF`；未选中时写
  `PLUGIN_CONNECT=NO` 和 `CONNECT_WITH_{LIBXML2,ODBC,MONGO,JDBC}=OFF`。
  基础 configure 的 `CMAKE_DISABLE_FIND_PACKAGE_LibXml2=ON` 已移除（phprt 不允许基础参数
  与 feature 重复同一 `-D` 选项；CONNECT 在 `PLUGIN_CONNECT=NO` 时子目录入口直接返回，
  不会探测 LibXml2）。
- 产物：`lib/plugin/ha_connect.so`，只 `DT_NEEDED` `libxml2.so.16` 和 `libz.so.1`，
  rpath 为 `$ORIGIN:$ORIGIN/..:$ORIGIN/../phprt`，均解析到安装树 `lib/phprt/`；未链接
  ODBC/Mongo/JVM；`mariadbd` 和 `lib/libmariadb.so.3` 不直接链接 libxml2。BSON / VCT /
  ZIP（内置 minizip）/ REST / XMAP 保持上游默认开启。
- 用法：`INSTALL SONAME 'ha_connect';` 后
  `SELECT SUPPORT FROM information_schema.ENGINES WHERE ENGINE='CONNECT';` 为 `YES`；
  CSV 表：`ENGINE=CONNECT TABLE_TYPE=CSV FILE_NAME='csv_t.csv' HEADER=1 SEP_CHAR=',' QUOTED=1`；
  XML 表：`ENGINE=CONNECT TABLE_TYPE=XML FILE_NAME='data.xml' TABNAME='rows' OPTION_LIST='rownode=row,xmlsup=libxml2'`；
  JSON 表：`ENGINE=CONNECT TABLE_TYPE=JSON FILE_NAME='json_t.json'`。
- 独立验证脚本 `share/connect-test.sh <tree>`：
  1. 检查 `ha_connect.so` 存在，`DT_NEEDED` 含 `libxml2.so.16`/`libz.so.1`，两者都解析到
     安装树 `lib/phprt/`，且未链接 ODBC/Mongo/JVM；`mariadbd`/`libmariadb.so.3` 不直接
     链接 libxml2；
  2. 启动临时 `mariadbd`，`INSTALL SONAME 'ha_connect'`，断言插件 `ACTIVE`、引擎
     `SUPPORT=YES`；
  3. 创建 CSV 表写入两行，查询为 `2\t1:alpha,2:beta`，并校验数据目录生成
     `connect_test/csv_t.csv` 且含 `alpha`；
  4. 写 `connect_test/data.xml`，用 `xmlsup=libxml2` 的 XML 表读取两行，查询为
     `2\t1:alpha,2:beta`；
  5. 创建 JSON 表写入两行并查询为 `2\t1:alpha,2:beta`。
- 实测结果：
  - 11.4.14 / 12.3.4：独立临时项目根 `install mariadb@... --feature connect` 和
    `audit` 通过；`connect-test.sh` 通过（`connect OK: plugin=ACTIVE, engine=YES,
    CSV+XML(libxml2)+JSON OK`）；核心 `smoke-test.sh` 通过。
- 构建警告（11.4 / 12.3 相同，共 13 条，均来自上游 `storage/connect`；未修改上游源码，
  原因未查；构建成功且 CSV/XML/JSON 功能测试通过，其他代码路径影响未验证）：
  - `ha_connect.cc:6490`（12.3 `:6470`）：`-Wdangling-else`（建议花括号）
  - `csort.h:75`：`-Warray-bounds`（下标 200001 超出 `size_t[1000]`）
  - `filter.cpp:1558`：`-Wstringop-truncation`（`__builtin_strncat` 复制可能截断）
  - `json.cpp:1692`：`-Wreturn-local-addr`（函数可能返回局部变量地址）
  - `json.cpp:2042`：`-Wuninitialized`（`JVALUE::Del` 未初始化使用）
  - `json.cpp:2043`：`-Wmaybe-uninitialized`（`JVALUE::DataType`）
  - `json.cpp:2044`：`-Wmaybe-uninitialized`（`JVALUE::Jsp`）
  - `json.cpp:2046`：`-Wmaybe-uninitialized`（`JVALUE::Strp`）
  - `json.cpp:1988`：`-Wuninitialized`（`JARRAY::First`）
  - `json.cpp:1989`：`-Wmaybe-uninitialized`（`JARRAY::Mvals`）
  - `json.cpp:2009`：`-Wuninitialized`（`JOBJECT::First`）
  - `bson.cpp:1571`：`-Wreturn-local-addr`（函数可能返回局部变量地址）
  - `tabxml.cpp:1620`：`-Wmaybe-uninitialized`（`XMLCOL::Long`）
- 边界：ODBC / Mongo / JDBC 显式关闭，未测试外部数据库连接；ZIP / REST / XMAP / BSON /
  VCT 未单独做功能测试。

## spider feature

`spider` 是默认关闭的产品 feature，不新增依赖库：

```bash
phprt install mariadb@11.4 --feature spider
phprt install mariadb@12.3 --feature spider
```

- 配置：启用时写 `PLUGIN_SPIDER=DYNAMIC`，未启用时写 `PLUGIN_SPIDER=NO`。
  `storage/spider/CMakeLists.txt` 只要求 `PLUGIN_PARTITION` 不为 `NO`（核心为
  `STATIC`），无 `FIND_PACKAGE` 或额外 `LINK_LIBRARIES`。
- 产物：`lib/plugin/ha_spider.so`，`DT_NEEDED` 只有系统库
  `libstdc++.so.6`/`libm.so.6`/`libgcc_s.so.1`/`libc.so.6`，无缺失动态库，不直接链接
  `libmariadb`；安装树不含 `spider.cnf`（源文件只是注释示例）。
- 用法：`INSTALL SONAME 'ha_spider';` 后确认
  `SELECT SUPPORT FROM information_schema.ENGINES WHERE ENGINE='SPIDER';` 为 `YES`；
  `SET GLOBAL spider_same_server_link=1;` 后通过
  `CREATE SERVER ... FOREIGN DATA WRAPPER mysql OPTIONS (host 'localhost', user 'root', socket '<sock>')`
  和 `ENGINE=SPIDER COMMENT='wrapper "mysql", srv "...", database "...", table "..."'`
  把表指到同实例后端 InnoDB 表。
- 独立验证脚本 `share/spider-test.sh <tree>`：
  1. 检查 `ha_spider.so` 存在、`ldd` 无 `not found`、不直接链接 `libmariadb`；
  2. 启动临时 `mariadbd`（Unix socket，`--skip-networking`），`INSTALL SONAME 'ha_spider'`，
     断言插件 `ACTIVE`、引擎 `SUPPORT=YES`；
  3. 建 `spider_test.backend`（InnoDB，2 行）和 `CREATE SERVER spider_srv`，再建
     `ENGINE=SPIDER` 表 `spider_test.spider_t` 指向 `backend`，读取为
     `2\t1:one,2:two`；
  4. 通过 Spider 表 `INSERT`/`UPDATE`/`DELETE` 后，分别查询 Spider 表和后端表，结果
     均为 `2\t2:updated,3:three`；
  5. 清理 spider 表、后端表、server 和数据库。
- 实测结果：
  - 11.4.14 / 12.3.4：独立临时项目根 `install mariadb@... --feature spider` 和
    `audit` 通过；`spider-test.sh` 通过（`spider OK: plugin=ACTIVE, engine=YES,
    backend CRUD sync=OK`）；核心 `smoke-test.sh` 通过；两个版本 `storage/spider`
    均无编译警告。
- 边界：只验证单个本地 MariaDB 后端和 Unix socket；未测试远程 TCP 后端、多后端/分片、
  Spider 分区表、UDF 和 Spider 内部系统表操作。

## mroonga feature

`mroonga` 是默认关闭的产品 feature，不新增依赖库：

```bash
phprt install mariadb@11.4 --feature mroonga
phprt install mariadb@12.3 --feature mroonga
```

- 配置：启用时写 `PLUGIN_MROONGA=DYNAMIC`；同时显式关闭 Groonga 的宿主可选组件
  `GRN_WITH_ZLIB/LZ4/MECAB/KYTEA/LIBSTEMMER/ZEROMQ/LIBEVENT/MESSAGE_PACK=no`、
  `GRN_WITH_MRUBY=OFF`。未启用时写 `PLUGIN_MROONGA=NO`。Groonga 与
  `groonga-normalizer-mysql` 嵌入 `ha_mroonga.so`（`GRN_EMBED=ON`）。
- 产物：`lib/plugin/ha_mroonga.so`（约 6 MB），`DT_NEEDED` 只有系统库
  `libstdc++.so.6`/`libm.so.6`/`libgcc_s.so.1`/`libc.so.6`；同时安装
  `share/mroonga/{install.sql,uninstall.sql,AUTHORS,COPYING}`。
- 用法：`INSTALL PLUGIN mroonga SONAME 'ha_mroonga.so';` 后确认
  `SELECT SUPPORT FROM information_schema.ENGINES WHERE LOWER(ENGINE)='mroonga';` 为
  `YES`；建表用 `ENGINE=Mroonga` + `FULLTEXT INDEX`，查询用
  `MATCH(body) AGAINST('...' IN BOOLEAN MODE)`；`share/mroonga/install.sql` 可安装插件
  并注册 `mroonga_snippet` / `mroonga_command` 等 UDF，`uninstall.sql` 反向清理。
- 独立验证脚本 `share/mroonga-test.sh <tree>`：
  1. 检查 `ha_mroonga.so` 与 `share/mroonga/{install,uninstall}.sql` 存在、无缺失动态库、
     不链接宿主 zlib/LZ4/MeCab/KyTea/libstemmer/ZeroMQ/libevent/msgpack/zstd；
  2. 启动临时 `mariadbd`（Unix socket，`--skip-networking`），`INSTALL PLUGIN mroonga
     SONAME 'ha_mroonga.so'`，断言插件 `ACTIVE`、`MROONGA` 引擎 `SUPPORT=YES`；
  3. 建 `mroonga_test.articles`（`ENGINE=Mroonga`，`FULLTEXT INDEX ft_body (body) COMMENT
     'tokenizer "TokenBigramSplitSymbolAlphaDigit"'`），插入 3 行（含日文）；
  4. 英文 `Mroonga` 命中 id 1，日文 `天気` 命中 id 3；
  5. 更新 id 1 正文并删除 id 2，断言旧词 `MariaDB` 不再命中、`updated` 命中 id 1、
     `Spider` 不再命中、总行数为 2。
- 实测结果：
  - 11.4.14 / 12.3.4：独立临时项目根 `install mariadb@... --feature mroonga` 和
    `audit` 通过；`mroonga-test.sh` 通过（`mroonga OK: plugin=ACTIVE, engine=YES,
    fulltext EN/JA + update/delete OK`）；核心 `smoke-test.sh` 通过；两个版本
    `storage/mroonga` 和内嵌 Groonga 均无编译警告。
- 边界：只验证默认 Mroonga 存储模式、`TokenBigramSplitSymbolAlphaDigit` 分词器的
  英文/日文布尔全文检索；未测试 wrapper 模式（`COMMENT='ENGINE "InnoDB"'`）、其他
  分词器、`install.sql` 中的 UDF、`mroonga_stats` 插件，以及被关闭的 MeCab/stemmer/
  ZeroMQ/libevent/msgpack/zlib/LZ4 扩展功能。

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
- 2027-01-02：11.4.14 / 12.3.4 带四个压缩 provider feature 在独立临时项目根重新构建，
  `phprt install`、`phprt audit`、`share/compression-providers-test.sh` 和核心
  `share/smoke-test.sh` 均通过；四个插件 `ACTIVE`，`Innodb_have_{lz4,bzip2,lzma,snappy}=ON`，
  `PAGE_COMPRESSED=1` 表读写正常，依赖库只来自安装树 `lib/phprt/`。
- 2027-01-02：11.4.14 / 12.3.4 带 `client-zstd` feature 在独立临时项目根构建，
  `phprt install`、`phprt audit`、`share/client-zstd-test.sh` 和核心 `share/smoke-test.sh`
  均通过；`lib/plugin/zstd.so` 只链接安装树 `lib/phprt/libzstd.so.1`，8192 字节压缩到
  25 字节并还原一致，`mariadbd`/`libmariadb.so.3` 不直接链接 zstd。
- 2027-01-02：11.4.14 / 12.3.4 带 `rocksdb` feature 在独立临时项目根构建，
  `phprt install`、`phprt audit`、`share/rocksdb-test.sh` 和核心 `share/smoke-test.sh`
  均通过；`ha_rocksdb.so` 链接安装树 `lib/phprt/` 内 lz4/bzip2/snappy/zstd/zlib，
  RocksDB 插件 `ACTIVE`、引擎 `YES`，表 CRUD 与重启持久化通过，工具产物存在。
- 2027-01-02：11.4.14 / 12.3.4 带 `connect` feature 在独立临时项目根构建，
  `phprt install`、`phprt audit`、`share/connect-test.sh` 和核心 `share/smoke-test.sh`
  均通过；`ha_connect.so` 链接安装树 `lib/phprt/` 内 `libxml2.so.16`/`libz.so.1`，
  CONNECT 插件 `ACTIVE`、引擎 `YES`，CSV/XML(libxml2)/JSON 表读写通过。
- 2027-01-02：11.4.14 / 12.3.4 带 `spider` feature 在独立临时项目根构建，
  `phprt install`、`phprt audit`、`share/spider-test.sh` 和核心 `share/smoke-test.sh`
  均通过；`ha_spider.so` 只依赖系统库，Spider 插件 `ACTIVE`、引擎 `YES`，
  本地 socket 后端表的读取、插入、更新、删除同步通过。
- 2027-01-02：11.4.14 / 12.3.4 带 `mroonga` feature 在独立临时项目根构建，
  `phprt install`、`phprt audit`、`share/mroonga-test.sh` 和核心 `share/smoke-test.sh`
  均通过；`ha_mroonga.so` 只依赖系统库，Mroonga 插件 `ACTIVE`、引擎 `YES`，
  英文/日文全文检索及更新/删除索引同步通过。
- 两个系列的安装树都只保留核心文件：没有 `mariadb-test/` 和 `sql-bench/`；依赖库在
  `lib/phprt/`，`mariadbd` 和 `lib/libmariadb.so.3` 的 rpath 为安装树内相对路径。
  核心 `SHOW ENGINES` 实测：11.4 为 InnoDB(默认)/MyISAM/Aria/SEQUENCE/ARCHIVE/
  BLACKHOLE/FEDERATED；12.3 为 InnoDB(默认)/MyISAM/Aria/SEQUENCE，ARCHIVE/
  BLACKHOLE/FEDERATEDX 以 `.so` 模块安装在 `lib/plugin/` 但默认未加载（12.3 的
  `plugin.cmake` 对 FEATURE_SET 设置的静态默认处理与 11.4 不同，本次不额外改上游
  默认）。
