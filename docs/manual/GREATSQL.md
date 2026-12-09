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

构建只把 OpenSSL、libaio 和 ncurses 交给 phprt 的依赖构建；boost、zlib、zstd、lz4、ICU、
protobuf、rapidjson、editline、libfido2 等用源码包内置版本。LDAP / Kerberos /
WebAuthn / PAM 认证插件和 NUMA / systemd 支持关闭，宿主不需要对应的开发包。

MySQL 的 `INSTALL_LAYOUT=STANDALONE` 会把 OpenSSL 的 `.so` 装进安装树的
`lib/private/`；这些库由产品自管（`runtime.self_managed = ["openssl"]`），phprt
不再复制一份到 `lib/phprt/`。libaio / ncurses 仍收进 `lib/phprt/`。二进制用
`$ORIGIN` rpath 查找，不需要设置 `LD_LIBRARY_PATH`。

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
| `WITH_ROUTER=OFF` | MySQL Router 是独立产品，不是数据库本体 |
| `WITH_ROCKSDB=OFF` | MyRocks 引擎，默认不开 |
| `WITH_NDB=OFF` | NDB Cluster，单独产品 |
| `WITH_AUTHENTICATION_LDAP=OFF`、`WITH_PERCONA_AUTHENTICATION_LDAP=OFF`、`WITH_AUTHENTICATION_KERBEROS=OFF`、`WITH_AUTHENTICATION_WEBAUTHN=OFF`、`WITH_PAM=OFF` | 需要 openldap / krb5 / libudev / pam 开发包 |
| `WITH_NUMA=OFF`、`WITH_SYSTEMD=OFF` | 需要 numactl / systemd 开发包 |
| `WITH_UUID_VX_UDF=OFF` | 组件固定链接 `-latomic`，镜像里不一定有 libatomic 运行时 |

源码包内置的 boost、zlib、zstd、lz4、ICU、protobuf、rapidjson、editline、
libfido2、tirpc 仍然启用，不需要宿主提供。

