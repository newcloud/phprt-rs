# MariaDB 产品包内说明

本目录是 `packages/product/mariadb/` 的使用与验证记录，不会自动复制进安装树。
当前已实现核心产品（默认安装）以及默认关闭的 `systemd`、`jemalloc`、
`mariabackup` feature；其他可选插件尚未作为 feature 接入。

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
