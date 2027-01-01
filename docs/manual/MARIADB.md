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
`libxcrypt` 4.5、`libedit` 3.1、`ncurses` 6.5。依赖库会复制到安装树的
`lib/phprt/`，二进制和插件通过 `$ORIGIN` rpath 查找；不需要设置
`LD_LIBRARY_PATH`。默认 Bundle 的 `[dep_sources]` 全部是 `managed`，目前没有
`bundled` / `system` 分支。

MariaDB 的 `cmake/libfmt.cmake` 只以 header-only 方式包含 `fmt/args.h`，所以
recipe 用 `-DWITH_LIBFMT=system` 加 `LIBFMT_INCLUDE_DIR` 指向 managed fmt，不触发
CMake 的 `ExternalProject` 在线下载。`pcre2` 用 `WITH_PCRE=system`，`zlib` 用
`WITH_ZLIB=system` 并让 libmariadb 共用同一份外部 zlib（`WITH_EXTERNAL_ZLIB=ON`）。

当前是**核心产品**，只构建服务端和基础客户端，没有产品 feature。为了避免宿主开发
包和大体积源码进入构建，以下能力显式关闭：

| 关闭项 | 说明 |
| --- | --- |
| `WITH_WSREP=OFF` | Galera / WSREP 兼容层 |
| `WITH_EMBEDDED_SERVER=OFF` | 嵌入式服务器 |
| `WITH_UNIT_TESTS=OFF` | MTR 和单元测试 |
| `WITH_MARIABACKUP=NO` | 物理备份工具（源码不依赖 libarchive，后续可单独作为 feature） |
| `WITH_SYSTEMD=no` | systemd unit 和 sd_notify 集成（核心不探测宿主 libsystemd） |
| `WITH_NUMA=OFF`、`WITH_SAFEMALLOC=OFF`、`ENABLE_DTRACE=OFF` | 去掉宿主 NUMA、调试和 DTrace 依赖 |
| `CLIENT_PLUGIN_ZSTD=OFF` | 客户端 zstd 压缩插件（核心不带 zstd 依赖） |
| `PLUGIN_COLUMNSTORE`、`PLUGIN_ROCKSDB`、`PLUGIN_MROONGA`、`PLUGIN_CONNECT`、`PLUGIN_OQGRAPH`、`PLUGIN_SPHINX`、`PLUGIN_SPIDER`、`PLUGIN_DUCKDB`、`PLUGIN_S3`、`PLUGIN_VIDEX`（仅 12.3） | 可选存储引擎/插件 |
| `PLUGIN_AUTH_PAM`、`PLUGIN_AUTH_PAM_V1`、`PLUGIN_AUTH_GSSAPI`、`PLUGIN_CRACKLIB_PASSWORD_CHECK`、`PLUGIN_AWS_KEY_MANAGEMENT`、`PLUGIN_HASHICORP_KEY_MANAGEMENT` | 需要 PAM / krb5 / cracklib / curl 等额外依赖的认证或密钥插件 |
| `PLUGIN_PROVIDER_LZ4`、`PLUGIN_PROVIDER_BZIP2`、`PLUGIN_PROVIDER_LZMA`、`PLUGIN_PROVIDER_LZO`、`PLUGIN_PROVIDER_SNAPPY` | 可选压缩 provider |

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

## 7. 后续 feature

核心产品通过后，systemd、jemalloc、mariabackup 及压缩 provider/其他存储引擎等
会按计划逐个作为产品 feature 加入；在实现前，`phprt install mariadb@11.4 --feature ...`
不存在对应 feature。设计依据和验证顺序见
[../plan/MARIADB-PRODUCT.md](../plan/MARIADB-PRODUCT.md)。
