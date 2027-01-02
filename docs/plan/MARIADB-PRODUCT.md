# MariaDB 产品（mariadb）接入方案

状态：Phase 0 / Phase 1 / Phase 2 核心产品已实现（2027-01-01）；Phase 3 的 `systemd`、`jemalloc`、`mariabackup`、四个压缩 provider feature（`provider-lz4` / `provider-bzip2` / `provider-lzma` / `provider-snappy`）、客户端 zstd 压缩插件 `client-zstd`、RocksDB 存储引擎 `rocksdb`、CONNECT 存储引擎 `connect`、Spider 存储引擎 `spider` 和 Mroonga 全文检索存储引擎 `mroonga` 已实现（2027-01-02），其余 feature 未实现。

本文计划给 phprtv3 增加 MariaDB 服务端产品，支持 `11.4` / `12.3` 两个 LTS 版本线。
开发顺序按当前决定：**先补全/确认依赖库并逐个验收，再添加 MariaDB 产品本体**。
当前核心产品已落地在 `packages/product/mariadb/` 与 `bundles/product/mariadb/`；
systemd、jemalloc、mariabackup、压缩 provider、客户端 zstd、RocksDB、CONNECT、Spider、Mroonga 及可选插件按本文 Phase 3 逐个接入。
配置先参考 `source/get_and_extract.sh mariadb` 下载并解压的 Fedora 43 spec，但 target
版本是 11.4 / 12.3，落地前必须按对应版本源码复核差异。

落地后需要同步：`docs/manual/MARIADB.md`（新增）、`docs/manual/README.md`、
`packages/product/mariadb/`、`bundles/product/mariadb/`、`packages/product/mariadb/share/`；
如有新的依赖库，还要同步对应 `packages/dep/` 和 `docs/README.md` 的方案状态。

## 1. 目标与版本

### 目标

- 新增产品名 `mariadb`，两个系列：`11.4`、`12.3`。
- 通过 phprt 从源码构建安装 MariaDB 服务端和必要客户端，安装树可独立运行：
  `mariadbd`、`mariadb`、`mariadb-admin`、`mariadb-install-db` 等（最终以 11.4/12.3
  实际安装结果为准）。
- 复用 phprt 现有依赖体系和 `product-local` 运行库布局，不依赖宿主 MariaDB 开发包。
- 支持 `plan` / `install` / `show` / `update` / `--lock` / 离线构建。
- 不在第一阶段默认启用 Galera、RocksDB、Mroonga、CONNECT 等重依赖插件；这些留作后续
  feature 或明确忽略。

### 版本与源码候选

通过 `https://downloads.mariadb.org/rest-api/mariadb/` 查询，当前 LTS 线为：

| 系列 | 最新补丁 | 发布日期 | EOL | sha256（MariaDB REST API） |
| --- | --- | --- | --- | --- |
| `11.4` | `11.4.14` | 2026-11-16 | 2029-05-29 | `5295025835da449871518606f50c1134047df978e43939e4553737dd078e1261` |
| `12.3` | `12.3.4` | 2026-11-16 | 2029-06-12 | `75aae4d48df905734e24a85b955bbcdc43f4b122b450bc4ad2bc92f5d1ac578d` |

源码当前候选地址：

```text
https://downloads.mariadb.org/rest-api/mariadb/11.4.14/mariadb-11.4.14.tar.gz
https://downloads.mariadb.org/rest-api/mariadb/12.3.4/mariadb-12.3.4.tar.gz
```

这两个地址会 302 到镜像站（当前到 `mirrors.tuna.tsinghua.edu.cn`），
`archive.mariadb.org` 也会跳转。按 [ADD-RECIPE.md](../design/ADD-RECIPE.md) 的跳转
规则，`source.toml` 落地前要再确认一个稳定、不随单次镜像变化的最终地址，不能把
某个临时镜像写死。

## 2. 参考：Fedora 43 `mariadb10.11` spec

执行：

```bash
cd /home/z/testphp/source
./get_and_extract.sh mariadb
```

实际下载的是 Fedora 43 的 `mariadb10.11-10.11.18-2.fc43.src.rpm`，解压目录为：

```text
/home/z/testphp/source/mariadb10.11-10.11.18-2.fc43.src/
├── mariadb10.11.spec
├── my.cnf.in
├── mysql.service.in
├── mysql@.service.in
├── mariadb.tmpfiles.d.in
├── mariadb-*.patch
└── mariadb-10.11.18.tar.gz
```

注意：**spec 是 10.11.18，不是目标 11.4/12.3**。它用来提供 Fedora 打包配置的
对照；11.4/12.3 的选项名、默认值、补丁和插件清单要在 Phase 0 对照对应源码确认。

### 2.1 spec 中的 CMake 配置基线

`mariadb10.11.spec:980-1048` 的主要配置：

- 基础：
  - `-DBUILD_CONFIG=mysql_release`
  - `-DFEATURE_SET=community`
  - `-DCMAKE_POLICY_VERSION_MINIMUM=3.5`
  - `-DINSTALL_LAYOUT=RPM`（phprt 安装布局候选改为 `STANDALONE`，需按源码确认）
  - `-DDAEMON_NAME=mariadb`、`-DDAEMON_NO_PREFIX=mariadb`
  - `-DNICE_PROJECT_NAME=MariaDB`
  - `-DENABLED_LOCAL_INFILE=ON`
  - `-DSECURITY_HARDENED=OFF`（Fedora 使用自己的发行版 hardening flags）
- 依赖相关：
  - `-DWITH_SSL=system`（spec 用宿主 OpenSSL；phprt 候选 `{dep:openssl}` 路径）
  - `-DWITH_ZLIB=system`
  - `-DWITH_PCRE=system`（上游默认 bundled，Fedora 要求系统 PCRE2 >= 10.34）
  - `-DWITH_LIBFMT=system`（Fedora 41+ 使用系统 fmt；旧 RHEL 用 bundled）
  - `-DPLUGIN_PROVIDER_LZ4`、`PLUGIN_PROVIDER_BZIP2`、`PLUGIN_PROVIDER_LZMA` 等按
    配置启用（`DYNAMIC` 或 `NO`）
  - `-DWITH_ROCKSDB_LZ4` / `WITH_ROCKSDB_BZip2` 与压缩 provider 配套
- 功能/插件相关：
  - `-DWITH_WSREP=ON/OFF`、`-DWITH_INNODB_DISALLOW_WRITES=ON/OFF`
  - `-DWITH_EMBEDDED_SERVER=ON/OFF`
  - `-DWITH_MARIABACKUP=ON/NO`
  - `-DWITH_UNIT_TESTS=ON/NO`
  - `-DCONC_WITH_SSL=ON/NO`
  - `-DPLUGIN_MROONGA`、`-DPLUGIN_OQGRAPH`、`-DPLUGIN_ROCKSDB`、`-DPLUGIN_SPHINX`、
    `-DPLUGIN_CONNECT`、`-DPLUGIN_S3`、`-DPLUGIN_AUTH_GSSAPI`、`-DPLUGIN_AUTH_PAM`、
    `-DPLUGIN_CRACKLIB_PASSWORD_CHECK`、`-DPLUGIN_COLUMNSTORE=NO`、
    `-DPLUGIN_CLIENT_ED25519=OFF`、`-DPLUGIN_CACHING_SHA2_PASSWORD`、
    `-DPLUGIN_AWS_KEY_MANAGEMENT=OFF`、`-DPLUGIN_HASHICORP_KEY_MANAGEMENT`、
    `-DCONNECT_WITH_MONGO=OFF`、`-DCONNECT_WITH_JDBC=OFF`
- Fedora 构建开启 `ENABLE_DTRACE=ON`（需要 systemtap-sdt）；phprt 初期候选关闭。

### 2.2 spec 的依赖清单与 phprt 现有库对照

从 `mariadb10.11.spec:277-356`、各插件 `%package` 的 `BuildRequires` 提取：

| Fedora BuildRequires | 用途 | phprt 现状 / 候选 |
| --- | --- | --- |
| `openssl-devel` | SSL/TLS | 已有 `packages/dep/openssl`（3.5） |
| `zlib-devel` | zlib | 已有 `zlib-ng-compat`（2.3） |
| `libzstd-devel` | libmariadb 客户端 zstd 压缩插件（RocksDB 也用到） | 已有 `zstd`（1.6）；11.4/12.3 服务端核心不直接依赖，初期可关客户端 zstd 插件或按需保留 |
| `lz4-devel` | LZ4 provider 插件（RocksDB 也用到） | 已有 `lz4`（1.10）；初期关闭 `PLUGIN_PROVIDER_LZ4` 就不需要 |
| `bzip2-devel` | bzip2 provider 插件 | 已有 `bzip2`；初期关闭 provider 就不需要 |
| `xz-devel` | LZMA provider 插件 | 已有 `xz`；初期关闭 provider 就不需要 |
| `snappy-devel` | Snappy provider 插件（RocksDB 也用到） | 已有 `snappy`；11.4/12.3 的 InnoDB snappy 被 `mysql_release.cmake` 强制 OFF，初期关闭 provider 就不需要 |
| `lzo-devel` | LZO provider 插件 | **phprt 没有**；源码找不到库时跳过，初期显式 `PLUGIN_PROVIDER_LZO=NO`，不新增 |
| `pcre2-devel >= 10.34` | PCRE2 | 已有 `pcre2`（10.49）；11.4/12.3 源码 bundled 版本正好是 10.49（见第 3 节） |
| `libaio-devel` | Linux AIO | 已有 `libaio`（0.3） |
| `liburing`（源码 `FIND_PACKAGE(URING)`） | io_uring AIO | 已有 `liburing`（2.15）；Linux 要求 `liburing` 或 `libaio` 至少有一个，两者都找到时会都编进 tpool |
| `libedit-devel` | 客户端行编辑 | 已有 `libedit`（3.1），依赖 `ncurses` |
| `ncurses-devel` | 终端 / libedit 依赖 | 已有 `ncurses`（6.5 / 6.6） |
| `libxcrypt-devel` | `crypt()` / `crypt.h` 检查（`configure.cmake:123,180,331`） | 已有 `libxcrypt`（4.5）；要确保链接和头文件取自 managed 前缀，不能落到宿主 libcrypt |
| `fmt-devel >= 11.0.2-2` | `cmake/libfmt.cmake` 的 fmt（`FMT_HEADER_ONLY`） | **已补** `packages/dep/fmt`（11 线，11.2.0），runtime-lib shared/static 验收通过；11.4/12.3 的 system 探测只检查能否编译运行 `<fmt/args.h>` 示例，不检查版本号 |
| `libarchive-devel` | Fedora `mariadb-backup` 子包打包依赖 | 11.4/12.3 `extra/mariabackup` 源码不引用 libarchive；**不需要新增**，`libarchive` 已不是依赖（见第 3 节） |
| `bison >= 2.4`、`bison-devel` | SQL parser 生成 | 发布 tar 包不带 `sql_yacc.cc` 等生成文件，**bison 必需**；宿主已有 bison 3.8.2，仓库暂无 `packages/tools/bison`（见第 3 节） |
| `python3`、`perl`、`pkgconf`、`cmake`、`make`、`gcc/g++` | 构建工具 | 需要 cmake/make/pkg-config/C/C++；Python3 只在 libmariadb `WITH_DOCS=ON` 时用到（默认 OFF）；MTR 的 perl 套件随 `WITH_UNIT_TESTS=OFF` 关闭 |
| `krb5-devel`、`pam-devel`、`libxml2-devel`、`curl-devel`、`boost-devel`、`Judy-devel`、`cracklib-devel`、`libsphinxclient-devel`、`selinux-policy-devel`、`systemtap-sdt*` | GSSAPI/PAM/CONNECT/S3/OQGraph/cracklib/Sphinx/SELinux/DTrace | 初期全部不启用对应插件；不进入依赖闭包 |

### 2.3 从 spec 和 10.11 源码确认的行为

- `mariadb10.11.spec:1119-1125` 使用下游的 `mariadb.service` / `mariadb@.service`
  和 `mariadb-prepare-db-dir`、`mariadb-check-socket`、`mariadb-check-upgrade` 等脚本；
  同时删除上游自带的 systemd 文件，再安装发行版自己的 unit / tmpfiles / sysusers。
- 10.11 源码自带 `support-files/mariadb.service.in`、`mariadb@.service.in`、
  `mariadb@.socket.in`，以及 `cmake/systemd.cmake`。
- `cmake/systemd.cmake` 的 `WITH_SYSTEMD` 支持 `auto` / `yes` / `no`；开启时需要
  `libsystemd`（或旧 `libsystemd-daemon`）的 pkg-config、`systemd/sd-daemon.h`、
  `sd_notify` 等。和 GreatSQL 的 `systemd` pkg-config 检查不同，MariaDB 应检查
  `libsystemd`，Phase 2 若做 systemd feature 需要给 `packages/tools/pkg-config` 补
  `libsystemd` 检查。
- `cmake/libfmt.cmake` 的 `WITH_LIBFMT=bundled` 通过 `ExternalProject_Add` 下载
  `fmt-11.0.2.zip`；离线构建不能依赖这个在线下载，必须优先补 phprt 的 `fmt` 依赖并
  使用 `WITH_LIBFMT=system`（或明确提供本地源码，但先按依赖库方案处理）。注意 10.11
  的 bundled 版本与 11.4/12.3 不同：11.4/12.3 对现代 GCC 改下载 `fmt-12.2.0.zip`
  （`cmake/libfmt.cmake:16-19`），但 system 探测本身不检查版本号，实测见第 3 节。
- `cmake/pcre.cmake` 的 `WITH_PCRE=system` 需要 pcre2-8；`cmake/ssl.cmake` 支持
  `WITH_SSL=<自定义前缀>`；`cmake/readline.cmake` 的 `WITH_READLINE=OFF` 会尝试系统
  readline / libedit，需要确认 phprt 的 libedit 前缀如何传入（缓存变量或 pkg-config）。
- 10.11 源码有 `cmake/jemalloc.cmake`（`WITH_JEMALLOC=auto/yes/no/static`，检查
  `malloc_stats_print`）和 `cmake/build_configurations/mysql_release.cmake` 中的
  `WITH_JEMALLOC static` 设置，但顶层 CMakeLists 中未直接看到 `CHECK_JEMALLOC` 调用；
  11.4/12.3 实测确认该宏仍是死代码（见第 3 节），`WITH_JEMALLOC` 不会真正链接
  jemalloc，运行时 jemalloc 由 `guess_malloc_library()` 通过 dlsym 探测。
- MariaDB 官方文档推荐 Linux x86_64 高流量 MariaDB 使用 jemalloc，提供两种方式：
  - 构建时 `-DCMAKE_EXE_LINKER_FLAGS='-ljemalloc'`（或替换为 `CMAKE_EXE_LINKER_FLAGS`
    中已有参数，不能覆盖其他链接参数）；
  - 运行时 `LD_PRELOAD=...`，systemd 用 drop-in/`Environment="LD_PRELOAD=..."`；
  - 运行时用 `SHOW GLOBAL VARIABLES LIKE 'version_malloc_library'` 验证（值应显示
    `jemalloc ...` 或 `system`；这是比只看 maps 更直接的验收方式）。
- Fedora 10.11 spec 自带补丁（`mariadb-logrotate.patch`、`mariadb-scripts.patch`、
  `mariadb-ownsetup.patch`、`mariadb-libfmt.patch`、`mariadb-mtr.patch`、
  `mark-RISC-V64-as-64-bit-architecture.patch` 等）用于发行版路径、测试、RISC-V 等，
  phprt 不照搬；只在 11.4/12.3 实际构建出现问题时按源码判断是否需要类似 `prepare`。

### 2.4 Spack 参考（2027-01-01 查询）

来源：<https://raw.githubusercontent.com/spack/spack-packages/develop/repos/spack_repo/builtin/packages/mariadb/package.py>

Spack 当前 `mariadb` package 只列了 `13.1.2` 和 `11.8.10` 两个当前版本，旧版本
（`12.1.1`、`11.8.3`、`11.3.2`、10.x 等）标了 `deprecated=True`。这和本方案的
`11.4` / `12.3` 两个 LTS 线不同，可能是 Spack 追最新 rolling/维护线而不是按 EOL
LTS 线；版本选择需要确认，不能因为 Spack 没列就否定 11.4/12.3。

Spack 的依赖和构建参数：

- 无条件/按平台的依赖：
  - `jemalloc`
  - Linux：`libaio`
  - `libedit`、`ncurses`、`libevent`（`+nonblocking`，默认开）
  - `zlib-api`、`curl`、`libxml2`、`lz4`、`openssl`、`krb5`
  - `libzmq`、`msgpack-c`、`Boost.with_default_variants`
  - 构建工具：`cmake`、`diffutils`、`pkgconfig`、`bison`
  - `fmt@11:`（`@11:`）；旧版本 `@:10` 用 `fmt@:8`
  - `snappy+shared`、`pcre2` 只在 `@11.8.3:` 条件依赖
- Spack 的 `cmake_args()` 只显式传了两个参数：
  - `-DENABLE_DTRACE=OFF`
  - `-DLIBFMT=system`（实际变量为 `WITH_LIBFMT=system`）
  其余依赖靠 CMake 自动探测或默认开关；对 10.2.8～10.4.12 的旧版本才打一个
  connector-c/CMake 3.20 补丁，11.4/12.3 不需要照搬。
- Spack 没有 systemd unit 集成；`jemalloc` 在 package.py 里是无条件依赖，但没有显式
  `WITH_JEMALLOC` 或链接参数，不能据此断定 MariaDB 自动链接了 jemalloc，仍需在
  11.4/12.3 的实际 CMake 输出和二进制里验证。

对照 phprt 现状：

| Spack 依赖 | phprt 现状 | 对本方案的处理 |
| --- | --- | --- |
| `fmt@11:` | 缺 | 与 Fedora spec 一致，Phase 1 优先新增 `fmt@11` |
| `libevent` | 缺 | 对应 Spack `nonblocking` 默认变体；第一阶段先确认 MariaDB 是否必须启用 nonblocking，若不需要则不新增，或后续作为 feature 再补 |
| `libzmq`、`msgpack-c`、`Boost` | 缺 | 主要用于可选插件/引擎；第一阶段关闭对应插件就不进入依赖闭包，不照搬 Spack 的全量依赖 |
| `libxml2`、`curl`、`krb5`、`snappy`、`pcre2` | 已有 | 可按需复用；注意 Spack 对 `pcre2` / `snappy` 标了 `@11.8.3:` 条件，11.4 是否真正需要要按源码确认 |
| `libaio`、`libedit`、`ncurses`、`zlib-api`、`lz4`、`openssl` | 已有 | 可复用；`liburing` 也已有，按 Linux AIO 选择 |
| `jemalloc` | 已有 | Spack 无条件依赖 jemalloc；我们仍先按 `--runtime-lib jemalloc` + `LD_PRELOAD` 候选验证，是否改为构建期链接后续再定 |
| `bison`、`cmake`、`pkgconfig`、`diffutils` | 工具（宿主已有部分） | 在 Phase 0 核对是否需要生成 parser 以及是否需要补工具 recipe |

结论：Spack 印证 `fmt@11` 是必需依赖；但 Spack 为它自己的默认全功能构建拉了
Boost / libzmq / msgpack-c / libevent 等较多依赖。phprt 初期仍应优先“最小依赖 +
可选插件后置”，只把 MariaDB 核心和已确认启用的功能所需依赖纳入 Phase 1。

## 3. Phase 0 源码核对结果（11.4.14 / 12.3.4，2027-01-01）

已下载并解压两份目标源码，对照 Fedora 10.11 spec 与 Spack 逐项核对。两份源码的
`cmake` 结构和依赖选项基本一致，差异如下：

- 11.4 的默认 C++ 标准是 C++11（`CMakeLists.txt:82`），12.3 是 C++17
  （`CMakeLists.txt:83`）。
- 12.3 新增 `auth_parsec` 插件、`videx` 存储引擎和 `WITH_SBOM`
  （`CMakeLists.txt:603-606`，`mysql_release.cmake:89` 设 `SBOM_DEFAULT 1`）；
  tarball 自带 `cmake/submodule_info.cmake`，SBOM 生成走 `cmake/generate_sbom.cmake:132-136`
  的 include 分支，不需要 git/网络。
- `mysql_release.cmake` 中 12.3 的 `WITH_SAFEMALLOC`/`WITH_NUMA` 等行号比 11.4 后移 1-2 行，
  选项语义相同。

### 3.1 安装布局、二进制与 systemd 文件

- `-DINSTALL_LAYOUT=STANDALONE` 可用（`cmake/install_layout.cmake:98-102` 校验，
  `:109-133` 定义相对安装前缀的路径）：`bin/`（`INSTALL_BINDIR`、`INSTALL_SBINDIR`）、
  `lib/`、`lib/plugin/`、`include/mysql/`、`share/`、`support-files/`、
  `scripts/`、`data/`、`man/`、`docs/`；默认 socket 为 `/tmp/mysql.sock`
  （`:131`）。`INSTALL_MYSQLDATADIR` 为相对路径 `data`，最终 `MYSQL_DATADIR` 会展开为
  `${CMAKE_INSTALL_PREFIX}/data`（`CMakeLists.txt` 中 `DEFAULT_MYSQL_HOME`/`MYSQL_DATADIR`）。
- STANDALONE **没有** `INSTALL_SYSTEMD_UNITDIR`、`INSTALL_SYSTEMD_SYSUSERSDIR`、
  `INSTALL_SYSTEMD_TMPFILESDIR`、`INSTALL_SYSCONFDIR`、`INSTALL_SYSCONF2DIR` 的默认值
  （这些只在 RPM/DEB 段定义，见 `cmake/install_layout.cmake:140-209`）；
  `INSTALL_RUNDIR` 未设置时回退到 socket 所在目录（`:265-272`）。
- 开启 `HAVE_SYSTEMD` 时，上游会配置 unit 文件并安装到 `${inst_location}/systemd`
  （STANDALONE 下即 `<prefix>/support-files/systemd/`，`support-files/CMakeLists.txt:137-181`）；
  只有 `INSTALL_SYSTEMD_UNITDIR` 非空时才会额外安装到系统目录（`:175-204`）。
  sysusers/tmpfiles 只有对应 `INSTALL_SYSTEMD_*DIR` 非空且 `INSTALL_SYSTEMD_SYSUSERS` /
  `INSTALL_SYSTEMD_TMPUSERS` 或 `HAVE_SYSTEMD` 满足时才安装（`:210-228`）。
  因此 STANDALONE 产品树不会写到宿主 `/usr/lib/systemd/system`，systemd feature 需要
  在 `share/` 或产品树内说明 unit 位置与启用方式。
- 11.4 的 `support-files/mariadb.service.in` 在 `WITH_WSREP` 时仍带
  `galera_recovery` 调用与 `_WSREP_NEW_CLUSTER`；12.3 改为直接
  `ExecStart=@sbindir@/mariadbd $MYSQLD_OPTS`，`WITH_WSREP` 时额外安装
  `support-files/mariadb.service.d/galera.conf`（`support-files/CMakeLists.txt:156-165`）。
  两者在 `URING_FOUND` 时都会设置 `LimitMEMLOCK=524288`（`cmake/systemd.cmake:55-58`）。
- 服务端二进制名为 `mariadbd`（`sql/CMakeLists.txt:320` 11.4 / `:340` 12.3），客户端为
  `mariadb`、`mariadb-admin`、`mariadb-check`、`mariadb-dump`、`mariadb-import`、
  `mariadb-show`、`mariadb-binlog`、`mariadb-slap`、`mariadb-conv`、`mariadb-plugin`、
  `mariadb-upgrade` 等（`client/CMakeLists.txt:39-90`）。Unix 下
  `mariadb-install-db` 是由 `scripts/mysql_install_db.sh` 配置出的 shell 脚本，安装到
  `${INSTALL_SCRIPTDIR}`（STANDALONE 下是 `scripts/`，`scripts/CMakeLists.txt:217-225`），
  并创建 `mysql_install_db` 兼容链接；Phase 2 需要实测从 `<prefix>/scripts/` 调用时的
  basedir 行为（脚本用 `dirname $0` 推导 `basedir`，`mysql_install_db.sh:44-45`）。

### 3.2 CMake 选项和依赖探测实测

| 选项 / 源码位置 | 11.4/12.3 行为（源码依据） | Phase 2 核心建议 |
| --- | --- | --- |
| `INSTALL_LAYOUT` | `STANDALONE` 为 tarball 默认布局之一；路径相对前缀 | 用 `STANDALONE` |
| `BUILD_CONFIG=mysql_release` | else 分支把 `WITH_SSL`/`WITH_PCRE`/`WITH_ZLIB` 设为 `bundled`、`WITH_JEMALLOC=static`、`PLUGIN_AUTH_PAM=YES`，并设 `WITH_INNODB_SNAPPY=OFF`、`WITH_NUMA=0`（`mysql_release.cmake:130-153`，12.3 `:132-155`） | 显式覆盖 SSL/PCRE/ZLIB 为 system/路径，并显式关闭 PAM 等插件 |
| `WITH_LIBFMT` | 默认 `auto`；`system`/`auto` 用 `CMAKE_REQUIRED_INCLUDES ${LIBFMT_INCLUDE_DIR}` 编译运行 `<fmt/args.h>` 示例（`cmake/libfmt.cmake:35-46`）；失败则 bundled 下载 12.2.0（GCC <4.9 才是 11.0.2，`:16-19`）；`sql/item_strfunc.cc:64-65` 以 `FMT_HEADER_ONLY` 只 include 头文件，不链接 `libfmt` | 必须传 `-DWITH_LIBFMT=system -DLIBFMT_INCLUDE_DIR=<fmt 前缀>/include` |
| `WITH_PCRE` | 默认 `auto`/`bundled`；`system` 通过 `PKG_CHECK_MODULES(PCRE libpcre2-8)` + `pcre2_match_8`（11.4 `cmake/pcre.cmake`）；12.3 额外 `find_path(pcre2.h)` 并要求 `PCRE_INCLUDE_DIRS`；bundled 固定 10.49（两版本 `:68`） | 用 `WITH_PCRE=system` + managed `pcre2@10.49`（版本完全一致） |
| `WITH_SSL` | STANDALONE 默认 bundled；`WITH_SSL=<prefix>` 受支持（11.4 `cmake/ssl.cmake:84-85` 按 `${WITH_SSL}/include/openssl/ssl.h` 识别，12.3 `:76-81` 识别目录本身） | 用 `-DWITH_SSL=<openssl 前缀>`（managed OpenSSL 3.5） |
| `WITH_ZLIB` | STANDALONE 默认 bundled；`system` 走 `FindZLIB`，检查 `crc32`/`compressBound`/`deflateBound`（`cmake/zlib.cmake`） | `-DWITH_ZLIB=system` + managed zlib-ng-compat 2.3 |
| `WITH_READLINE` | 默认 **OFF** 表示「先用系统 readline，再系统 libedit，都失败才 bundled」；ON 才是强制 bundled（`cmake/readline.cmake:184-212`）；`MYSQL_FIND_SYSTEM_LIBEDIT` 找 `readline.h`（`editline`/`edit/readline` 后缀）和 `libedit`（`:150-181`） | `-DWITH_READLINE=OFF`，但要显式控制 `READLINE_*` / `LIBEDIT_*` / `CURSES_*` 缓存变量，避免宿主 readline 抢先被找到；用 managed libedit 3.1 + ncurses 6.5 |
| Linux AIO（`cmake/build_configurations/mysql_release.cmake`、`tpool/CMakeLists.txt`） | `mysql_release.cmake:156-161`（12.3 `:158-163`）要求 Linux 上 `URING_FOUND` 或 `LIBAIO_FOUND` 至少一个，否则 fatal（`IGNORE_AIO_CHECK` 可绕过）；`tpool/CMakeLists.txt` 分别探测 `URING`/`LIBAIO`，两者都找到时两个实现都编译；`tpool/aio_linux.cc:50` 运行时 `auto` 先 io_uring 再回退 libaio；`WITH_URING`/`WITH_LIBAIO=ON` 变为 REQUIRED | 先验证 libaio 与 liburing；核心可选只用 libaio（或两者都装），需在 Phase 2 实测 InnoDB AIO 走哪个 |
| `WITH_SYSTEMD` | 默认 `auto`；`yes` 时 `pkg_search_module(LIBSYSTEMD REQUIRED libsystemd libsystemd-daemon)`，检查 `sd_listen_fds`、`systemd/sd-daemon.h`、`sd_notify`/`sd_notifyf`（`cmake/systemd.cmake:20-43`）；检测失败时 `yes` 报 fatal、`auto` 静默关闭 | 核心固定 `-DWITH_SYSTEMD=no`，防止宿主 libsystemd 被自动探测；feature 时再补 `pkg-config` 的 `libsystemd` 检查并设 `yes` |
| `WITH_WSREP` | UNIX 默认 **ON**（`cmake/wsrep.cmake:21-29`）；ON 时需要 wsrep-lib 子树并参与构建 | 核心 `-DWITH_WSREP=OFF` |
| `WITH_MARIABACKUP` | 默认 **ON**（`extra/mariabackup/CMakeLists.txt:17`）；源码构建 `mariadb-backup` 和 `mbstream`，使用系统 `regcomp`（无 `libarchive` 引用） | 没有 libarchive 依赖；核心可保留 ON 或按 feature 决定，不需要先补 `libarchive` |
| `WITH_EMBEDDED_SERVER` | 顶层默认 OFF（11.4 `CMakeLists.txt:516`，12.3 `:529`），仅 RPM/DEB 分支强制 ON | 显式 `-DWITH_EMBEDDED_SERVER=OFF` |
| `WITH_UNIT_TESTS` | 默认 ON（11.4 `:185`，12.3 `:186`） | 核心 `-DWITH_UNIT_TESTS=OFF` |
| `WITH_JEMALLOC` | `cmake/jemalloc.cmake` 定义了 `CHECK_JEMALLOC` 宏（检查 `malloc_stats_print`，`yes`/`auto`/`static`/`no`），但全源码没有任何调用点；`CMakeLists.txt` 把 `MALLOC_LIBRARY` 固定为 `"system"`（11.4 `:442`，12.3 `:456`）；只有 `mysql_release.cmake` 的 `SET(WITH_JEMALLOC static ...)` 和 RPM cpack 引用它；运行时 `mysys/guess_malloc_library.c:36-58` 在 `HAVE_DLOPEN` 下先 dlsym `mallctl`，找到则返回 `jemalloc <version>` | `WITH_JEMALLOC` 不做真实链接；Phase 3 jemalloc feature 用 `--runtime-lib jemalloc` + `LD_PRELOAD` 验证 `version_malloc_library`；不要靠 `WITH_JEMALLOC` |
| 插件默认构建方式 | `cmake/plugin.cmake:71-141`：`MANDATORY` 强制静态 YES；`DEFAULT` 默认静态；**没有关键字且没有显式 `PLUGIN_<name>=NO` 时默认 `DYNAMIC`**，只要源码和依赖满足就会编成模块。tarball 内带 `storage/columnstore/columnstore`、`storage/rocksdb/rocksdb`、`storage/mroonga/vendor/groonga`、`storage/connect`、`storage/oqgraph` 等大体积/外部依赖代码；`duckdb` 在 11.4/12.3 的 `MYSQL_ADD_PLUGIN` 带 `DISABLED`；`auth_parsec` 仅 12.3 有；`aws_key_management` 的 `CHECK_AWS_SDK` 默认因 `NOT_FOR_DISTRIBUTION` 未开而跳过（`cmake/aws_sdk.cmake`） | Phase 2 **必须**逐个 `-DPLUGIN_<name>=NO` 关闭不需要的引擎/插件，并用 `CMAKE_DISABLE_FIND_PACKAGE_*` 或只暴露 managed 前缀防止宿主库被发现 |
| `WITH_SBOM`（仅 12.3） | `mysql_release.cmake:89` 令默认 ON；`CMakeLists.txt:603-606` 调用 `generate_sbom`；tarball 自带 `cmake/submodule_info.cmake`，不跑 git/网络 | 可保持默认或显式 `OFF` 以减少生成物 |
| `libxcrypt` | `configure.cmake:123` `MY_SEARCH_LIBS(crypt crypt LIBCRYPT)`，`:180` 检查 `crypt.h`，`:331`（12.3 `:332`）`CHECK_FUNCTION_EXISTS(crypt HAVE_CRYPT)`；服务端 `have_crypt` / `crypt()` 用它 | 必须把 managed libxcrypt 的 include 与 `LIBCRYPT` 链接路径传给 CMake，防止落到宿主 libcrypt |
| 压缩/客户端插件 | zstd 只在 libmariadb 压缩插件（`libmariadb/plugins/compress/CMakeLists.txt`，找到即默认 DYNAMIC）和 RocksDB 中出现；LZ4/BZip2/LibLZMA/Snappy 只被 `plugin/provider_*` 使用（加上 RocksDB 的 Snappy/BZip2/ZSTD）；`mysql_release` 强制 `WITH_INNODB_SNAPPY=OFF`（`:85`） | 核心可关闭所有 `PLUGIN_PROVIDER_*`（lz4/bzip2/lzma/lzo/snappy）；zstd 是否留给客户端压缩在 Phase 2 按需决定；不要因为 Spack 列了 `snappy+shared` 就当成 11.4/12.3 必需 |
| 外部依赖（Spack 额外项） | 11.4/12.3 源码不含 `libevent` / `libzmq` / `msgpack` 引用；`Boost` 只在 OQGraph、ColumnStore、wsrep-lib 单测等出现；`libxml2` 只在 CONNECT 的 `CONNECT_WITH_LIBXML2` 和 SDK 相关路径出现 | 关闭对应引擎/插件时不新增这些依赖 |

### 3.3 构建工具和补丁核对

- **bison**：发布 tarball 没有 `sql/sql_yacc.cc` / `sql_yacc.h`（只有 `sql/sql_yacc.yy`），
  `sql/CMakeLists.txt:72` 执行 `FIND_PACKAGE(BISON 2.4)`，找不到时在 `:396`（12.3 `:416`）
  直接 fatal。宿主 bison 3.8.2 满足要求；仓库目前没有 `packages/tools/bison`。没有
  `flex` 需求（无 `.ll` 文件；词法生成器是仓库内工具 `gen_lex_token`/`gen_lex_hash`）。
  Phase 2 在 profile 里声明 `tool("bison", min = "2.4")` 即可在宿主有 bison 的环境构建；
  若要在没有 bison 的 OCI/离线环境构建，再按 `packages/tools/` 模式新增 bison 工具包。
- **Python3**：`libmariadb/man/CMakeLists.txt:124-125` 只在 `WITH_DOCS=ON` 时
  `find_package(Python3 REQUIRED)`，该选项默认 OFF。MTR 的 perl 套件只在
  `WITH_UNIT_TESTS=ON` 时相关，核心关闭。
- **Fedora 10.11 补丁**：逐条看过，11.4/12.3 核心构建都不需要照搬：
  - `mariadb-libfmt.patch`：只把 10.11 的 bundled `fmt-11.0.2.zip` 改成 `file://`；
    我们用 `WITH_LIBFMT=system`，不触发 bundled，不套用；
  - `mariadb-ownsetup.patch`、`mariadb-logrotate.patch`、`mariadb-scripts.patch`：
    RPM 路径/配置模板和 Fedora 自带的 systemd 辅助脚本，phprt 不使用；
  - `mariadb-mtr.patch`：MTR 端口分配，核心关闭 unit tests，不套用；
  - `mark-RISC-V64-as-64-bit-architecture.patch`：只影响 libmariadb 的 RPM 安装目录判定，
    当前 x86_64 + STANDALONE 不需要；
  - `upstream_0a66...patch`：只改 `support-files/wsrep.cnf.sh`，核心 `WITH_WSREP=OFF`，
    不套用。
  如果 Phase 2 实测遇到新版本路径/编译问题，再按源码决定是否加 `prepare` 补丁。

### 3.4 Phase 2 核心 recipe 的直接输入

- 基础：`BUILD_CONFIG=mysql_release`、`INSTALL_LAYOUT=STANDALONE`、`CMAKE_BUILD_TYPE=RelWithDebInfo`。
- 依赖映射：
  - `-DWITH_LIBFMT=system -DLIBFMT_INCLUDE_DIR={dep:fmt}/include`
  - `-DWITH_PCRE=system`，把 managed `pcre2@10.49` 的 `PKG_CONFIG_PATH`/include 路径暴露给 CMake（11.4 依赖 pkg-config，12.3 还会 `find_path(pcre2.h)`）
  - `-DWITH_SSL={dep:openssl}`
  - `-DWITH_ZLIB=system` + managed `zlib-ng-compat` 前缀
  - `-DWITH_READLINE=OFF` + managed `libedit`/`ncurses` 缓存路径（阻止宿主 readline）
  - managed `libaio`/`liburing` 前缀；managed `libxcrypt` 的 include + `LIBCRYPT` 链接路径
- 关闭项（核心第一版）：`-DWITH_SYSTEMD=no -DWITH_WSREP=OFF -DWITH_EMBEDDED_SERVER=OFF
  -DWITH_UNIT_TESTS=OFF -DENABLE_DTRACE=OFF`；插件至少关闭
  `PLUGIN_COLUMNSTORE=NO`、`PLUGIN_ROCKSDB=NO`、`PLUGIN_MROONGA=NO`、`PLUGIN_CONNECT=NO`、
  `PLUGIN_OQGRAPH=NO`、`PLUGIN_SPHINX=NO`、`PLUGIN_SPIDER=NO`、`PLUGIN_DUCKDB=NO`、
  `PLUGIN_VIDEX=NO`（仅 12.3 存在）、`PLUGIN_S3=NO`、`PLUGIN_AUTH_PAM=NO`、
  `PLUGIN_AUTH_GSSAPI=NO`、`PLUGIN_CRACKLIB_PASSWORD_CHECK=NO`、
  `PLUGIN_AWS_KEY_MANAGEMENT=NO`、`PLUGIN_HASHICORP_KEY_MANAGEMENT=NO`、
  `PLUGIN_PROVIDER_LZ4=NO`、`PLUGIN_PROVIDER_BZIP2=NO`、`PLUGIN_PROVIDER_LZMA=NO`、
  `PLUGIN_PROVIDER_LZO=NO`、`PLUGIN_PROVIDER_SNAPPY=NO`（其余按 configure 输出的 enabled 插件表补齐），
  并把未管理的 `FIND_PACKAGE` 关掉（如 `CMAKE_DISABLE_FIND_PACKAGE_CURL=ON`、
  `CMAKE_DISABLE_FIND_PACKAGE_Boost=ON`、`CMAKE_DISABLE_FIND_PACKAGE_LibXml2=ON` 等），
  确保不引入宿主库。
- `libarchive` 确认不需要；`WITH_MARIABACKUP` 是否进第一版核心由 Phase 2 根据产物大小/范围决定，
  不需要为它新增依赖。

## 4. 开发顺序：Phase 1 先依赖库，Phase 2 再产品本体

### Phase 0：源码和选项复核（不写产品 recipe）— 已完成

- 下载并解压 `11.4.14` 与 `12.3.4` 源码，核对安装布局、CMake 默认值、依赖探测、
  二进制/脚本、bison 需求、Spack 额外依赖和 Fedora 补丁；完整结论见第 3 节。
- 产出：第 3 节已给出 11.4/12.3 的选项差异和 Phase 2 核心 recipe 的直接输入；
  尚未对 `packages/product/mariadb` 动工。

### Phase 1：先补全依赖库（逐项验收）— 已完成（2027-01-01）

目标：让 MariaDB 需要的库都由 phprt 管理、版本线明确、能被 `--type=runtime-lib`
单独构建和验证，产品 recipe 不再临时依赖宿主开发包。

1. **新增并验收 `fmt` 依赖（已完成）**
   - 新增 `packages/dep/fmt/`（11 线，11.2.0）：`package.toml`、`source.toml`、
     `fmt.star`；CMake 构建，安装 `include/fmt/*`、`libfmt.so`/`libfmt.a`、
     `fmt.pc` 和 CMake config。源码地址为 GitHub Releases `fmt-11.2.0.zip`，sha256
     `203eb4e8aa0d746c62d8f903df58e0419e3751591bb53ff971096eaa0ebd4ec3`。
   - `phprt install --type=runtime-lib fmt@11 --no-refresh` shared / static 均通过：
     shared `.phprt/opt/fmt-11.2.0-fffbb261`、static `.phprt/opt/fmt-11.2.0-f76d3aa2`，
     安装后检查 0 违规。
   - 验证通过：`FMT_HEADER_ONLY` 包含 `<fmt/args.h>` 的 C++ 烟测（并用 MariaDB
     `cmake/libfmt.cmake` 的原始探测代码 `dynamic_format_arg_store` + `vformat` 以
     `-std=c++11` 编译运行通过）、链接 `libfmt` 动态测试、`pkg-config fmt`、
     CMake `find_package(fmt CONFIG REQUIRED)`。构建不触发外部 `ExternalProject` 下载。
2. **`libarchive` 核对结论（已完成）**
   - 11.4/12.3 的 `extra/mariabackup` 源码不引用 libarchive，构建 `mariadb-backup`
     / `mbstream` 不需要它；**不新增 `packages/dep/libarchive/`**。
   - `WITH_MARIABACKUP` 默认 ON 且无额外库依赖；是否放进第一版核心由 Phase 2 按范围
     决定，不再是依赖阻塞项。
3. **现有依赖核对与 runtime-lib 验收（已完成）**
   - 用 `phprt install --type=runtime-lib <包>@<线> --no-refresh --parallel 8`（shared
     变体）逐个构建，全部通过且安装后检查 0 条违规；`phprt plan --type=runtime-lib`
     也全部通过。产物目录均在 `/home/z/testphp/phprtv3/.phprt/opt/`：

     | 依赖 | 线 / 版本 | 产物目录 | 关键头文件 / 库 |
     | --- | --- | --- | --- |
     | `fmt` | 11 / 11.2.0 | `fmt-11.2.0-fffbb261`（shared）、`fmt-11.2.0-f76d3aa2`（static） | `include/fmt/args.h`、`lib/libfmt.so`/`.a`、`fmt.pc` |
     | `openssl` | 3.5 / 3.5.10 | `openssl-3.5.10-ce405bc9` | `include/openssl/ssl.h`、`lib/libssl.so`、`libcrypto.so`、`openssl.pc` |
     | `pcre2` | 10.49 / 10.49 | `pcre2-10.49-1184bff9` | `include/pcre2.h`、`pcre2posix.h`、`libpcre2-8.so`、`libpcre2-posix.so`、`pkgconfig/libpcre2-8.pc`（`pkg-config --modversion`=10.49） |
     | `libaio` | 0.3 / 0.3.113 | `libaio-0.3.113-02543484` | `include/libaio.h`、`lib/libaio.so` |
     | `liburing` | 2.15 / 2.15 | `liburing-2.15-4fe83f24` | `include/liburing.h`、`lib/liburing.so`、`liburing-ffi.so` |
     | `libxcrypt` | 4.5 / 4.5.2 | `libxcrypt-4.5.2-2b8fc4b2` | `include/crypt.h`、`lib/libcrypt.so` |
     | `ncurses` | 6.5 / 6.5 | `ncurses-6.5-5934cddd` | `include/ncurses/{curses,term,form,menu,panel}.h`、`lib/libncurses.so` 等 |
     | `libedit` | 3.1 / 3.1-20240808 | `libedit-3.1-20240808-3ce1340a`（用 `--dep ncurses=6.5`） | `include/editline/readline.h`、`lib/libedit.so`、`lib/pkgconfig/libedit.pc` |
     | `zlib-ng-compat` | 2.3 / 2.3.3 | `zlib-ng-compat-2.3.3-fba2387d` | `include/zlib.h`、`lib/libz.so`、`lib/pkgconfig/zlib.pc` |
     | `zstd` | 1.6 / 1.6.0 | `zstd-1.6.0-1fe23ad8` | `include/zstd.h`、`lib/libzstd.so`、`lib/pkgconfig/libzstd.pc` |
     | `lz4` | 1.10 / 1.10.0 | `lz4-1.10.0-7b9a8641` | `include/lz4.h`、`lib/liblz4.so`、`lib/pkgconfig/liblz4.pc` |
     | `bzip2` | 1.0 / 1.0.8 | `bzip2-1.0.8-7c7a976a` | `include/bzlib.h`、`lib/libbz2.so` |
     | `xz` | 5.8 / 5.8.5 | `xz-5.8.5-0e30c0e5` | `include/lzma.h`、`lib/liblzma.so`、`lib/pkgconfig/liblzma.pc` |
     | `snappy` | 1.3 / 1.3.1 | `snappy-1.3.1-600d8438` | `include/snappy.h`、`lib/libsnappy.so` |
     | `jemalloc` | 5.4 / 5.4.0 | `jemalloc-5.4.0-ed44d72e` | `include/jemalloc/jemalloc.h`、`lib/libjemalloc.so`（基础构建，未请求 prof feature） |

   - 关键结论：
     - `pcre2` 10.49 与 11.4/12.3 `cmake/pcre.cmake` 的 bundled 版本 10.49 完全一致，
       不再存在 Fedora 10.11 的 10.47 版本差问题。
     - `libaio` 与 `liburing` 都通过 runtime-lib 验证；Phase 2 要明确选用哪一个或
       两者并用（两者都暴露时 `tpool/CMakeLists.txt` 会同时编译两个后端）。
     - `libxcrypt` 提供 `crypt.h` 和 `libcrypt.so`；Phase 2 需要把它的 include 与
       `LIBCRYPT` 链接路径传给 CMake，避免宿主 glibc/libcrypt 抢先。
     - `ncurses` 头文件安装在 `include/ncurses/` 下，没有根级 `include/curses.h`；
       Phase 2 需要把 `include/ncurses`（以及 `include`）加入编译/探测 include 路径。
     - `zstd` 只在客户端压缩插件/RocksDB 用；`lz4`/`bzip2`/`xz`/`snappy` 只被可选的
       provider 插件（和 RocksDB 的 snappy）使用；核心关闭 provider 就不需要。
     - `libevent`、`libzmq`、`msgpack-c` 在 11.4/12.3 源码中无引用，`Boost` 只在
       OQGraph/ColumnStore/wsrep-lib 单测出现；不新增，Phase 2 关闭对应插件即可。
4. **构建工具补齐检查（已完成）**
   - `bison` 是必需宿主工具（发布 tar 包无 `sql_yacc.cc`，`sql/CMakeLists.txt:72`
     要求 bison >= 2.4）；宿主 bison 3.8.2 满足。仓库暂无 `packages/tools/bison`，
     Phase 2 在 profile 声明 `tool("bison", min = "2.4")`；若要在无 bison 的 OCI/
     离线环境构建，再新增 bison 工具包。
   - 不需要 flex；`python3` 只在 libmariadb `WITH_DOCS=ON`（默认 OFF）时用；
     `WITH_UNIT_TESTS=OFF` 后不进入 MTR 的 perl 套件。
   - `packages/tools/pkg-config` 的 `libsystemd` 检查仍按计划留到 Phase 2/3 做
     systemd feature 时再补，依赖阶段未改动。
5. **Phase 1 验收标准（已满足）**
   - 所有新增/涉及的依赖均通过 `phprt plan --type=runtime-lib` 和
     `phprt install --type=runtime-lib ... --no-refresh`，shared 变体可用（fmt 另验
     static），安装后隔离检查全部 0 违规；
   - 头文件、库和 pkg-config/CMake config 均已核对位置。没有未通过的依赖，可以进入
     Phase 2。

### Phase 2：最后再编译完整的 MariaDB 产品本体

只有 Phase 1 依赖都可用后，才新增产品本体并编译**完整的 MariaDB 核心产品**（server +
client，关闭重依赖插件；不是在依赖未齐时先拼半成品）：

```text
packages/product/mariadb/
├── package.toml       # kind = "product"，series = ["11.4", "12.3"]
├── source.toml        # 11.4.14 / 12.3.4 源码地址、sha256、upstream 规则
├── mariadb.star       # CMake recipe、features、configure
├── _profile.star      # 工具、runtime、rpath、verify、entry
└── share/             # 可选知识留存：my.cnf / systemd / jemalloc / 启动测试

bundles/product/mariadb/
├── mariadb@11.4.toml
└── mariadb@12.3.toml

docs/manual/MARIADB.md
```

候选初始配置（到 Phase 2 按 11.4/12.3 源码复核，不在依赖阶段提前写死）：

- `-DBUILD_CONFIG=mysql_release`、`-DINSTALL_LAYOUT=STANDALONE`、
  `-DCMAKE_POLICY_VERSION_MINIMUM=3.5`、`-DCMAKE_BUILD_TYPE=RelWithDebInfo`；
- 依赖路径：
  - `-DWITH_SSL={dep:openssl}`；
  - `-DWITH_ZLIB=system` + 对应 zlib 前缀；
  - `-DWITH_PCRE=system` + `pcre2` 前缀；
  - `-DWITH_LIBFMT=system` + 新增 `fmt` 前缀；
  - libedit / ncurses / libaio / liburing 按 Phase 0 确认后的缓存变量传入；
- 能力收敛（第一阶段）：
  - `-DWITH_UNIT_TESTS=OFF`；
  - `-DWITH_WSREP=OFF`、`-DWITH_INNODB_DISALLOW_WRITES=OFF`；
  - `-DWITH_EMBEDDED_SERVER=OFF`（如上游默认 ON，先关掉以缩小范围）；
  - `-DWITH_MARIABACKUP=ON` 或 `NO` 均可（源码不依赖 `libarchive`，见第 3.2 节），
    第一版核心若追求最小安装树可先设 `NO`，后续作为 feature 再验证备份功能；
  - `-DWITH_SAFEMALLOC=OFF`（jemalloc 场景需要，待实测确认）；
  - 12.3 可加 `-DWITH_SBOM=OFF`（默认 ON 会生成 `sbom.json`，不需要时关掉）；
  - 关闭 Mroonga / OQGraph / RocksDB / Sphinx / CONNECT / S3 / GSSAPI / PAM /
    ColumnStore / HashiCorp / Client Ed25519 等可选插件；
  - `-DENABLE_DTRACE=OFF`；
- 第一次完整编译只包含核心 server/client 与必要插件；systemd、jemalloc、mariabackup、
  其他 storage engine 等都不先加，留到 Phase 3 按 feature 逐个接入。
- 初始化/验收（核心产品）：
  - 用临时 datadir、端口、socket 启动；
  - 检查 `mariadbd --version`、`mariadb-install-db` 初始化、`mariadb` 客户端连接、
    `SELECT VERSION()`、建库建表读写；
  - 此时 `SHOW GLOBAL VARIABLES LIKE 'version_malloc_library'` 应为 `system`；
  - 在 `share/` 可选补充 `NOTES.md`、`my.cnf.example`、启动烟测脚本，记录核心产品的
    安装和启动边界。

### Phase 2 完成记录（2027-01-01）

- 核心产品已实现：`packages/product/mariadb/{package.toml,source.toml,mariadb.star,_profile.star}`、
  `bundles/product/mariadb/mariadb@11.4.toml`、`mariadb@12.3.toml`、
  `packages/product/mariadb/share/{NOTES.md,my.cnf.example,smoke-test.sh}` 和
  `docs/manual/MARIADB.md`。
- 源码地址：`https://hasky.mariadb.org/mariadb-<版本>/source/mariadb-<版本>.tar.gz`
  （`archive.mariadb.org` 302 到这里的最终地址；sha256 与 MariaDB REST API 一致），
  `source.toml` 的 `[upstream]` 用 `downloads.mariadb.org/rest-api/mariadb/{line}/`。
- 依赖接线：`fmt` 用 `WITH_LIBFMT=system` + `LIBFMT_INCLUDE_DIR`（header-only）；
  `pcre2` 用 system；`zlib` 用 `zlib-ng-compat` 且 `WITH_EXTERNAL_ZLIB=ON` 让
  libmariadb 共用；`libaio`/`liburing`、`libxcrypt`、`libedit`/`ncurses` 都通过缓存
  变量/占位禁用系统 readline 的方式指向 managed 前缀；`openssl` 用前缀路径。
- 核心关闭项：`PLUGIN_COLUMNSTORE/ROCKSDB/MROONGA/CONNECT/OQGRAPH/SPHINX/SPIDER/DUCKDB/S3`
  及 12.3 的 `VIDEX`；PAM/GSSAPI/cracklib/AWS/HashiCorp 认证插件和 libmariadb 的
  GSSAPI/Client Ed25519 插件；全部压缩 provider；测试/示例插件。另显式
  `WITH_WSREP=OFF`、`WITH_EMBEDDED_SERVER=OFF`、`WITH_UNIT_TESTS=OFF`、
  `WITH_MARIABACKUP=NO`、`WITH_SYSTEMD=no`、`WITH_NUMA=OFF`、`WITH_SAFEMALLOC=OFF`、
  `ENABLE_DTRACE=OFF`、`CLIENT_PLUGIN_ZSTD=OFF`、`WITH_SBOM=OFF`（12.3）、
  `INSTALL_MYSQLTESTDIR=`、`INSTALL_SQLBENCHDIR=`，以及一组
  `CMAKE_DISABLE_FIND_PACKAGE_*` 防止宿主库混入。
- 验证结果：
  - `phprt install mariadb@11.4 --no-refresh` 和 `--no-refresh` 对应的 12.3 安装均
    成功，分别写入 `.phprt/mariadb-11.4/state.json`、`.phprt/mariadb-12.3/state.json`；
  - `phprt audit mariadb@11.4` / `@12.3` 通过；
  - `share/smoke-test.sh` 对两棵树均通过：临时 datadir 初始化、`mariadbd` 启动、
    `SELECT VERSION()`（`11.4.14-MariaDB` / `12.3.4-MariaDB`、`MariaDB Server`）、
    InnoDB 建库建表插入查询、`version_malloc_library=system`；
  - 安装树没有 `mariadb-test/`、`sql-bench/`，`lib/phprt/` 含 managed 依赖，
    `mariadbd` 和 `libmariadb.so.3` 使用安装树内 rpath；未发现宿主 krb5/curl/xml2/
    PAM/zstd/lz4 等依赖混入。
- 说明：11.4 的 `SHOW ENGINES` 额外看到 ARCHIVE/BLACKHOLE/FEDERATED（静态编入）；
  12.3 的 ARCHIVE/BLACKHOLE/FEDERATEDX 以模块装在 `lib/plugin/` 默认未加载；这是
  两版本 `plugin.cmake` 对 `FEATURE_SET` 默认处理差异，核心引擎（InnoDB/MyISAM/Aria/
  SEQUENCE）均已验证。后续如果要把这几个引擎的默认加载行为统一，另按 feature 处理。

### Phase 3：后续 feature 一步一步接入：先依赖，后 feature

完整 MariaDB 核心产品编译通过后，再按 feature 逐个推进；每个 feature 都走同样的顺序，
不要先把 feature 配置写进 recipe 再补依赖：

1. 确认该 feature 需要哪些库 / 工具 / 配置；
2. 如果缺依赖，先新增或补齐对应 `packages/dep/<名字>/`（或工具），单独用
   `phprt install --type=runtime-lib <依赖>@<线> ...` 构建、检查产物和隔离性；
3. 依赖的 runtime-lib 测试通过后，再在 MariaDB 产品 recipe / Bundle 里加该 feature 的
   `needs` / `configure` / `disable` / feature 定义；
4. 编译带该 feature 的 MariaDB 并做对应功能验证；最后同步 `share/NOTES.md`、手册和
   本 plan 的进度。

候选 feature 顺序（按依赖和风险从低到高，具体待 Phase 2 后确认）：

- `systemd`（已完成，2027-01-01）：已给 `packages/tools/pkg-config` 补
  `libsystemd` 检查、`packages/images.toml` 补 `pkg-config:libsystemd` 映射；产品
  feature 默认关闭时传 `-DWITH_SYSTEMD=no`，启用时传 `-DWITH_SYSTEMD=yes`。详见
  本阶段下方的 Phase 3 进度记录；
- `jemalloc`（已完成，2027-01-01）：采用产品 feature `needs=["jemalloc"]` 把 managed
  jemalloc 5.4 运行时库复制到 `lib/phprt/`，`mariadbd` 不链接 jemalloc，通过启动环境
  `LD_PRELOAD` 加载；详见本阶段下方的 Phase 3 进度记录；
- `mariabackup`（已完成，2027-01-01）：源码不需要 `libarchive`，已作为默认关闭的
  产品 feature 接入（`WITH_MARIABACKUP=ON/OFF`），验证 `mariadb-backup` / `mbstream`
  完整备份/准备/恢复与 mbstream 流式路径，无需新增依赖；详见下方 Phase 3 进度记录；
- 压缩 provider（已完成，2027-01-02）：`lz4` / `bzip2` / `xz` / `snappy` 依赖先以
  runtime-lib 验收，再按四个独立默认关闭的 feature 接入（`provider-lz4` /
  `provider-bzip2` / `provider-lzma` / `provider-snappy`）；详见下方 Phase 3 进度记录；
- 客户端 zstd 压缩插件（已完成，2027-01-02）：`zstd` 1.6 已有 managed 依赖，按默认
  关闭的 `client-zstd` feature 接入（`CLIENT_PLUGIN_ZSTD=DYNAMIC/OFF`），产物
  `lib/plugin/zstd.so`；详见下方 Phase 3 进度记录；
- RocksDB（已完成，2027-01-02）：复用现有 managed `lz4` / `bzip2` / `snappy` / `zstd`
  和核心 zlib，以默认关闭的 `rocksdb` feature 接入（`PLUGIN_ROCKSDB=DYNAMIC`，
  `WITH_ROCKSDB_*=ON`），产物 `lib/plugin/ha_rocksdb.so` 和 MyRocks 工具；详见下方
  Phase 3 进度记录；
- CONNECT（已完成，2027-01-02）：`libxml2` 2.15 先以 runtime-lib 验收，再按默认关闭的
  `connect` feature 接入，启用 managed libxml2 XML 支持并关闭 ODBC/Mongo/JDBC；产物
  `lib/plugin/ha_connect.so`；详见下方 Phase 3 进度记录；
- Spider（已完成，2027-01-02）：源码 `storage/spider/CMakeLists.txt` 无外部依赖，按
  默认关闭的 `spider` feature 接入（`PLUGIN_SPIDER=DYNAMIC/NO`），产物
  `lib/plugin/ha_spider.so`；详见下方 Phase 3 进度记录；
- Mroonga（已完成，2027-01-02）：使用源码内置 Groonga，无新增依赖，按默认关闭的
  `mroonga` feature 接入（`PLUGIN_MROONGA=DYNAMIC/NO`），并关闭 Groonga 的宿主可选
  库探测；产物 `lib/plugin/ha_mroonga.so` 和 `share/mroonga/` 文件；详见下方 Phase 3
  进度记录；
- 其他可选插件（Galera 等）：每个都先补依赖并验证，
  再单独配置 feature，不一次性全部打开；
- 若后续需要 `libevent` / `libzmq` / `msgpack-c` / `Boost`，同样按“先依赖
  runtime-lib，再 feature 配置”的步骤处理。

### Phase 3 进度记录

- **`systemd`（2027-01-01 已完成，11.4 / 12.3 均验证）**
  - 依赖/工具：`packages/tools/pkg-config/pkg-config.star` 新增 `libsystemd` 检查
    （`pkg-config --exists libsystemd`）；`packages/images.toml` 新增
    `"pkg-config:libsystemd"` → Fedora `systemd-devel` / Debian `libsystemd-dev`。
  - recipe：产品 `features.systemd` 启用 `-DWITH_SYSTEMD=yes`，默认（未选中）
    写 `-DWITH_SYSTEMD=no`；feature `tools` 要求 `pkg-config` 的 `libsystemd`
    检查，缺包时给出安装提示。没有新增 `libsystemd` 依赖库（宿主 systemd 提供）。
  - 构建/产物：`mariadbd` 动态链接 `libsystemd.so.0`；STANDALONE 安装树得到
    `support-files/systemd/{mariadb.service,mariadb@.service,mariadb@.socket,mariadb-extra@.socket}`
    及 `mysql.service`/`mysqld.service` 符号链接、`bin/mariadb-service-convert`；
    不写宿主 `/usr/lib/systemd/system`（`INSTALL_SYSTEMD_UNITDIR` 未定义）。
  - 验证：`systemd-analyze verify --man=no` 对两个 unit 通过（`--man=no` 避免宿主
    man 路径缺少 `mariadbd(8)`；把 `<tree>/man` 加进 `MANPATH` 时普通 verify 也通过）；
    用 `NOTIFY_SOCKET` 启动 `mariadbd` 实测收到 `READY=1` 与 `STOPPING=1`。
    `packages/product/mariadb/share/systemd-test.sh` 已把这两项做成独立烟测。
  - 说明：STANDALONE 下 unit 的 `ReadWritePaths=-<tree>/data`、
    `EnvironmentFile=-/tmp/mariadb-wsrep-new-cluster` 来自编译期默认路径
    （`INSTALL_RUNDIR` 回退到 socket 目录 `/tmp`）；正式启用前要按实际 datadir/socket
    写 drop-in。11.4 的 `ExecStart` 仍经 `/bin/sh` 检查可选的 `galera_recovery`，
    12.3 直接 `ExecStart=<tree>/bin/mariadbd`。

- **`jemalloc`（2027-01-01 已完成，11.4 / 12.3 均验证）**
  - 依赖：`packages/dep/jemalloc` 已有的 5.4 线（5.4.0，基础 shared 库，无 prof
    feature）；先单独确认 `--type=runtime-lib jemalloc@5.4` 的
    `.phprt/opt/jemalloc-5.4.0-ed44d72e/lib/libjemalloc.so.2`（或复用等价构建）通过，
    再接入 feature。
  - recipe：`package.toml` 的 `[deps."11.4"]`/`[deps."12.3"]` 加 `jemalloc = ["5.4"]`，
    两个 bundle 的 `[deps]`/`[dep_sources]` 加 5.4 managed；产品 feature
    `jemalloc` 只声明 `needs = ["jemalloc"]`，不传 `WITH_JEMALLOC`（该宏是死代码），
    也不链接 jemalloc；计划输出 `copy 10 shared libs -> {tree}/lib/phprt`，安装树得到
    `lib/phprt/libjemalloc.so -> libjemalloc.so.2`。
  - 验证：`share/jemalloc-runtime-test.sh` 和独立临时项目根
    `phprt ... install mariadb@11.4`/`12.3 --feature jemalloc`：
    - `readelf -d bin/mariadbd` 无 jemalloc `DT_NEEDED`；
    - `LD_PRELOAD=$TREE/lib/phprt/libjemalloc.so` 启动后 `/proc/<pid>/maps` 有 4 段
      `libjemalloc.so.2` 映射；
    - `SHOW GLOBAL VARIABLES LIKE 'version_malloc_library'` 显示
      `jemalloc 5.4.0-0-g7a34f18502e7b222724097cdcd499b437d189acc`（以
      `jemalloc 5.4.0` 开头；`guess_malloc_library()` 经 dlsym `mallctl` 探测）；
    - InnoDB 建库建表插入查询正常，核心无预加载时仍为 `system`。
  - 说明：`systemd` + `jemalloc` 同时启用时用 systemd drop-in 设置 `LD_PRELOAD`，
    模板见 `share/mariadb.service.d-jemalloc.conf.example`；unit 默认 `User=mysql`，
    需保证安装树路径可被 `mysql` 用户读取。本次未在 systemd --user 下跑真实 transient
    service，只用 unit verify 和 `NOTIFY_SOCKET` 验证了 systemd 通知与预加载启动。

- **`mariabackup`（2027-01-01 已完成，11.4 / 12.3 均验证）**
  - 没有新增依赖：11.4/12.3 `extra/mariabackup` 不引用 libarchive，系统 `regcomp`
    可用；Bundle/package 无变化。
  - recipe：核心配置移除固定 `-DWITH_MARIABACKUP=NO`，新增产品 feature
    `mariabackup`：启用时 `-DWITH_MARIABACKUP=ON`，未启用时 `-DWITH_MARIABACKUP=NO`；
    产物为 `bin/mariadb-backup` 和 `bin/mbstream`。
  - 验证：`share/mariabackup-test.sh` 在独立临时数据目录完成：
    - 启动 `mariadbd`，建 InnoDB 表并写入 1、2 两行；
    - `mariadb-backup --backup` 在线备份 -> `--prepare`；
    - 停止服务后 `--copy-back` 到新的空 datadir，启动恢复后的服务查询，数据正好为
      备份时的两行（备份后新写入的第 3 行不存在）；
    - `mariadb-backup --backup --stream=mbstream` 输出流，`mbstream -x` 解包后
      `--prepare` 成功。
  - 实测 11.4.14 / 12.3.4 均通过；`mariadb-backup --version` 与 `mbstream --help`
    可运行，两个二进制都只链接安装树内 managed 依赖与系统库。

- **压缩 provider（2027-01-02 已完成，11.4 / 12.3 均验证）**
  - 依赖：`lz4` 1.10（1.10.0）、`bzip2` 1.0（1.0.8）、`xz` 5.8（5.8.5，`liblzma`）、
    `snappy` 1.3（1.3.1）均已用 `phprt install --type=runtime-lib` 逐个验收（0 违规），
    再在 `package.toml` 的 `[deps."11.4"]` / `[deps."12.3"]` 加对应版本线：
    `lz4 = ["1.10"]`、`bzip2 = ["1.0"]`、`xz = ["5.8"]`、`snappy = ["1.3"]`；两个
    Bundle 的 `[deps]` 和 `[dep_sources]` 均写对应版本和 `managed`。
  - recipe：基础 configure 移除四个 provider 的固定关闭项（只保留 `PLUGIN_PROVIDER_LZO=NO`
    和 `CMAKE_DISABLE_FIND_PACKAGE_LZO=ON`），新增四个独立 feature；启用时写
    `PLUGIN_PROVIDER_*=DYNAMIC` 和显式查找变量
    （`LZ4_INCLUDE_DIRS` / `LZ4_LIBRARIES`、`BZIP2_INCLUDE_DIR` / `BZIP2_LIBRARIES`、
    `LIBLZMA_INCLUDE_DIR` / `LIBLZMA_LIBRARY`、`SNAPPY_INCLUDE_DIRS` / `SNAPPY_LIBRARIES`），
    未选中时在 `disable` 里写回 `PLUGIN_PROVIDER_*=NO`。后来接入 `rocksdb` 时发现
    `rocksdb` 也要通过 `FIND_PACKAGE` 查 LZ4/BZip2/Snappy，已移除这三个 provider 的
    `CMAKE_DISABLE_FIND_PACKAGE_*=ON/OFF`（`provider-lzma` 仍保留 LibLZMA 的禁用）。
    产物分别为 `lib/plugin/provider_*.so`。
  - 头文件冲突处理：phprt 编译器 wrapper 把依赖 `-I` 放在命令最前，会用 managed
    依赖里的真实 `lz4.h` / `bzlib.h` / `lzma.h` / `snappy-c.h` 覆盖 MariaDB
    `include/providers/` 的 provider 包装头（首次构建 `buf0flu.cc` 因此报
    `provider_service_snappy` 未声明）。recipe 在 `CMAKE_C_FLAGS` / `CMAKE_CXX_FLAGS`
    里加 `-iquote{build}/include/providers`，让带引号的 include 优先命中 providers
    包装头；provider 插件源码用尖括号包含真实依赖头，不受 `-iquote` 影响。
  - 构建/产物验证：11.4.14 / 12.3.4 独立临时项目根（managed 依赖 + `--feature
    provider-lz4,provider-bzip2,provider-lzma,provider-snappy`）`phprt install` 和
    `phprt audit` 均通过；四个插件的 `DT_NEEDED` 分别只多出 `liblz4.so.1` /
    `libbz2.so.1.0` / `liblzma.so.5` / `libsnappy.so.1`，均解析到安装树
    `lib/phprt/`（rpath `$ORIGIN:$ORIGIN/..:$ORIGIN/../phprt`），`mariadbd` 本身没有
    这四个压缩库的 `DT_NEEDED`。
  - 功能测试：`share/compression-providers-test.sh` 在 11.4.14 / 12.3.4 均通过——逐个
    `INSTALL PLUGIN provider_* SONAME 'provider_*.so'`，`INFORMATION_SCHEMA.PLUGINS`
    为 `ACTIVE`，`SHOW GLOBAL STATUS LIKE 'Innodb_have_*'` 为 `ON`，对应
    `innodb_compression_algorithm` 可设置，创建 `PAGE_COMPRESSED=1` 的 InnoDB 表并
    读写成功；核心 `smoke-test.sh` 仍通过。
  - 默认安装未选四个 feature 时 plan 仍出现对应 `PLUGIN_PROVIDER_*=NO`
    （`provider-lzma` 另有 `CMAKE_DISABLE_FIND_PACKAGE_LibLZMA=ON`）；单独启用任一
    feature 时依赖闭包只引入它自己的依赖（lz4 / bzip2 / xz / snappy）。

- **`client-zstd`（2027-01-02 已完成，11.4 / 12.3 均验证）**
  - 依赖：`packages/dep/zstd` 已有 1.6 线（1.6.0），已用
    `phprt install --type=runtime-lib zstd@1.6` 验证 shared 产物
    （`zstd-1.6.0-1fe23ad8`，0 违规）；`package.toml` 两系列和两个 Bundle 加
    `zstd = ["1.6"]` / `managed`。
  - 源码核对：11.4 / 12.3 的 `libmariadb/CMakeLists.txt:300` include
    `libmariadb/cmake/FindZStd.cmake`；`libmariadb/plugins/compress/CMakeLists.txt:15-22`
    在 `ZSTD_FOUND` 时 `REGISTER_PLUGIN(TARGET zstd TYPE COMPRESSION ... DEFAULT DYNAMIC)`；
    STANDALONE 的 `INSTALL_PLUGINDIR` 是 `lib/plugin`，插件产物名 `zstd.so`；
    `cmake/build_configurations/mysql_release.cmake` 仅在 RPM/DEB 分支强制
    `CLIENT_PLUGIN_ZSTD OFF`，STANDALONE 由参数控制。
  - recipe：基础 configure 移除固定的 `-DCLIENT_PLUGIN_ZSTD=OFF`；新增 feature
    `client-zstd`，启用时写 `-DCLIENT_PLUGIN_ZSTD=DYNAMIC`、
    `-DZSTD_INCLUDE_DIRS={dep:zstd}/include`、
    `-DZSTD_LIBRARIES={dep:zstd}/lib/libzstd.so`，未选中时在 `disable` 写回
    `-DCLIENT_PLUGIN_ZSTD=OFF`；产物 `lib/plugin/zstd.so`。
  - 构建/产物验证：11.4.14 / 12.3.4 独立临时项目根 `phprt install ... --feature
    client-zstd` 和 `phprt audit` 通过；`lib/plugin/zstd.so` 只多出 `libzstd.so.1`
    的 `DT_NEEDED`，解析到安装树 `lib/phprt/`（rpath
    `$ORIGIN:$ORIGIN/..:$ORIGIN/../phprt`）；`mariadbd` 和 `lib/libmariadb.so.3` 本身
    没有 libzstd 的 `DT_NEEDED`。
  - 功能测试：`share/client-zstd-test.sh` 在 11.4.14 / 12.3.4 均通过——用安装树头文件
    和 `libmariadb` 编译小程序，设置 `MYSQL_PLUGIN_DIR=<tree>/lib/plugin` 后通过
    `mysql_client_find_plugin(..., "zstd", MARIADB_CLIENT_COMPRESSION_PLUGIN)` 加载
    插件（name=zstd，version=0.1.0），8192 字节数据压缩到 25 字节并解压还原一致；
    核心 `smoke-test.sh` 通过。
  - 边界：MariaDB 服务端不宣告 `CLIENT_ZSTD_COMPRESSION`，本次未做与 MySQL 8 服务端
    的真实协议协商，功能验证通过 libmariadb 客户端插件 API 完成。默认未启用时 plan
    仍只有 `CLIENT_PLUGIN_ZSTD=OFF`，启用后依赖闭包只新增 `dep:zstd`。

- **`rocksdb`（2027-01-02 已完成，11.4 / 12.3 均验证）**
  - 依赖：复用已有 managed `lz4` 1.10、`bzip2` 1.0、`snappy` 1.3、`zstd` 1.6 以及核心
    `zlib`，没有新增依赖或 Bundle 版本线。
  - 源码核对：11.4.14 / 12.3.4 的 `storage/rocksdb/{CMakeLists.txt,build_rocksdb.cmake}`
    无差异；`MYSQL_ADD_PLUGIN(rocksdb ... MODULE_ONLY STORAGE_ENGINE)` 输出
    `lib/plugin/ha_rocksdb.so`，插件声明名 `ROCKSDB`；`build_rocksdb.cmake` 的
    `check_lib(LZ4/BZip2/Snappy/ZSTD)` 用 `FIND_PACKAGE` 查找并通过
    `${*_LIBRARIES}` 链接，ZSTD 还要检查 `ZDICT_trainFromBuffer`；`storage/rocksdb`
    目录自身显式移除 `include/providers`，所以不会误用 provider 包装头。
  - 冲突处理：未启用的 provider feature 原来会传
    `CMAKE_DISABLE_FIND_PACKAGE_{LZ4,BZip2,Snappy}=ON`，首次 RocksDB 构建因此只找到
    ZSTD/zlib，插件缺少 lz4/bz2/snappy。已从这三个 provider 的 `configure`/`disable`
    移除该开关，只保留 `PLUGIN_PROVIDER_*=DYNAMIC/NO`；未选中时不会生成 provider 目标。
  - recipe：基础 configure 移除 `-DPLUGIN_ROCKSDB=NO`，新增 feature `rocksdb`，
    `needs = ["lz4", "bzip2", "snappy", "zstd"]`；启用时写 `-DPLUGIN_ROCKSDB=DYNAMIC`、
    `-DWITH_ROCKSDB_{LZ4,BZip2,Snappy,ZSTD}=ON` 和对应 `LZ4_*` / `BZIP2_*` /
    `SNAPPY_*` / `ZSTD_*` 查找变量；未选中时写 `-DPLUGIN_ROCKSDB=NO` 和四个
    `WITH_ROCKSDB_*=OFF`。产物 `lib/plugin/ha_rocksdb.so`，同时安装
    `bin/sst_dump`、`bin/mariadb-ldb`、`bin/myrocks_hotbackup` 和 man 页。
  - 构建/产物验证：11.4.14 / 12.3.4 独立临时项目根 `phprt install ... --feature
    rocksdb` 和 `phprt audit` 通过；配置日志确认 Found LZ4/BZip2/Snappy/ZSTD 都来自
    managed opt 前缀，`ZDICT_trainFromBuffer` found；`ha_rocksdb.so` 的 `DT_NEEDED`
    包含 `liblz4.so.1`、`libbz2.so.1.0`、`libsnappy.so.1`、`libzstd.so.1`、`libz.so.1`，
    rpath 为 `$ORIGIN:$ORIGIN/..:$ORIGIN/../phprt`，全部解析到安装树 `lib/phprt/`；
    `mariadbd` 和 `lib/libmariadb.so.3` 不直接链接这些压缩库。
  - 功能测试：`share/rocksdb-test.sh` 在 11.4.14 / 12.3.4 均通过——启动临时服务，
    `INSTALL SONAME 'ha_rocksdb'` 后 `ROCKSDB` 插件 `ACTIVE`、`information_schema.ENGINES`
    的 `SUPPORT=YES`；创建 `ENGINE=ROCKSDB` 表，插入 3 行、更新 1 行、删除 1 行后查询
    得到 `2\t1:one,2:updated`；数据目录出现 `#rocksdb`；停止并重启服务后数据仍为
    `2\t1:one,2:updated`；核心 `smoke-test.sh` 通过。`sst_dump --help` 和
    `mariadb-ldb --help` 返回 0，`bin/myrocks_hotbackup` 存在可执行。
  - 边界：本次没有逐一验证六种压缩算法切换写入，也没有用 `sst_dump` / `mariadb-ldb`
    / `myrocks_hotbackup` 对真实 RocksDB 数据做操作（只验证工具存在、前两个 `--help`）。
    默认未启用 feature 的 plan 仍为 `PLUGIN_ROCKSDB=NO`、`WITH_ROCKSDB_*=OFF`；启用后
    依赖闭包只新增 lz4/bzip2/snappy/zstd。

- **`connect`（2027-01-02 已完成，11.4 / 12.3 均验证）**
  - 依赖：`packages/dep/libxml2` 的 2.15.4 已用
    `phprt install --type=runtime-lib libxml2@2.15` 验证 shared 产物
    （`libxml2-2.15.4-b632790b`，0 违规）；`package.toml` 两系列和两个 Bundle 加
    `libxml2 = ["2.15"]` / `managed`。
  - 源码核对：11.4.14 / 12.3.4 的 `storage/connect/CMakeLists.txt` 无差异；插件声明名
    `CONNECT`，`MYSQL_ADD_PLUGIN(connect ... STORAGE_ENGINE)` 输出
    `lib/plugin/ha_connect.so`；`CONNECT_WITH_LIBXML2`（默认 ON）用
    `FIND_PACKAGE(LibXml2)`，标准模块需要 `LIBXML2_INCLUDE_DIR`（头文件实际在
    `include/libxml2/libxml/*.h`）和 `LIBXML2_LIBRARY`；`CONNECT_WITH_ODBC` /
    `CONNECT_WITH_MONGO` / `CONNECT_WITH_JDBC` 默认 ON（ODBC 会探测宿主 sql.h/libodbc），
    BSON / VCT / ZIP（内置 minizip）/ REST / XMAP 默认 ON 且不依赖外部库。
  - recipe：基础 configure 移除 `-DPLUGIN_CONNECT=NO`，并移除
    `-DCMAKE_DISABLE_FIND_PACKAGE_LibXml2=ON`（phprt 不允许基础参数和 feature 重复同一
    `-D` 选项；CONNECT 在 `CMakeLists.txt:16` 对 `PLUGIN_CONNECT=NO` 直接返回，未启用时
    不会探测 LibXml2）。新增 feature `connect`，`needs = ["libxml2"]`；启用时写
    `-DPLUGIN_CONNECT=DYNAMIC`、`-DCMAKE_DISABLE_FIND_PACKAGE_LibXml2=OFF`、
    `-DCONNECT_WITH_LIBXML2=ON`、`-DCONNECT_WITH_{ODBC,MONGO,JDBC}=OFF`，以及
    `-DLIBXML2_INCLUDE_DIR={dep:libxml2}/include/libxml2`、
    `-DLIBXML2_LIBRARY={dep:libxml2}/lib/libxml2.so`；未选中时写
    `-DPLUGIN_CONNECT=NO` 和 `CONNECT_WITH_{LIBXML2,ODBC,MONGO,JDBC}=OFF`。
  - 构建/产物验证：11.4.14 / 12.3.4 独立临时项目根 `phprt install ... --feature connect`
    和 `phprt audit` 通过；CMake 日志确认 `Found LibXml2: .../libxml2.so (found version
    "2.15.4")`、`CONNECT_LIBXML2` 开启、`CONNECT_ODBC/JDBC/MONGODB` 关闭；
    `ha_connect.so` 的 `DT_NEEDED` 只多出 `libxml2.so.16` 和 `libz.so.1`，rpath 为
    `$ORIGIN:$ORIGIN/..:$ORIGIN/../phprt`，均解析到安装树 `lib/phprt/`，未链接
    ODBC/Mongo/JVM；`mariadbd` 和 `lib/libmariadb.so.3` 不直接链接 libxml2。
  - 功能测试：`share/connect-test.sh` 在 11.4.14 / 12.3.4 均通过——加载 `ha_connect` 后
    插件 `ACTIVE`、`CONNECT` 引擎 `SUPPORT=YES`；CSV 表写入后查询为
    `2\t1:alpha,2:beta` 且数据目录生成 `csv_t.csv` 含 `alpha`；XML 表用
    `OPTION_LIST='rownode=row,xmlsup=libxml2'` 读取 `data.xml` 得到 `2\t1:alpha,2:beta`；
    JSON 表写入/读取同样得到 `2\t1:alpha,2:beta`；核心 `smoke-test.sh` 通过。
  - 构建警告：两个版本均出现 13 条来自上游 `storage/connect` 的 GCC 警告（`ha_connect.cc`
    dangling-else、`csort.h` array-bounds、`filter.cpp` stringop-truncation、`json.cpp`
    return-local-addr/uninitialized、`bson.cpp` return-local-addr、`tabxml.cpp`
    maybe-uninitialized）；未导致构建失败，本次未修改上游源码，原因未查，CSV/XML/JSON
    功能测试通过，其他代码路径影响未验证；完整列表见 `share/NOTES.md`。
  - 边界：ODBC / Mongo / JDBC 在 feature 中显式关闭，未测试外部数据库连接；ZIP /
    REST / XMAP / BSON / VCT 虽按上游默认编译，但未单独测试。

- **`spider`（2027-01-02 已完成，11.4 / 12.3 均验证）**
  - 依赖：无新增依赖；`storage/spider/CMakeLists.txt` 只定义 `SPIDER_SOURCES` 并调用
    `MYSQL_ADD_PLUGIN(spider ... STORAGE_ENGINE MODULE_ONLY)`，源码无 `FIND_PACKAGE`
    或额外 `LINK_LIBRARIES`，仅在 `PLUGIN_PARTITION=NO` 时跳过构建（核心
    `PLUGIN_PARTITION=STATIC`，未禁用）。
  - 源码核对：11.4 / 12.3 的 `storage/spider/CMakeLists.txt` 无差异；插件声明名
    `SPIDER`（`spd_param.cc:2547` / `:2549`），输出 `lib/plugin/ha_spider.so`；插件使用
    `mysql.h` 客户端 API（`spd_db_mysql.cc`），CMake 不链接 `libmariadb`；仓库自带的
    `spider.cnf` 只是注释示例，STANDALONE 安装树未安装它。
  - recipe：基础 configure 移除 `-DPLUGIN_SPIDER=NO`；新增 feature `spider`，启用时写
    `-DPLUGIN_SPIDER=DYNAMIC`，未启用时写 `-DPLUGIN_SPIDER=NO`，产物
    `lib/plugin/ha_spider.so`。
  - 构建/产物验证：11.4.14 / 12.3.4 独立临时项目根 `phprt install ... --feature spider`
    和 `phprt audit` 通过；`ha_spider.so` 的 `DT_NEEDED` 只有系统库
    `libstdc++.so.6` / `libm.so.6` / `libgcc_s.so.1` / `libc.so.6`，无缺失动态库，
    不直接链接 `libmariadb`；两个版本构建过程 `storage/spider` 均无编译警告。
  - 功能测试：`share/spider-test.sh` 在 11.4.14 / 12.3.4 均通过——启动临时服务，
    `INSTALL SONAME 'ha_spider'` 后插件 `ACTIVE`、`SPIDER` 引擎 `SUPPORT=YES`；
    `SET GLOBAL spider_same_server_link=1`，通过 `CREATE SERVER ... FOREIGN DATA
    WRAPPER mysql OPTIONS (host 'localhost', user 'root', socket '<tmp socket>')` 和
    `CREATE TABLE ... ENGINE=SPIDER COMMENT='wrapper "mysql", srv "spider_srv", database
    "spider_test", table "backend"'` 连接同实例后端 InnoDB 表；通过 Spider 表读取
    `2	1:one,2:two`，执行插入/更新/删除后 Spider 表和后端表均为
    `2	2:updated,3:three`；核心 `smoke-test.sh` 通过。
  - 边界：只验证单个本地 MariaDB 后端和 Unix socket；未测试远程 TCP 后端、多后端/
    分片、Spider 分区表、UDF 和 Spider 内部系统表操作；`spider.cnf` 未安装。

- **`mroonga`（2027-01-02 已完成，11.4 / 12.3 均验证）**
  - 依赖：无新增依赖；使用 `storage/mroonga/vendor/groonga` 内置 Groonga。源码
    `storage/mroonga/CMakeLists.txt` 在 bundled 模式下设 `GRN_EMBED=ON` /
    `MRN_GROONGA_EMBED=ON`，同时嵌入 `groonga-normalizer-mysql`，产物是静态嵌入
    Groonga 的 `ha_mroonga.so`。
  - 源码/选项核对：11.4.14 / 12.3.4 的 `storage/mroonga` 结构一致；插件声明名
    `Mroonga`（`ha_mroonga.cpp:2106`），并额外声明 `mroonga_stats` I_S 插件；安装数据
    目录为 `share/mroonga`（`INSTALL_MYSQLSHAREDIR` 在 STANDALONE 为 `share`）。
    Groonga CMake 的可选组件默认 `auto` 探测宿主
    zlib/LZ4/MeCab/KyTea/libstemmer/ZeroMQ/libevent/MessagePack/mruby，必须显式关闭。
  - recipe：基础 configure 移除 `-DPLUGIN_MROONGA=NO`；新增 feature `mroonga`，启用时写
    `-DPLUGIN_MROONGA=DYNAMIC`、`-DGRN_WITH_ZLIB=no`、`-DGRN_WITH_LZ4=no`、
    `-DGRN_WITH_MECAB=no`、`-DGRN_WITH_KYTEA=no`、`-DGRN_WITH_LIBSTEMMER=no`、
    `-DGRN_WITH_ZEROMQ=no`、`-DGRN_WITH_LIBEVENT=no`、
    `-DGRN_WITH_MESSAGE_PACK=no`、`-DGRN_WITH_MRUBY=OFF`；未启用时写
    `-DPLUGIN_MROONGA=NO`。artifacts 为 `lib/plugin/ha_mroonga.so`、
    `share/mroonga/install.sql`、`share/mroonga/uninstall.sql`。
  - 构建/产物验证：11.4.14 / 12.3.4 独立临时项目根 `phprt install ... --feature
    mroonga` 和 `phprt audit` 通过；CMakeCache 确认上述 `GRN_WITH_*` 均为 `no`/`OFF`、
    `GRN_EMBED=ON`；`ha_mroonga.so`（约 6 MB）的 `DT_NEEDED` 只有系统库
    `libstdc++.so.6`/`libm.so.6`/`libgcc_s.so.1`/`libc.so.6`，无缺失动态库，无宿主
    zlib/LZ4/MeCab/etc 依赖；同时安装 `share/mroonga/{install.sql,uninstall.sql,AUTHORS,COPYING}`。
  - 功能测试：`share/mroonga-test.sh` 在 11.4.14 / 12.3.4 均通过——`INSTALL PLUGIN
    mroonga SONAME 'ha_mroonga.so'` 后插件 `ACTIVE`、`MROONGA` 引擎 `SUPPORT=YES`；
    创建 `ENGINE=Mroonga` 表和 FULLTEXT 索引（`TokenBigramSplitSymbolAlphaDigit` 分词器），
    英文查询 `Mroonga` 命中 id 1、日文查询 `天気` 命中 id 3；更新 id 1 正文后旧词
    `MariaDB` 不再命中、新词 `updated` 命中 id 1；删除 id 2 后 `Spider` 不再命中且表
    剩 2 行；核心 `smoke-test.sh` 通过；两个版本 `storage/mroonga`/内嵌 Groonga 均无编译警告。
  - 边界：只验证默认存储模式和该分词器的英文/日文布尔全文检索；未测试 wrapper 模式
    （`COMMENT='ENGINE "InnoDB"'`）、其他分词器/归一化器、`install.sql` 的 UDF、
    `mroonga_stats` 插件，以及被关闭的 MeCab/stemmer/ZMQ/libevent/msgpack/zlib/LZ4
    扩展功能。

## 5. 风险与待确认事项

1. **spec 版本差异**：本地 Fedora spec 是 10.11.18；11.4/12.3 的实际选项和默认值
   已在第 3 节按源码核对。Spack 当前只列 13.1.2 和 11.8.10，与 11.4/12.3 版本线
   选择无关，不据此否定 11.4/12.3。
2. **fmt 版本差与离线构建**：`fmt` 11.2.0 已作为 managed dep 验收通过且 MariaDB 的
   原始 header-only 探测代码通过；但 11.4/12.3 对现代 GCC 的 bundled 版本是 12.2.0，
   Phase 2 完整编译 `sql/item_strfunc.cc` 仍需确认 11.2.0 的 API 兼容性。上游
   `WITH_LIBFMT=bundled` 会在线下载，phprt 继续用 `WITH_LIBFMT=system` +
   `LIBFMT_INCLUDE_DIR`，不触发在线下载。
3. **头文件/宿主库选择**：`libedit` 需要 managed `ncurses` 的 `include/ncurses`
   路径且 `WITH_READLINE=OFF` 会先尝试系统 readline；`libxcrypt` 的 `crypt()` 与
   `crypt.h` 也容易被宿主库满足。Phase 2 必须显式传入 managed 前缀/缓存变量并核对
   configure 最终选中的库路径。
4. **Linux AIO 选择**：libaio 和 liburing 两者都已通过 runtime-lib 验证；11.4/12.3
   要求至少一个，且两者都存在时 tpool 会同时编译两个后端；Phase 2 需决定默认暴露
   哪个（或两个），并用启动日志/构建输出确认实际使用的 AIO 实现。
5. **systemd 依赖是 `libsystemd` 不是 `systemd`**：MariaDB `cmake/systemd.cmake`
   用 `pkg-config libsystemd` 和 `systemd/sd-daemon.h`/`sd_notify`，与 GreatSQL 的
   `systemd.pc` 检查不同；已在 `systemd` feature 里给 `packages/tools/pkg-config`
   增加 `libsystemd` 检查并在镜像包映射中区分 Fedora `systemd-devel` / Debian
   `libsystemd-dev`。
6. **补丁不能照搬 Fedora**：`mariadb-ownsetup.patch`、`scripts`、`libfmt`、`mtr`
   等是 Fedora RPM 路径/打包适配；phprt 应先实测，只引入真正需要的兼容补丁，
   并保持 `prepare` 幂等。
7. **构建器/架构差异**：GCC 15、Clang 21、LTO、CONFIG 下的 MariaDB 可能需要额外
   编译选项或 prepare；ARM 页大小和 jemalloc 兼容性也要单独记录。
8. **产品默认能力范围**：第一阶段是否关闭 embedded、mariabackup、RocksDB、OQGraph、
   CONNECT 等要按实际依赖和体积决定；如果决定启用其中某项，先补对应依赖库再开
   feature，不在产品 recipe 里引宿主库。

## 6. 下一步

Phase 0 / Phase 1 / Phase 2 核心产品与 Phase 3 的 `systemd`、`jemalloc`、
`mariabackup`、四个压缩 provider feature、`client-zstd` feature、`rocksdb` feature、
`connect` feature、`spider` feature 和 `mroonga` feature 已完成，下一步：
1. 其他存储引擎/插件（OQGraph、Sphinx、Galera/WSREP、ColumnStore 等）按同样顺序：
   先依赖 runtime-lib，再 feature 配置、构建验证、更新 `share/` 与手册；
2. 可选继续考虑其他可选插件等独立 feature。
