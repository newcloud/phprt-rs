# GreatSQL 手册

这篇只写 GreatSQL 专用的安装、初始化和运行。通用的下载、离线、代理、全局安装、
输出和 `scheme` 参数见 [USER.md](USER.md)，不在这里重复。

## 1. 安装

```bash
phprt install greatsql@8.4
.phprt/greatsql-8.4.4-5/bin/mysqld --version
```

当前 catalog 的 8.4 线对应 8.4.4-5；安装树按 `.phprt/greatsql-<补丁>/` 区分。
GreatSQL 不生成项目入口，直接用安装树里的二进制。

默认把 OpenSSL、libaio、ncurses、zlib、zstd、ICU、libcurl 交给 phprt 的依赖构建；
boost、lz4、protobuf、rapidjson、editline、libfido2、libtirpc 用源码包内置版本。
LDAP / Kerberos / WebAuthn / PAM 认证插件和 NUMA / systemd 支持关闭，宿主不需要
对应的开发包。

默认来源写在 `recipes/bundles/greatsql/8.4.toml` 的 `[dep_sources]`。要换某个库的来源：

```bash
phprt install greatsql@8.4 --dep 'icu=source:managed'    # 链接 .phprt/opt 里构建的 ICU
phprt install greatsql@8.4 --dep 'icu=source:system'     # 交给 CMake 找宿主 ICU
phprt install greatsql@8.4 --dep 'zstd=source:managed'   # 用 phprt 构建的 zstd
phprt install greatsql@8.4 --dep 'lz4=source:managed'    # 用 phprt 构建的 lz4
phprt install greatsql@8.4 --dep 'lz4=source:system'     # 用宿主 lz4
phprt install greatsql@8.4 --dep 'rapidjson=source:managed'  # 用 phprt 装的 rapidjson 头文件
phprt install greatsql@8.4 --dep 'editline=source:managed'   # 用 phprt 构建的 libedit
phprt install greatsql@8.4 --dep 'editline=source:system'    # 用宿主 libedit
phprt install greatsql@8.4 --dep 'tirpc=source:managed'      # 用 phprt 构建的 libtirpc
```

各槽允许的来源：

| 槽 | 允许的来源 |
| --- | --- |
| openssl | managed / system |
| zlib、zstd、icu、libcurl | bundled / managed / system |
| lz4、rapidjson、editline、tirpc | bundled / managed / system |
| protobuf | bundled / system |
| libaio、ncurses | managed（参数编在 CFLAGS / LDFLAGS 里） |

非 managed 时不生成构建节点，也不下载 / 解压对应源码包；`-DWITH_*` 参数由产品
recipe 按来源给出。版本线只对 managed 有意义。

rapidjson 的 managed 版本是源码包内置的 master 快照（`1.1.0-06d58b9e`），不是
1.1.0 tag；正式 1.1.0 缺少 `std::regex` 修复，CMake 的
`HAVE_RAPIDJSON_WITH_STD_REGEX` 检查会失败。

libcurl 的默认 feature（`ssl` / `nghttp2` / `zlib` / `libidn2`）是 managed-only 的
消费边。切到 `--dep 'libcurl=source:managed'` 时，zlib 也必须是 managed，否则会报
`dep:libcurl feature zlib（managed）… 只接受 managed`；一起写
`--dep 'libcurl=source:managed;zlib=source:managed'` 即可。

MySQL 的 `INSTALL_LAYOUT=STANDALONE` 会把 OpenSSL 的 `.so` 装进安装树的
`lib/private/`；这些库由产品自管（`runtime.self_managed = ["openssl"]`），phprt
不再复制一份到 `lib/phprt/`。libaio / ncurses / zlib / zstd / ICU / libcurl，
以及切到 managed 的 lz4、editline，由 phprt 构建，收进 `lib/phprt/`。二进制用
`$ORIGIN` rpath 查找，不需要设置 `LD_LIBRARY_PATH`。

MySQL 的 `cmake/zlib.cmake`、`cmake/zstd.cmake`、`cmake/lz4.cmake`、
`cmake/rapidjson.cmake`、`cmake/readline.cmake` 只认 `bundled` / `system`，所以
managed 在 configure 里写成 `-DWITH_ZLIB=system` + `-DZLIB_ROOT=<前缀>`、
`-DWITH_ZSTD=system` + `-DCMAKE_PREFIX_PATH=<前缀>`、`-DWITH_LZ4=system` +
`-DLZ4_INCLUDE_DIR=<前缀>/include` + `-DLZ4_SYSTEM_LIBRARY=<前缀>/lib/liblz4.so`、
`-DWITH_RAPIDJSON=system` + `-DPATH_TO_RAPIDJSON=<前缀>/include`、
`-DWITH_EDITLINE=system` + `-DFOUND_EDITLINE_READLINE=<前缀>/include` +
`-DEDITLINE_LIBRARY=<前缀>/lib/libedit.so`；直接给 `-DWITH_*=路径` 会报
`WITH_ZLIB must be bundled or system`。ICU / libcurl / OpenSSL 的 CMake 模块
接受路径，继续按 `-DWITH_*=路径` 传。

tirpc 的 `cmake/rpc.cmake` 走 pkg-config：managed 只写
`-DWITH_TIRPC=system`，`libtirpc.pc` 由 phprt 的 `PKG_CONFIG_PATH` 提供，不需要
额外的 `-D` 变量。

## 2. 初始化数据目录

```bash
TREE=$PWD/.phprt/greatsql-8.4.4-5
mkdir -p var/greatsql

$TREE/bin/mysqld --no-defaults \
  --basedir="$TREE" \
  --datadir="$PWD/var/greatsql" \
  --initialize-insecure
```

`--initialize-insecure` 给 `root` 建空密码，只适合本地开发；需要随机初始密码时去掉
`-insecure`，密码会打印在数据目录的 error log 里。

## 3. 启动

```bash
$TREE/bin/mysqld --no-defaults \
  --basedir="$TREE" \
  --datadir="$PWD/var/greatsql" \
  --socket="$PWD/var/greatsql.sock" \
  --pid-file="$PWD/var/greatsql.pid" \
  --log-error="$PWD/var/greatsql.err" \
  --port=3306 &
```

等 socket 出现后再连接：

```bash
while [ ! -S "$PWD/var/greatsql.sock" ]; do sleep 1; done
```

## 4. 连接

```bash
$TREE/bin/mysql --no-defaults -uroot --socket="$PWD/var/greatsql.sock" \
  -e 'SELECT VERSION(), @@version_comment;'
```

## 5. 停止

```bash
$TREE/bin/mysqladmin --no-defaults -uroot --socket="$PWD/var/greatsql.sock" shutdown
```

## 6. 用 my.cnf

phprt 不写默认 `my.cnf`。把配置放在任意位置，用 `--defaults-file` 指定：

```ini
[mysqld]
basedir=/path/to/.phprt/greatsql-8.4.4-5
datadir=/path/to/var/greatsql
socket=/path/to/var/greatsql.sock
pid-file=/path/to/var/greatsql.pid
log-error=/path/to/var/greatsql.err
port=3306
```

```bash
$TREE/bin/mysqld --defaults-file="$PWD/my.cnf"
```

## 7. 构建时关掉的功能

为了不依赖宿主或镜像里额外的开发包，这套 recipe 关掉了以下上游选项：

| 选项 | 原因 |
| --- | --- |
| `WITH_NDB=OFF` | NDB Cluster，单独产品 |
| `WITH_AUTHENTICATION_LDAP=OFF`、`WITH_PERCONA_AUTHENTICATION_LDAP=OFF`、`WITH_AUTHENTICATION_KERBEROS=OFF`、`WITH_AUTHENTICATION_WEBAUTHN=OFF`、`WITH_PAM=OFF` | 需要 openldap / krb5 / libudev / pam 开发包 |
| `WITH_NUMA=OFF`、`WITH_SYSTEMD=OFF` | 需要 numactl / systemd 开发包 |
| `WITH_UUID_VX_UDF=OFF` | 组件固定链接 `-latomic`，镜像里不一定有 libatomic 运行时 |

`WITH_ROCKSDB` 是产品 feature，默认关闭（未选中时生成 `-DWITH_ROCKSDB=OFF`），
需要 MyRocks 时显式打开：

```bash
phprt install greatsql@8.4 --feature rocksdb          # 精确集合：只开 rocksdb
phprt install greatsql@8.4 --feature '...,rocksdb'    # 在 bundle 默认集合上追加
```

选中后只生成 `-DWITH_ROCKSDB=ON`，产物 `lib/plugin/ha_rocksdb.so` 和 `bin/mysqld`
在同一次构建里装进同一棵安装树。插件不会自动加载，首次使用时执行一次：

```sql
INSTALL PLUGIN rocksdb SONAME 'ha_rocksdb.so';
SHOW ENGINES;
```

`SHOW ENGINES` 里出现 `ROCKSDB` 即已启用；也可以在启动参数里写
`--plugin-load-add=rocksdb=ha_rocksdb.so`。

`WITH_ROUTER` 也是产品 feature，默认关闭（未选中时生成 `-DWITH_ROUTER=OFF`），
需要 MySQL Router 时显式打开：

```bash
phprt install greatsql@8.4 --feature '...,router'
phprt install greatsql@8.4 --feature '...,rocksdb,router'   # 和 RocksDB 一起开
```

选中后只生成 `-DWITH_ROUTER=ON`，同一次构建产出 `bin/mysqlrouter`、
`bin/mysqlrouter_keyring`，以及 `lib/mysqlrouter/` 下的插件和私有库。安装完成后
会自动执行 `bin/mysqlrouter --version` 验证入口可运行：

```bash
.phprt/greatsql-8.4.4-5/bin/mysqlrouter --version
```

源码包内置的 boost、protobuf、libfido2 默认仍然启用，不需要宿主提供；
lz4、rapidjson、editline 和 tirpc 也默认用源码包内置版本，可以用
`--dep '<槽>=source:managed'` 改成 phprt 构建。zlib / zstd / ICU / libcurl 默认用
phprt 构建，可以用 `--dep '<槽>=source:...'` 切到 bundled 或 system；OpenSSL
默认也是 phprt 构建，只支持 managed / system。

### 全部 feature 一起开

当前只有 `rocksdb` 和 `router` 两个产品 feature。一次命令全部打开：

```bash
phprt install greatsql@8.4 --feature '...,rocksdb,router'
```

两个开关进同一轮 configure / make / install，产物落在同一棵安装树。装完直接检查：

```bash
TREE=.phprt/greatsql-8.4.4-5
"$TREE/bin/mysqld" --version
"$TREE/bin/mysqlrouter" --version
ls "$TREE/lib/plugin/ha_rocksdb.so"
phprt list greatsql@8.4          # rocksdb / router 的 current 都是 on
```

`...` 是 bundle 默认集合（当前为空），也可以写精确集合 `--feature rocksdb,router`。
RocksDB 插件仍需首次 `INSTALL PLUGIN`，见本节前面；Router 的启动和配置见 MySQL
Router 自带的文档。

