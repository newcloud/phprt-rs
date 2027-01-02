# MariaDB 手册

本文只写 MariaDB 专用的安装、初始化、运行和核心阶段的构建边界。通用的下载、离线、
代理、全局安装、输出和 `scheme` 参数见 [USER.md](USER.md)，不在这里重复。

## 1. 安装

```bash
phprt install mariadb@11.4
phprt install mariadb@12.3
```

当前版本线：`11.4` 对应 `11.4.14`，`12.3` 对应 `12.3.4`，安装树分别是
`.phprt/mariadb-11.4.14/` 和 `.phprt/mariadb-12.3.4/`。MariaDB 不生成项目入口，
直接使用安装树里的二进制：

```bash
TREE=$PWD/.phprt/mariadb-11.4.14
$TREE/bin/mariadbd --version
$TREE/bin/mariadb --version
```

核心构建把依赖全部交给 phprt 的 managed 依赖：`fmt` 11（11.2.0）、`openssl` 3.5、
`pcre2` 10.49、zlib（`zlib-ng-compat` 2.3）、`libaio` 0.3、`liburing` 2.15、
`libxcrypt` 4.5、`libedit` 3.1、`ncurses` 6.5；启用压缩 provider feature 时再引入
`lz4` 1.10、`bzip2` 1.0、`xz` 5.8、`snappy` 1.3；启用 `client-zstd` 或 `rocksdb`
时再引入 `zstd` 1.6（1.6.0），`rocksdb` 同时复用同一套 lz4/bzip2/snappy 和核心 zlib；
启用 `connect` 时再引入 managed `libxml2` 2.15（2.15.4）；`spider` 和 `mroonga`
不新增依赖库（Mroonga 使用源码内置的 Groonga）。依赖库会复制到安装树的
`lib/phprt/`，二进制和插件通过 `$ORIGIN` rpath 查找；不需要设置
`LD_LIBRARY_PATH`。默认 Bundle 的 `[dep_sources]` 全部是 `managed`，目前没有
`bundled` / `system` 分支。

MariaDB 的 `cmake/libfmt.cmake` 只以 header-only 方式包含 `fmt/args.h`，所以
recipe 用 `-DWITH_LIBFMT=system` 加 `LIBFMT_INCLUDE_DIR` 指向 managed fmt，不触发
CMake 的 `ExternalProject` 在线下载。`pcre2` 用 `WITH_PCRE=system`，`zlib` 用
`WITH_ZLIB=system` 并让 libmariadb 共用同一份外部 zlib（`WITH_EXTERNAL_ZLIB=ON`）。

默认安装是**核心产品**，只构建服务端和基础客户端；目前提供十二个默认关闭的产品
feature：`systemd`（见第 7 节）、`jemalloc`（见第 8 节）、`mariabackup`（见第 9 节）、
四个压缩 provider `provider-lz4` / `provider-bzip2` / `provider-lzma` /
`provider-snappy`（见第 10 节）、客户端 zstd 压缩插件 `client-zstd`（见第 11 节）、
RocksDB 存储引擎 `rocksdb`（见第 12 节）、CONNECT 存储引擎 `connect`（见第 13 节）、
Spider 存储引擎 `spider`（见第 14 节）和 Mroonga 全文检索存储引擎 `mroonga`
（见第 15 节）。
为了避免宿主开发包和大体积源码进入构建，以下能力默认关闭：

| 关闭项 | 说明 |
| --- | --- |
| `WITH_WSREP=OFF` | Galera / WSREP 兼容层 |
| `WITH_EMBEDDED_SERVER=OFF` | 嵌入式服务器 |
| `WITH_UNIT_TESTS=OFF` | MTR 和单元测试 |
| `WITH_MARIABACKUP=NO` | 未启用 `mariabackup` feature 时固定关闭（源码不依赖 libarchive，启用方式见第 9 节） |
| `WITH_SYSTEMD=no` | 未启用 `systemd` feature 时固定关闭，不探测宿主 libsystemd（启用方式见第 7 节） |
| `WITH_NUMA=OFF`、`WITH_SAFEMALLOC=OFF`、`ENABLE_DTRACE=OFF` | 去掉宿主 NUMA、调试和 DTrace 依赖 |
| `CLIENT_PLUGIN_ZSTD=OFF` | 未启用 `client-zstd` feature 时关闭客户端 zstd 压缩插件（启用方式见第 11 节） |
| `PLUGIN_COLUMNSTORE`、`PLUGIN_OQGRAPH`、`PLUGIN_SPHINX`、`PLUGIN_DUCKDB`、`PLUGIN_S3`、`PLUGIN_VIDEX`（仅 12.3） | 可选存储引擎/插件 |
| `PLUGIN_ROCKSDB=NO`、`WITH_ROCKSDB_{LZ4,BZip2,Snappy,ZSTD}=OFF` | 未启用 `rocksdb` feature 时关闭 RocksDB 存储引擎（启用方式见第 12 节） |
| `PLUGIN_CONNECT=NO`、`CONNECT_WITH_{LIBXML2,ODBC,MONGO,JDBC}=OFF` | 未启用 `connect` feature 时关闭 CONNECT 存储引擎（启用方式见第 13 节） |
| `PLUGIN_SPIDER=NO` | 未启用 `spider` feature 时关闭 Spider 存储引擎（启用方式见第 14 节） |
| `PLUGIN_MROONGA=NO` | 未启用 `mroonga` feature 时关闭 Mroonga 存储引擎（启用方式见第 15 节） |
| `PLUGIN_AUTH_PAM`、`PLUGIN_AUTH_PAM_V1`、`PLUGIN_AUTH_GSSAPI`、`PLUGIN_CRACKLIB_PASSWORD_CHECK`、`PLUGIN_AWS_KEY_MANAGEMENT`、`PLUGIN_HASHICORP_KEY_MANAGEMENT` | 需要 PAM / krb5 / cracklib / curl 等额外依赖的认证或密钥插件 |
| `PLUGIN_PROVIDER_LZ4`、`PLUGIN_PROVIDER_BZIP2`、`PLUGIN_PROVIDER_LZMA`、`PLUGIN_PROVIDER_SNAPPY` | 未启用对应压缩 provider feature 时关闭；`provider-lzma` 未选中时还设置 `CMAKE_DISABLE_FIND_PACKAGE_LibLZMA=ON`；见第 10 节 |
| `PLUGIN_PROVIDER_LZO` | 始终关闭（没有 managed lzo 依赖，也没有对应 feature） |

`libaio` 和 `liburing` 都编进 tpool，运行时 InnoDB 的 `linux_aio` 默认自动优先
io_uring，失败再回退 libaio。

## 2. 初始化数据目录

`INSTALL_LAYOUT=STANDALONE` 下 `mariadb-install-db` 安装在 `scripts/` 目录：

```bash
TREE=$PWD/.phprt/mariadb-11.4.14
WORK=$PWD/var/mariadb
mkdir -p "$WORK/data"

"$TREE/scripts/mariadb-install-db" --no-defaults \
  --basedir="$TREE" \
  --datadir="$WORK/data" \
  --auth-root-authentication-method=normal \
  --skip-test-db
```

`--auth-root-authentication-method=normal` 创建空密码的本地 `root` 账号，只适合
本地开发/烟测；默认的 `socket` 方式用于没有 `--auth-root-socket-user` 的普通
运行环境。

## 3. 启动

```bash
"$TREE/bin/mariadbd" --no-defaults \
  --basedir="$TREE" \
  --datadir="$WORK/data" \
  --socket="$WORK/mariadb.sock" \
  --pid-file="$WORK/mariadb.pid" \
  --log-error="$WORK/mariadb.err" \
  --port=3306 \
  --bind-address=127.0.0.1 &
```

等 socket 出现后再连接：

```bash
while [ ! -S "$WORK/mariadb.sock" ]; do sleep 1; done
```

## 4. 连接和基础验证

```bash
"$TREE/bin/mariadb" --no-defaults -uroot --socket="$WORK/mariadb.sock" \
  -e "SELECT VERSION(), @@version_comment; CREATE DATABASE smoke_test; CREATE TABLE smoke_test.t (id INT PRIMARY KEY, v VARCHAR(32)); INSERT INTO smoke_test.t VALUES (1, 'ok'); SELECT * FROM smoke_test.t; SHOW GLOBAL VARIABLES LIKE 'version_malloc_library';"
```

核心产品没有启用 jemalloc 运行时，`version_malloc_library` 应为 `system`。完整
烟测可以用包内的 `packages/product/mariadb/share/smoke-test.sh`：

```bash
./packages/product/mariadb/share/smoke-test.sh "$TREE"
```

## 5. 停止

```bash
"$TREE/bin/mariadb-admin" --no-defaults -uroot \
  --socket="$WORK/mariadb.sock" shutdown
```

## 6. 用 my.cnf

phprt 不写默认 `my.cnf`。把配置放在任意位置，用 `--defaults-file` 指定。可直接参考
[`packages/product/mariadb/share/my.cnf.example`](../../packages/product/mariadb/share/my.cnf.example)，
它用 `@TREE@` 表示安装树、`@WORK@` 表示可写的工作目录：

```ini
[mysqld]
basedir=@TREE@
datadir=@WORK@/data
socket=@WORK@/mariadb.sock
pid-file=@WORK@/mariadb.pid
log-error=@WORK@/mariadb.err
port=3306
bind-address=127.0.0.1
```

```bash
"$TREE/bin/mariadbd" --defaults-file="$PWD/my.cnf"
```

## 7. systemd feature

`systemd` 是默认关闭的产品 feature，需要宿主提供 pkg-config 模块 `libsystemd` 和
`systemd/sd-daemon.h`（Fedora/RHEL 安装 `systemd-devel`，Debian/Ubuntu 安装
`libsystemd-dev`）。首次安装时启用：

```bash
phprt install mariadb@11.4 --feature systemd
phprt install mariadb@12.3 --feature systemd
```

如果已经安装了不带 feature 的核心产品，按 phprt 的提示用 `--reinstall` 重建。
启用后 `mariadbd` 链接 `libsystemd.so.0`，在 `NOTIFY_SOCKET` 存在时发送
`READY=1` / `STOPPING=1`。`INSTALL_LAYOUT=STANDALONE` 下 unit 文件装在安装树
`support-files/systemd/`，不会写到宿主 `/usr/lib/systemd/system`：

- `mariadb.service`、`mariadb@.service`、`mariadb@.socket`、`mariadb-extra@.socket`
- `mysql.service`、`mysqld.service` 是指向 `mariadb.service` 的符号链接
- `bin/mariadb-service-convert`（从旧 my.cnf 生成 systemd drop-in 的辅助脚本）

用 `systemd-analyze verify` 检查（`Documentation=man:mariadbd(8)` 需要 man 在
MANPATH 里，或者加 `--man=no`）：

```bash
TREE=.phprt/mariadb-11.4.14
systemd-analyze verify --man=no \
  "$TREE/support-files/systemd/mariadb.service" \
  "$TREE/support-files/systemd/mariadb@.service"
```

这些 unit 的路径和默认选项来自编译期 STANDALONE 布局：`User=mysql`、`Group=mysql`、
`Type=notify`、`ReadWritePaths=-<TREE>/data`、
`EnvironmentFile=-/tmp/mariadb-wsrep-new-cluster`（WSREP 已关闭，该文件不存在时忽略）、
socket 默认 `/tmp/mysql.sock`，并因为 liburing 可用带 `LimitMEMLOCK=524288`。正式启用
前要按实际数据目录/socket 写 drop-in 或复制到 systemd unit 目录并 `daemon-reload`。
11.4 的 `mariadb.service` 通过 `/bin/sh` 包一层可选的 `galera_recovery` 调用，12.3
直接 `ExecStart` `mariadbd`；两者的 `mariadb@.service` 都用
`scripts/mariadb-install-db` 作为 `ExecStartPre`。

不启动 systemd 也可以用包内脚本验证 unit 和 sd_notify：

```bash
./packages/product/mariadb/share/systemd-test.sh "$TREE"
```

脚本创建临时数据目录，设置 `NOTIFY_SOCKET` 启动 `mariadbd`，断言收到
`READY=1` 和 `STOPPING=1`，同时运行 `systemd-analyze verify --man=no`。

## 8. jemalloc feature

`jemalloc` 是默认关闭的产品 feature。MariaDB 11.4/12.3 的 `WITH_JEMALLOC` 是死代码
（`CHECK_JEMALLOC` 没有调用点，`MALLOC_LIBRARY` 固定为 `system`），所以这个 feature
不做编译期链接，只把 phprt 管理的 jemalloc 5.4 运行时库复制到安装树
`lib/phprt/libjemalloc.so`（指向 `libjemalloc.so.2`）：

```bash
phprt install mariadb@11.4 --feature jemalloc
phprt install mariadb@12.3 --feature jemalloc
```

`mariadbd` 自身不链接 jemalloc（`readelf -d bin/mariadbd` 没有 jemalloc 的
`DT_NEEDED`），启动时必须通过环境预加载：

```bash
TREE=$PWD/.phprt/mariadb-11.4.14
LD_PRELOAD="$TREE/lib/phprt/libjemalloc.so"   "$TREE/bin/mariadbd" --no-defaults   --basedir="$TREE" --datadir="$WORK/data"   --socket="$WORK/mariadb.sock" --pid-file="$WORK/mariadb.pid"   --log-error="$WORK/mariadb.err" --port=3306
```

验证进程确实加载了 jemalloc：

```bash
grep libjemalloc.so.2 /proc/<mariadbd-pid>/maps
"$TREE/bin/mariadb" --no-defaults -uroot --socket="$WORK/mariadb.sock"   -e "SHOW GLOBAL VARIABLES LIKE 'version_malloc_library';"
# Value 以 jemalloc 5.4.0 开头（本机实测 jemalloc 5.4.0-0-g7a34f185...）
```

如果同时启用 `systemd` feature，可以用 drop-in 传 `LD_PRELOAD`，示例见
[`packages/product/mariadb/share/mariadb.service.d-jemalloc.conf.example`](../../packages/product/mariadb/share/mariadb.service.d-jemalloc.conf.example)：

```ini
[Service]
Environment=LD_PRELOAD=@TREE@/lib/phprt/libjemalloc.so
```

把 `@TREE@` 换成安装树后放到 `/etc/systemd/system/mariadb.service.d/jemalloc.conf`
（多实例用 `mariadb@.service.d/jemalloc.conf`）并执行 `systemctl daemon-reload`；
注意 unit 默认 `User=mysql`，要保证 `mysql` 用户能读取安装树里的库文件。

独立验证脚本：

```bash
./packages/product/mariadb/share/jemalloc-runtime-test.sh "$TREE"
```

脚本检查 `mariadbd` 未链接 jemalloc、`lib/phprt/libjemalloc.so` 存在，设置
`LD_PRELOAD` 启动服务后断言 `/proc/<pid>/maps` 含 `libjemalloc.so.2`、
`version_malloc_library` 以 `jemalloc 5.4.0` 开头，并执行 InnoDB 建表读写。

## 9. mariabackup feature

`mariabackup` 是默认关闭的产品 feature，不需要额外外部依赖（源码不引用 libarchive，
使用系统 `regcomp`），启用后安装物理备份工具：

```bash
phprt install mariadb@11.4 --feature mariabackup
phprt install mariadb@12.3 --feature mariabackup
```

产物在 `bin/mariadb-backup` 和 `bin/mbstream`。核心默认安装仍然不包含这两个二进制。
在线备份、准备和恢复示例（临时数据目录隔离）：

```bash
TREE=$PWD/.phprt/mariadb-11.4.14
WORK=$PWD/var/mariadb
BACKUP=$PWD/var/mariadb-backup
mkdir -p "$BACKUP" "$WORK/restore"

# 服务运行时在线备份
"$TREE/bin/mariadb-backup" --no-defaults --backup \
  --target-dir="$BACKUP" --datadir="$WORK/data" \
  --socket="$WORK/mariadb.sock" --user=root

# prepare 后停服务，再恢复到新的空 datadir
"$TREE/bin/mariadb-backup" --no-defaults --prepare --target-dir="$BACKUP"
"$TREE/bin/mariadb-admin" --no-defaults -uroot --socket="$WORK/mariadb.sock" shutdown
"$TREE/bin/mariadb-backup" --no-defaults --copy-back \
  --target-dir="$BACKUP" --datadir="$WORK/restore"
```

`mbstream` 可用于流式备份/解包：

```bash
"$TREE/bin/mariadb-backup" --no-defaults --backup --stream=mbstream \
  --datadir="$WORK/data" --socket="$WORK/mariadb.sock" --user=root > "$WORK/backup.mbstream"
mkdir -p "$WORK/stream_extract"
"$TREE/bin/mbstream" -x -C "$WORK/stream_extract" < "$WORK/backup.mbstream"
"$TREE/bin/mariadb-backup" --no-defaults --prepare --target-dir="$WORK/stream_extract"
```

独立烟测脚本会完成完整备份/准备/恢复并核对备份点数据，同时验证 mbstream
流式备份/解包/准备：

```bash
./packages/product/mariadb/share/mariabackup-test.sh "$TREE"
```

## 10. 压缩 provider feature

四个压缩 provider 是**独立的、默认关闭的产品 feature**，分别引入对应的 managed 依赖：

| feature | 依赖 | 安装产物 | InnoDB 算法名 |
| --- | --- | --- | --- |
| `provider-lz4` | `lz4` 1.10（1.10.0） | `lib/plugin/provider_lz4.so` | `lz4` |
| `provider-bzip2` | `bzip2` 1.0（1.0.8） | `lib/plugin/provider_bzip2.so` | `bzip2` |
| `provider-lzma` | `xz` 5.8（5.8.5，`liblzma`） | `lib/plugin/provider_lzma.so` | `lzma` |
| `provider-snappy` | `snappy` 1.3（1.3.1） | `lib/plugin/provider_snappy.so` | `snappy` |

可以只启用需要的子集，也可以一次全开：

```bash
phprt install mariadb@11.4 --feature provider-lz4,provider-bzip2,provider-lzma,provider-snappy
phprt install mariadb@12.3 --feature provider-lz4,provider-bzip2,provider-lzma,provider-snappy
```

未选中某个 provider feature 时，构建传 `-DPLUGIN_PROVIDER_*=NO`，不生成该插件；
`provider-lzma` 未选中时还传 `-DCMAKE_DISABLE_FIND_PACKAGE_LibLZMA=ON`。LZ4/BZip2/Snappy
不设置 `CMAKE_DISABLE_FIND_PACKAGE_*`，因为 `rocksdb` feature 也需要在 CMake 里查找
这三个包；未选中 provider 时仍由 `PLUGIN_PROVIDER_*=NO` 禁止构建。选中的 provider
插件动态链接安装树 `lib/phprt/` 里自己的那份压缩库，`mariadbd` 本身不链接这四个库。
LZO 始终关闭，未提供 `provider-lzo` feature。

安装树只包含 `lib/plugin/provider_*.so`，不会自动加载，需要启动后手工加载（示例为
LZ4，其他三个把插件名、SONAME 和算法名换成上表中的值）：

```sql
INSTALL PLUGIN provider_lz4 SONAME 'provider_lz4.so';
SHOW GLOBAL STATUS LIKE 'Innodb_have_lz4';      -- ON
SET GLOBAL innodb_compression_algorithm='lz4';
CREATE TABLE compress_test.t (id INT PRIMARY KEY, v TEXT)
  ENGINE=InnoDB PAGE_COMPRESSED=1;
INSERT INTO compress_test.t VALUES (1, REPEAT('abc', 200));
SELECT * FROM compress_test.t;
```

未加载对应插件时 `SET GLOBAL innodb_compression_algorithm='lz4'` 会报变量值无效，
加载后 `INFORMATION_SCHEMA.PLUGINS` 中插件状态为 `ACTIVE`。独立验证脚本会逐个加载
四个插件、核对 `Innodb_have_*` 状态，并切换算法创建 `PAGE_COMPRESSED=1` 表读写：

```bash
./packages/product/mariadb/share/compression-providers-test.sh "$TREE"
```

11.4.14 和 12.3.4 均已通过该脚本和核心 `smoke-test.sh`。

## 11. 客户端 zstd 压缩插件 feature

`client-zstd` 是默认关闭的产品 feature，为 libmariadb 构建动态客户端压缩插件：

```bash
phprt install mariadb@11.4 --feature client-zstd
phprt install mariadb@12.3 --feature client-zstd
```

- 使用 managed `zstd` 1.6（1.6.0）：启用时传 `-DCLIENT_PLUGIN_ZSTD=DYNAMIC` 并显式
  指定 `ZSTD_INCLUDE_DIRS` / `ZSTD_LIBRARIES`；未启用时传 `-DCLIENT_PLUGIN_ZSTD=OFF`。
- 产物是 `lib/plugin/zstd.so`，只链接安装树 `lib/phprt/libzstd.so.1`；`mariadbd` 和
  `lib/libmariadb.so.3` 本身不链接 libzstd。
- libmariadb 在服务器宣告 `CLIENT_ZSTD_COMPRESSION` 能力时会尝试加载 `zstd` 插件。
  MariaDB 11.4/12.3 服务端本身不宣告 zstd 协议能力，连接 MariaDB 服务端时不会协商
  zstd；该插件适用于连接支持 zstd 压缩协议的服务器（如 MySQL 8），或由应用通过
  libmariadb 客户端插件 API 使用。
- 独立验证脚本：

  ```bash
  ./packages/product/mariadb/share/client-zstd-test.sh "$TREE"
  ```

  脚本检查插件依赖 `libzstd` 指向安装树 `lib/phprt/`，并用安装树头文件和
  `libmariadb` 编译一个小程序，通过
  `mysql_client_find_plugin(..., "zstd", MARIADB_CLIENT_COMPRESSION_PLUGIN)`
  加载插件，执行 compress / decompress 往返校验。
- 11.4.14 和 12.3.4 均已通过该脚本和核心 `smoke-test.sh`（插件版本 0.1.0，8192
  字节重复数据压缩到 25 字节并完整还原）。未验证与真实 MySQL 8 服务器的协议协商，
  当前环境只有 MariaDB 服务端。

## 12. RocksDB（MyRocks）存储引擎 feature

`rocksdb` 是默认关闭的产品 feature，启用后安装 `lib/plugin/ha_rocksdb.so` 和
MyRocks 附带工具：

```bash
phprt install mariadb@11.4 --feature rocksdb
phprt install mariadb@12.3 --feature rocksdb
```

- 依赖：managed `lz4` 1.10、`bzip2` 1.0、`snappy` 1.3、`zstd` 1.6，加核心已有的
  zlib。启用时写 `-DPLUGIN_ROCKSDB=DYNAMIC`、`WITH_ROCKSDB_{LZ4,BZip2,Snappy,ZSTD}=ON`
  并通过 `LZ4_*` / `BZIP2_*` / `SNAPPY_*` / `ZSTD_*` 缓存变量指到 managed 前缀；未启用时
  写 `-DPLUGIN_ROCKSDB=NO` 和四个 `WITH_ROCKSDB_*=OFF`。
- 产物：`lib/plugin/ha_rocksdb.so`、`bin/sst_dump`、`bin/mariadb-ldb`、
  `bin/myrocks_hotbackup`，以及对应 man 页。插件动态链接 `liblz4.so.1`、
  `libbz2.so.1.0`、`libsnappy.so.1`、`libzstd.so.1`、`libz.so.1`，全部来自安装树
  `lib/phprt/`；`mariadbd` 和 `lib/libmariadb.so.3` 本身不链接这些库。
- 加载和建表：

  ```sql
  INSTALL SONAME 'ha_rocksdb';
  SELECT SUPPORT FROM information_schema.ENGINES WHERE ENGINE='ROCKSDB';  -- YES
  CREATE DATABASE rocksdb_test;
  CREATE TABLE rocksdb_test.t (id INT PRIMARY KEY, v VARCHAR(64)) ENGINE=ROCKSDB;
  INSERT INTO rocksdb_test.t VALUES (1, 'one'), (2, 'two');
  SELECT * FROM rocksdb_test.t;
  ```

  数据文件落在数据目录下的 `#rocksdb/`。
- 独立验证脚本：

  ```bash
  ./packages/product/mariadb/share/rocksdb-test.sh "$TREE"
  ```

  脚本检查插件和工具存在、压缩库来自 `lib/phprt/`、`mariadbd`/`libmariadb.so.3` 不直接
  链接压缩库；启动临时服务后加载 `ha_rocksdb`，确认 `ROCKSDB` 引擎可用，创建
  `ENGINE=ROCKSDB` 表并做插入/更新/删除/查询，再重启服务确认数据仍然可读。
- 11.4.14 和 12.3.4 均已通过该脚本和核心 `smoke-test.sh`；`sst_dump --help` 和
  `mariadb-ldb --help` 正常。未逐一验证六种压缩算法的切换写入，也未用
  `mariadb-ldb` / `sst_dump` / `myrocks_hotbackup` 对真实数据做操作（脚本只检查工具
  可执行和前两个 `--help`）。

## 13. CONNECT 存储引擎 feature

`connect` 是默认关闭的产品 feature，启用后安装 CONNECT 存储引擎：

```bash
phprt install mariadb@11.4 --feature connect
phprt install mariadb@12.3 --feature connect
```

- 依赖：核心已有的 zlib，加 managed `libxml2` 2.15（2.15.4）。启用时写
  `-DPLUGIN_CONNECT=DYNAMIC`、`-DCMAKE_DISABLE_FIND_PACKAGE_LibXml2=OFF`、
  `-DCONNECT_WITH_LIBXML2=ON`，并把 `LIBXML2_INCLUDE_DIR` 指向
  `{dep:libxml2}/include/libxml2`、`LIBXML2_LIBRARY` 指向
  `{dep:libxml2}/lib/libxml2.so`；同时关闭 `CONNECT_WITH_{ODBC,MONGO,JDBC}=OFF`。
  未启用时写 `-DPLUGIN_CONNECT=NO` 和 `CONNECT_WITH_{LIBXML2,ODBC,MONGO,JDBC}=OFF`。
- 产物：`lib/plugin/ha_connect.so`，动态链接 `libxml2.so.16` 和 `libz.so.1`，均来自
  安装树 `lib/phprt/`；未链接 ODBC / Mongo / JVM 库，`mariadbd` 和
  `lib/libmariadb.so.3` 本身不链接 libxml2。BSON / VCT / ZIP（内置 minizip）/
  REST / XMAP 保持上游默认开启，本次未单独验证这些子功能。
- 加载和用法：

  ```sql
  INSTALL SONAME 'ha_connect';
  SELECT SUPPORT FROM information_schema.ENGINES WHERE ENGINE='CONNECT';  -- YES
  CREATE DATABASE connect_test;
  CREATE TABLE connect_test.csv_t (
    id INT NOT NULL, name CHAR(16) NOT NULL
  ) ENGINE=CONNECT TABLE_TYPE=CSV FILE_NAME='csv_t.csv'
    HEADER=1 SEP_CHAR=',' QUOTED=1;
  INSERT INTO connect_test.csv_t VALUES (1, 'alpha'), (2, 'beta');
  SELECT * FROM connect_test.csv_t;

  -- XML 表使用 libxml2 后端读取数据目录下的 data.xml
  CREATE TABLE connect_test.xml_t (id INT, name CHAR(16))
    ENGINE=CONNECT TABLE_TYPE=XML FILE_NAME='data.xml'
    TABNAME='rows' OPTION_LIST='rownode=row,xmlsup=libxml2';
  SELECT * FROM connect_test.xml_t;
  ```

- 独立验证脚本：

  ```bash
  ./packages/product/mariadb/share/connect-test.sh "$TREE"
  ```

  脚本检查插件链接的 libxml2/zlib 来自安装树、未链接 ODBC/Mongo/JVM；启动临时服务，
  加载 `ha_connect`，确认 `CONNECT` 引擎可用；完成 CSV 表写入/读取及底层文件校验、
  XML 表通过 libxml2 后端读取、JSON 表写入/读取。
- 11.4.14 和 12.3.4 均已通过该脚本和核心 `smoke-test.sh`；`phprt audit` 通过。
  构建过程出现 13 条上游 `storage/connect` 的 GCC 编译警告（11.4 / 12.3 相同，未导致
  构建失败；完整列表和说明见 [`packages/product/mariadb/share/NOTES.md`](../../packages/product/mariadb/share/NOTES.md)）。
- 边界：ODBC / Mongo / JDBC 在 feature 中显式关闭，未测试外部数据库连接；ZIP / REST /
  XMAP / BSON / VCT 未单独做功能测试。

## 14. Spider 存储引擎 feature

`spider` 是默认关闭的产品 feature，不新增依赖库：

```bash
phprt install mariadb@11.4 --feature spider
phprt install mariadb@12.3 --feature spider
```

- 启用时写 `-DPLUGIN_SPIDER=DYNAMIC`，未启用时写 `-DPLUGIN_SPIDER=NO`。源码
  `storage/spider/CMakeLists.txt` 只注册 `MYSQL_ADD_PLUGIN(spider ... STORAGE_ENGINE
  MODULE_ONLY)`，要求未禁用 partition（核心的 `PLUGIN_PARTITION` 保持静态启用）。
- 产物：`lib/plugin/ha_spider.so`。插件只依赖系统库（`libstdc++.so.6`、`libm.so.6`、
  `libgcc_s.so.1`、`libc.so.6`），rpath 为 `$ORIGIN:$ORIGIN/..:$ORIGIN/../phprt`；
  不直接链接 `libmariadb`，安装树也不包含 `spider.cnf`（该文件只是注释示例）。
- 加载和用法（示例用本地 socket 和同实例后端表）：

  ```sql
  INSTALL SONAME 'ha_spider';
  SET GLOBAL spider_same_server_link=1;
  SELECT SUPPORT FROM information_schema.ENGINES WHERE ENGINE='SPIDER';  -- YES
  CREATE DATABASE spider_test;
  CREATE TABLE spider_test.backend (id INT PRIMARY KEY, v VARCHAR(32)) ENGINE=InnoDB;
  INSERT INTO spider_test.backend VALUES (1, 'one'), (2, 'two');
  CREATE SERVER spider_srv FOREIGN DATA WRAPPER mysql
    OPTIONS (host 'localhost', user 'root', socket '/path/to/mariadb.sock');
  CREATE TABLE spider_test.spider_t (
    id INT PRIMARY KEY, v VARCHAR(32)
  ) ENGINE=SPIDER COMMENT='wrapper "mysql", srv "spider_srv", database "spider_test", table "backend"';
  SELECT * FROM spider_test.spider_t;
  ```

- 独立验证脚本：

  ```bash
  ./packages/product/mariadb/share/spider-test.sh "$TREE"
  ```

  脚本检查 `ha_spider.so` 存在、无缺失动态库、不直接链接 libmariadb；启动临时服务，
  加载 `ha_spider`，确认 `SPIDER` 引擎可用；通过本地 socket 建立 `CREATE SERVER` 和
  后端 InnoDB 表，再创建 `ENGINE=SPIDER` 表，验证读取、插入、更新、删除均同步到后端表
  （最终结果为 `2	2:updated,3:three`）。
- 11.4.14 和 12.3.4 均已通过该脚本、`phprt audit` 和核心 `smoke-test.sh`；两个版本
  构建过程均无 `storage/spider` 编译警告。
- 边界：当前只验证单个本地 MariaDB 后端（Unix socket、`spider_same_server_link=1`）；
  未测试远程 TCP 后端、多后端/分片、Spider 分区表、UDF 和 Spider 内部系统表操作。

## 15. Mroonga 全文检索存储引擎 feature

`mroonga` 是默认关闭的产品 feature，使用 MariaDB 源码内置的 Groonga，不新增依赖库：

```bash
phprt install mariadb@11.4 --feature mroonga
phprt install mariadb@12.3 --feature mroonga
```

- 启用时写 `-DPLUGIN_MROONGA=DYNAMIC`，未启用时写 `-DPLUGIN_MROONGA=NO`。构建时显式
  关闭 Groonga 会探测宿主的可选组件：`GRN_WITH_ZLIB/LZ4/MECAB/KYTEA/LIBSTEMMER/ZEROMQ/LIBEVENT/MESSAGE_PACK=no`、
  `GRN_WITH_MRUBY=OFF`；Groonga 本体和 `groonga-normalizer-mysql` 嵌入 `ha_mroonga.so`。
- 产物：`lib/plugin/ha_mroonga.so`（约 6 MB，仅依赖系统库 `libstdc++.so.6`、`libm.so.6`、
  `libgcc_s.so.1`、`libc.so.6`）以及 `share/mroonga/` 下的 `install.sql`、`uninstall.sql`、
  `AUTHORS`、`COPYING`。
- 加载和用法：

  ```sql
  INSTALL PLUGIN mroonga SONAME 'ha_mroonga.so';
  SELECT SUPPORT FROM information_schema.ENGINES WHERE LOWER(ENGINE)='mroonga';  -- YES
  CREATE DATABASE mroonga_test;
  CREATE TABLE mroonga_test.articles (
    id INT PRIMARY KEY,
    title VARCHAR(255) NOT NULL,
    body TEXT NOT NULL,
    FULLTEXT INDEX ft_body (body) COMMENT 'tokenizer "TokenBigramSplitSymbolAlphaDigit"'
  ) ENGINE=Mroonga DEFAULT CHARSET=utf8mb4;
  INSERT INTO mroonga_test.articles VALUES
    (1, 'Mroonga intro', 'MariaDB fulltext search with Mroonga'),
    (2, 'Spider intro', 'Spider is another storage engine'),
    (3, '天気', '明日の天気について');
  SELECT id FROM mroonga_test.articles
    WHERE MATCH(body) AGAINST('Mroonga' IN BOOLEAN MODE);
  ```

  `share/mroonga/install.sql` 还会注册 `mroonga_snippet`、`mroonga_command` 等 UDF，
  并安装 `mroonga` 插件；`uninstall.sql` 反向清理。
- 独立验证脚本：

  ```bash
  ./packages/product/mariadb/share/mroonga-test.sh "$TREE"
  ```

  脚本检查 `ha_mroonga.so` 和 `share/mroonga/{install,uninstall}.sql` 存在、插件未链接
  宿主可选库；启动临时服务后加载 `mroonga` 插件，确认 `MROONGA` 引擎可用；创建
  `ENGINE=Mroonga` 表并测试英文和日文全文检索（布尔模式），更新/删除记录后核对旧词
  不再命中、新词命中且表行数正确。
- 11.4.14 和 12.3.4 均已通过该脚本、`phprt audit` 和核心 `smoke-test.sh`；两个版本
  构建过程 `storage/mroonga` 和内嵌 Groonga 均无编译警告。
- 边界：本次只验证默认 Mroonga 存储模式、`TokenBigramSplitSymbolAlphaDigit` 分词器的
  英文/日文全文检索；未测试 wrapper 模式（`COMMENT='ENGINE "InnoDB"'`）、其他分词器、
  `install.sql` 中 UDF、`mroonga_stats` 插件，以及被关闭的 MeCab/stemmer/ZMQ/libevent/
  msgpack/zlib/LZ4 扩展功能。

其他 feature（OQGraph、Sphinx、Galera 等）仍未实现，后续按 plan 逐个添加。设计依据
和验证顺序见 [../plan/MARIADB-PRODUCT.md](../plan/MARIADB-PRODUCT.md)。
