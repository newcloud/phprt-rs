# GreatSQL 手册

> 迁移说明：GreatSQL 8.4 已迁到 `packages/product/greatsql/`、`packages/dep/` 与
> `bundles/product/greatsql/greatsql@8.4.toml`；事实来源都在 `packages/` 与 `bundles/`，旧的
> `recipes/` 迁移前文件已归档为本地 `old_recipes/`，不进入 Git、不参与加载。迁移边界见 [../design/PACKAGE-MIGRATION.md](../design/PACKAGE-MIGRATION.md)。

这篇只写 GreatSQL 专用的安装、初始化和运行。通用的下载、离线、代理、全局安装、
输出和 `scheme` 参数见 [USER.md](USER.md)，不在这里重复。

## 1. 安装

```bash
phprt install greatsql@8.4
.phprt/greatsql-8.4.4-5/bin/mysqld --version
```

当前 catalog 的 8.4 线对应 8.4.4-5；安装树按 `.phprt/greatsql-<补丁>/` 区分。
默认 Tag `greatsql` 的 State、构建根和锁沿用 `.phprt/greatsql-8.4/`、
`.phprt/build/build-greatsql@8.4/`、`product-greatsql@8.4.lock`。
GreatSQL 不生成项目入口，直接用安装树里的二进制。

默认把 OpenSSL、libaio、ncurses、zlib、zstd、ICU、libcurl 交给 phprt 的依赖构建；
另外构建 jemalloc 5.4 基础依赖并开启其 `prof` feature（当前 `mysqld` 尚未链接
jemalloc）。boost、lz4、protobuf、rapidjson、editline、libfido2、libtirpc 用源码包
内置版本。LDAP / Kerberos / WebAuthn / PAM 认证插件和 NUMA 支持关闭，宿主不需要
对应的开发包；systemd 支持是默认关闭的产品 feature，启用时需要宿主提供
pkg-config 模块 `systemd`（Fedora / RHEL 安装 `systemd-devel`）。

默认来源写在 `bundles/product/greatsql/greatsql@8.4.toml` 的 `[dep_sources]`。要换某个库的来源：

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
phprt install greatsql@8.4 --dep 'protobuf=source:managed' # 用 phprt 构建的 protobuf（abseil 默认 static）
phprt install greatsql@8.4 --dep 'protobuf=source:managed' --dep 'abseil=variant:shared' # 用 shared abseil
```

各槽允许的来源：

| 槽 | 允许的来源 |
| --- | --- |
| openssl | managed / system |
| zlib、zstd、icu、libcurl | bundled / managed / system |
| lz4、rapidjson、editline、tirpc、protobuf | bundled / managed / system |
| libaio、ncurses | managed（参数编在 CFLAGS / LDFLAGS 里） |

protobuf、lz4 等依赖槽保持与依赖库同名的逻辑名（`protobuf`、`lz4`）；同名 PHP 扩展组件
使用带产品限定的组件身份和独立源码段（`php-protobuf`、`php-lz4`），与依赖槽互不覆盖。
managed 用 24.4，和源码包内置的 protobuf
同版本；24 起 protobuf 实现依赖 abseil，managed 会连带构建 phprt 的 abseil
（20230802.1）。8.4 bundle 默认把 abseil 构建成 static（`[dep_options.abseil."20230802"] variant =
"static"`），静态链进 `libprotobuf*.so`，不向安装树复制 85 个 `libabsl_*.so`；
需要 shared abseil 时用 `--dep 'abseil=variant:shared'` 覆盖。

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
以及切到 managed 的 lz4、editline、tirpc、protobuf，由 phprt 构建，收进
`lib/phprt/`；managed protobuf 的 abseil 默认 static，内联在 `libprotobuf*.so`
里，只有显式 `--dep 'abseil=variant:shared'` 时其 `libabsl_*.so` 才会单独收进
`lib/phprt/`。二进制用 `$ORIGIN` rpath 查找，不需要设置 `LD_LIBRARY_PATH`。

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
额外的 `-D` 变量。`pkg-config` 已写进产品的 `tools`，build image 里缺这个命令时
phprt 会自动安装（Debian 基础镜像默认不带）。

protobuf 的 `cmake/protobuf.cmake` 同样只认 `bundled` / `system`；system 走
`FIND_PACKAGE(Protobuf)`，managed 除了 `-DWITH_PROTOBUF=system` 还要把每一份都写成
缓存变量：`-DProtobuf_INCLUDE_DIR=<前缀>/include`、
`-DProtobuf_LIBRARY=<前缀>/lib/libprotobuf.so`、
`-DProtobuf_LITE_LIBRARY=<前缀>/lib/libprotobuf-lite.so`、
`-DProtobuf_PROTOC_LIBRARY=<前缀>/lib/libprotoc.so`、
`-DProtobuf_PROTOC_EXECUTABLE=<前缀>/bin/protoc`。FindProtobuf 对已定义的缓存变量
不再搜索，也会校验 protoc 和库的版本一致。protobuf 24 的 abseil 默认按 bundle 的
static 变体内联进 `libprotobuf*.so`，运行时 `DT_NEEDED` 里没有 `libabsl_*`；如果
显式 `--dep 'abseil=variant:shared'`，`libprotobuf*.so` 会 `DT_NEEDED` 一堆
`libabsl_*.so`，MySQL 用 `FIND_LIBRARY_DEPENDENCIES`（ldd）把它们带进
`ext::libprotobuf` 的链接闭包，但只留库名（`-lprotobuf` / `-labsl_*`）。因此
managed 给 `-DCMAKE_{EXE,SHARED,MODULE}_LINKER_FLAGS_RELWITHDEBINFO` 补
`-L<protobuf 前缀>/lib -L<abseil 前缀>/lib`：shared abseil 下不补会先撞上宿主的
旧 protobuf。static abseil 时 `libprotobuf*.so` 不再 `DT_NEEDED` 任何
`libabsl_*`，而 protobuf 头文件里的 inline 代码仍在消费方（如
`xprotocol_plugin` 的 `CallOnce`）引用 absl 符号；因此 protobuf 的 shared
变体关闭 protobuf 的 linker version script（`protobuf_HAVE_LD_VERSION_SCRIPT=OFF`），
让静态链入的 absl 符号从 `libprotobuf*.so` 导出，消费方照常通过 ldd 收集到的
`-lprotobuf` 就能解析。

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
| `WITH_NUMA=OFF` | 需要 numactl 开发包 |
| `WITH_UUID_VX_UDF=OFF` | 组件固定链接 `-latomic`，镜像里不一定有 libatomic 运行时 |

`WITH_SYSTEMD` 是产品 feature，默认关闭（未选中时生成 `-DWITH_SYSTEMD=OFF`），
需要安装 systemd unit / tmpfiles 时显式打开：

```bash
phprt install greatsql@8.4 --feature systemd
```

启用时使用宿主 pkg-config 的 `systemd` 模块，feature 会检查
`pkg-config --exists systemd`，缺包时提示安装 `systemd-devel`。安装树会多出
`bin/mysqld_pre_systemd`、`usr/lib/systemd/system/mysqld.service`、
`usr/lib/systemd/system/mysqld@.service`、`usr/lib/tmpfiles.d/mysql.conf`；
同时上游不再安装 `bin/mysqld_multi`、`support-files/mysql.server` 和
`support-files/mysqld_multi.server`。

`WITH_ROCKSDB` 是产品 feature，默认关闭（未选中时生成 `-DWITH_ROCKSDB=OFF`），
需要 MyRocks 时显式打开：

```bash
phprt install greatsql@8.4 --feature rocksdb          # 在 bundle 默认集合上追加
phprt install greatsql@8.4 --feature=-*,rocksdb       # 精确集合：只开 rocksdb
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
phprt install greatsql@8.4 --feature router
phprt install greatsql@8.4 --feature rocksdb,router   # 和 RocksDB 一起开
```

选中后只生成 `-DWITH_ROUTER=ON`，同一次构建产出 `bin/mysqlrouter`、
`bin/mysqlrouter_keyring`，以及 `lib/mysqlrouter/` 下的插件和私有库。安装完成后
会自动执行 `bin/mysqlrouter --version` 验证入口可运行：

```bash
.phprt/greatsql-8.4.4-5/bin/mysqlrouter --version
```

源码包内置的 boost、libfido2 默认仍然启用，没有 managed 方案，不需要宿主提供；
lz4、rapidjson、editline、tirpc 和 protobuf 也默认用源码包内置版本，可以用
`--dep '<槽>=source:managed'` 改成 phprt 构建。zlib / zstd / ICU / libcurl 默认用
phprt 构建，可以用 `--dep '<槽>=source:...'` 切到 bundled 或 system；OpenSSL
默认也是 phprt 构建，只支持 managed / system。

### 全部 feature 一起开

当前有 `rocksdb`、`router` 和 `systemd` 三个产品 feature。一次命令全部打开：

```bash
phprt install greatsql@8.4 --feature rocksdb,router,systemd
```

三个开关进同一轮 configure / make / install，产物落在同一棵安装树。装完直接检查：

```bash
TREE=.phprt/greatsql-8.4.4-5
"$TREE/bin/mysqld" --version
"$TREE/bin/mysqlrouter" --version
ls "$TREE/lib/plugin/ha_rocksdb.so"
ls "$TREE/usr/lib/systemd/system/mysqld.service"
phprt show greatsql@8.4          # rocksdb / router / systemd 的 current 都是 on
```

生成的 unit 里带 `EnvironmentFile=-/etc/sysconfig/mysql`，可以在该文件或 unit
drop-in 里写 `LD_PRELOAD=/abs/path/libjemalloc.so` 来加载运行时 jemalloc；unit 的
`User=mysql` 需要对该路径有读取和目录穿越权限。

`--feature` 在 bundle 默认集合（当前为空）上加减；精确集合写 `--feature=-*,rocksdb,router,systemd`。
RocksDB 插件仍需首次 `INSTALL PLUGIN`，见本节前面；Router 的启动和配置见 MySQL
Router 自带的文档。

