# PostgreSQL / PostGIS / pgvector 手册

这篇只写 `pgsql` 产品以及 `postgis` / `pgvector` 组件专用的安装、初始化、运行、功能支持和已知限制。
通用的下载、离线、代理、全局安装、输出和 `scheme` 参数见 [USER.md](USER.md)。

## 1. 安装

### 1.1 PostgreSQL

```bash
phprt install pgsql@18
phprt install pgsql@19
.phprt/pgsql-18.7/bin/postgres --version    # PostgreSQL 18.7
.phprt/pgsql-19.0/bin/postgres --version    # PostgreSQL 19.0
```

安装树按 `pgsql-<补丁>/` 区分。当前只声明并验证 18 / 19 两条线，源码包来自
`https://ftp.postgresql.org/pub/source/`。

默认启用并构建：

- OpenSSL 3.5、zlib-ng-compat 2.3、ICU 73.2、LZ4 1.10、Zstd 1.6
- libxml2 2.15、libxslt 1.1、libedit 3.1（`--with-libedit-preferred`）、ncurses 6.5
- libuuid 1.0（`--with-uuid=e2fs`）
- `world-bin` / `install-world-bin`，包含 contrib，不构建文档

依赖按“兼容优先，其次该线最新补丁”选择；当前使用已验证兼容线，没有直接切到未验证的
OpenSSL 4.0 / ICU 77+ 线。

当前不默认启用：LDAP、GSSAPI/Kerberos、PAM、PL/Python、PL/Tcl、NLS。
LLVM JIT、liburing、libcurl、libnuma、SELinux、systemd、PL/Perl 作为默认关闭的可选
feature 提供，见第 8～12 节。

可核对 configure 参数和扩展开发材料：

```bash
.phprt/pgsql-18.7/bin/pg_config --configure
.phprt/pgsql-18.7/bin/pg_config --pkglibdir --sharedir --includedir-server --pgxs
```

### 1.2 PostGIS

PostGIS 是 `pgsql` 的外部组件，默认不安装；需要显式加入：

```bash
phprt add pgsql@18 postgis
# 或：phprt install pgsql@18 --component postgis
```

当前 `postgis` 组件为 3.6.4，使用 `pgsql` 安装树的 `pg_config` 构建，依赖：

- GEOS 3.14.1
- PROJ 9.6.2（复用 sqlite 3.55，嵌入/使用 PROJ 数据）
- JSON-C 0.18
- protobuf-c 1.5.2
- libxml2 2.15
- PCRE2 10.49（address_standardizer）

配置先只启用 core、topology、tiger geocoder、address_standardizer；关闭
`--without-raster`、`--without-sfcgal`、`--without-gui`。

### 1.3 pgvector

pgvector 也是 `pgsql` 的外部组件，默认不安装：

```bash
phprt add pgsql@18 pgvector
# 或：phprt install pgsql@18 --component pgvector
```

当前组件版本为 1.0.0，支持 `pgsql` 18 / 19（上游 1.0.0 要求 PostgreSQL 15+），
无外部依赖。它没有 configure，使用 PGXS Makefile，由 `pgsql` profile 的 `pgxs` 模式
调用 `make PG_CONFIG={tree}/bin/pg_config` 构建和安装。

安装产物：`lib/vector.so`、`share/extension/vector*`。

初始化后：

```sql
CREATE EXTENSION vector;
```

## 2. 初始化、启动和连接

用普通用户运行，不要把数据目录放在安装树里：

```bash
T=.phprt/pgsql-18.7
RUN=/tmp/pgsql-run
mkdir -p "$RUN"

"$T/bin/initdb" -D "$RUN/data" -U postgres -A trust --no-locale -E UTF8
"$T/bin/pg_ctl" -D "$RUN/data" -l "$RUN/postgres.log" \
    -o "-k $RUN -p 5432" -w start
"$T/bin/psql" -h "$RUN" -p 5432 -U postgres -d postgres
"$T/bin/pg_ctl" -D "$RUN/data" -m fast -w stop
```

PostGIS 初始化后：

```sql
CREATE EXTENSION postgis;
SELECT postgis_version();
-- 3.6 USE_GEOS=1 USE_PROJ=1 USE_STATS=1
```

当前安装还提供命令行工具 `shp2pgsql`、`pgsql2shp`、`pgtopo_import`、`pgtopo_export`、
`postgis`、`postgis_restore`；没有 `shp2pgsql-gui`。

## 3. PostGIS 功能支持情况

在 `pgsql@18` 和 `pgsql@19` + PostGIS 3.6.4 上逐项执行 SQL 验证的结果一致：

| 功能 | 支持情况 | 验证内容 / 说明 |
| --- | --- | --- |
| PostGIS core | 支持 | `postgis_version()` = `3.6 USE_GEOS=1 USE_PROJ=1 USE_STATS=1` |
| 几何类型与输入输出 | 支持 | Point / LineString / Polygon / MultiPoint / GeometryCollection、EWKT / EWKB / SRID |
| GEOS 几何运算 | 支持 | Distance、Buffer、Intersection、Contains、IsValid、Centroid、ConvexHull、Simplify、Delaunay、Voronoi |
| PROJ 坐标转换 | 支持 | EPSG 4326 → 3857 / 32633、`ST_DistanceSphere`、geography 距离 |
| JSON-C（GeoJSON） | 支持 | `ST_AsGeoJSON` / `ST_GeomFromGeoJSON` |
| libxml2（GML/KML） | 支持 | `ST_GeomFromGML` / `ST_AsGML` / `ST_GeomFromKML` / `ST_AsKML` |
| protobuf-c（MVT/Geobuf） | 支持 | `ST_AsMVT`、`ST_AsMVTGeom`、`ST_AsGeobuf`；PostGIS 3.6 本身没有 `ST_FromGeobuf` |
| GiST 空间索引 | 支持 | `&&`、`ST_DWithin` 查询命中 |
| address_standardizer | 支持 | `parse_address`、`standardize_address`，需要 `address_standardizer_data_us` 数据扩展 |
| topology | 支持 | `CreateTopology`、`ST_AddIsoNode`、拓扑元数据表 |
| tiger geocoder | 部分支持 | 扩展可创建，`normalize_address` 可用；未加载 Tiger 数据集，未测试实际 geocode |
| postgis_raster / GDAL | 不支持（当前未构建） | `CREATE EXTENSION postgis_raster` 报 `extension "postgis_raster" is not available` |
| postgis_sfcgal / SFCGAL | 不支持（当前未构建） | `CREATE EXTENSION postgis_sfcgal` 报 `extension "postgis_sfcgal" is not available` |
| GUI（shp2pgsql-gui） | 不支持（当前关闭） | configure 传了 `--without-gui`；命令行 shp2pgsql 可用 |

## 4. pgvector 功能支持情况

在 `pgsql@18` 和 `pgsql@19` + pgvector 1.0.0 上验证：

| 功能 | 支持情况 | 验证内容 |
| --- | --- | --- |
| `CREATE EXTENSION vector` | 支持 | `extversion` = `1.0.0` |
| `vector` 类型与距离操作符 | 支持 | `<->`（L2）、`<=>`（cosine）、`<#>`（inner product） |
| `halfvec` / `sparsevec` / `bit` | 支持 | 类型创建与距离运算；bit 的 Hamming 距离操作符是 `<~>` |
| HNSW 索引 | 支持 | `USING hnsw` 创建成功，`EXPLAIN` 走 Index Scan |
| IVFFlat 索引 | 支持 | `USING ivfflat` 创建成功 |
| 上游 SQL 回归 | 支持 | `make installcheck` 14/14 通过（18 和 19 均通过） |
| TAP 测试 | 未跑 | 只跑了 PGXS `installcheck`，未跑 `prove_installcheck` |

## 5. 发现的问题与待确认

1. **PROJ 数据路径（已验证，无问题）**：`postgis_full_version()` 在
   `.phprt/opt/proj-.../share/proj/proj.db` 存在时显示该 opt 路径；已实测把
   `.phprt/opt/proj-9.6.2-...` 移走后，`ST_Transform` 仍返回相同结果，
   `DATABASE_PATH` 切换为内嵌资源（`file:/proj.db?...`）。PROJ 的
   `EMBED_RESOURCE_FILES=ON` 生效，删除 / 移走 opt 不影响 PostGIS 坐标转换。
   记录见 `tests/ci/history/20270101-2140-proj-reloc/`。
2. **PostGIS 回归套件**：已跑 core 13 项、topology 8 项、address_standardizer 5 项，
   在 `pgsql@18` 和 `pgsql@19` 上全部通过；未跑完整套件（全部 core/loader/dumper、
   upgrade、raster/sfcgal 等）。记录见 `tests/ci/history/20270101-2230-postgis-regress/`。
3. **tiger geocoder 只做了部分验证**：只确认扩展创建和 `normalize_address` 可用；
   实际 geocode 需要额外 Tiger 数据集，当前未安装、未测试。
4. **pgsql@19 的 PostGIS（已验证）**：`pgsql@19` 上的 PostGIS 3.6.4 已实际构建，
   `features.sql` 的 29 项支持检查与 `pgsql@18` 一致通过；记录见
   `tests/ci/history/20270101-2150-pgsql19-postgis/`。
5. **raster / SFCGAL 后置**：raster 需要 GDAL，SFCGAL 需要 CGAL/Boost/GMP/MPFR；当前
   按计划后置，不默认接入，`postgis_raster` / `postgis_sfcgal` 不可用是预期结果。
6. **`ST_FromGeobuf` 不存在**：这是 PostGIS 3.6 上游没有该函数，不是本安装缺文件；
   Geobuf 输出 `ST_AsGeobuf` 可用。

## 6. 验收记录

- `pgsql@18` 基础能力：`tests/ci/history/20270101-2050-pgsql-basic/`
- `pgsql@19` 构建：`tests/ci/history/20270101-2100-pgsql19/`
- PostGIS core 组件：`tests/ci/history/20270101-2120-pgsql-postgis/`
- PostGIS 功能支持度：`tests/ci/history/20270101-2130-postgis-features/`
- pgsql@19 PostGIS 构建与烟测：`tests/ci/history/20270101-2150-pgsql19-postgis/`
- PostGIS 拆分依赖：`tests/ci/history/20270101-2040-postgis-deps/`
- PROJ 数据路径 / opt 可删验证：`tests/ci/history/20270101-2140-proj-reloc/`
- PostGIS 上游回归子集：`tests/ci/history/20270101-2230-postgis-regress/`
- pgvector 接入与回归：`tests/ci/history/20270101-2300-pgvector/`
- PHP 关联测试：`tests/ci/history/20270101-2340-pgsql-php/`
- LLVM JIT（宿主 LLVM）：`tests/ci/history/20270102-1230-pgsql-llvm-jit/`
- liburing（io_uring 异步 I/O）：`tests/ci/history/20270102-1300-pgsql-liburing/`
- libcurl（libpq OAuth 2.0 客户端流程）：`tests/ci/history/20270102-1437-pgsql-libcurl/`
- libnuma / SELinux / systemd：`tests/ci/history/20270102-1905-pgsql-system-features/`
- systemd --user 启动测试：`tests/ci/history/20270102-2010-pgsql-systemd-user/`
- PL/Perl（plperl）：`tests/ci/history/20270102-2352-pgsql-plperl/`

## 7. PHP 关联测试

`packages/product/pgsql/share/` 提供 PHP 连接 PostGIS / pgvector 的烟测脚本：

```bash
PHP_BIN=/path/to/php bash packages/product/pgsql/share/php-integration-test.sh
```

要求 `PHP_BIN` 启用了 `pgsql` 和 `pdo_pgsql` 扩展。脚本会启动临时 `pgsql@18` 实例，
通过 pgsql 和 PDO pgsql 两种方式验证：

- PostGIS：`postgis_version()`、`ST_Distance()`、`ST_AsGeoJSON()`
- pgvector：`vector(3)` 最近邻查询、参数化距离查询

通过时输出 `PHP_INTEGRATION_OK`。

## 8. LLVM JIT（可选 feature）

LLVM JIT 默认关闭，作为产品 feature `llvm` 提供：

```bash
phprt install pgsql@18 --feature llvm --reinstall
phprt install pgsql@19 --feature llvm --reinstall
```

开启后需要宿主系统提供：

- `llvm-config` >= 14（`phprt plan` 阶段检查）
- `clang`（生成 JIT 内联所需 bitcode）
- LLVM 开发头文件/库和运行时共享库

feature 会追加 `--with-llvm`，并把 pgsql 直接依赖的头文件目录通过 `--with-includes`
传给 configure。原因是 PostgreSQL 的 bitcode `.bc` 规则直接调用 `CLANG`，不经过
phprt 的 ccwrap；显式传入后，默认 gcc 工具链和 `--toolchain clang` 都能生成 bitcode。

推荐需要版本一致时配合 `--toolchain clang` 使用；它提供 clang/llvm-* 命令，
但不提供 `llvm-config` 和 LLVM 开发库，这些仍由 `llvm` feature 的宿主检查负责。

安装产物增加：

- `lib/llvmjit.so`
- `lib/llvmjit_types.bc`

限制：`llvmjit.so` 动态依赖宿主 `libLLVM.so.XX`，因此开启 `llvm` 的安装树
**不满足纯 product-local 自包含/可搬迁**；目标机需要匹配的 LLVM 运行时。
默认关闭时不生成这些文件，也不影响默认构建。

运行时验证：

```sql
SHOW jit_provider;          -- llvmjit
SELECT pg_jit_available();  -- t
SET jit = on;               -- PostgreSQL 19 默认 jit=off，必须显式打开
SET jit_above_cost = 0;
SET jit_inline_above_cost = 0;
SET jit_optimize_above_cost = 0;
CREATE TEMP TABLE jit_t AS SELECT i AS x FROM generate_series(1, 200000) AS i;
EXPLAIN (ANALYZE, COSTS ON) SELECT sum(x) FROM jit_t WHERE x > 0;
```

执行计划中出现 `JIT:`、`Functions: ...`、`Options: Inlining true, Optimization true,`
`Expressions true, Deforming true` 和 `Timing: Generation ...`。注意 `EXPLAIN` 的
JIT 段只在 `COSTS` 打开时显示（未写 `COSTS OFF`）。

PostgreSQL 18 默认 `jit=on`、`jit_above_cost=100000`；PostgreSQL 19 上游默认改为
`jit=off`、`jit_above_cost=0`，烟测脚本对两个版本都显式设置 `jit=on` 和阈值。

share 烟测脚本：

```bash
TREE=.phprt/pgsql-18.7 bash packages/product/pgsql/share/llvm-jit-test.sh
TREE=.phprt/pgsql-19.0 PORT=55448 RUN=/tmp/opencode/pgsql-llvm-jit-19 \
  bash packages/product/pgsql/share/llvm-jit-test.sh
```

脚本检查 `llvmjit.so` / `llvmjit_types.bc`、宿主 `libLLVM` 解析、启动临时实例执行上面的
查询并检查 `JIT:` 段，通过时输出 `LLVM_JIT_OK`。

## 9. liburing / io_uring（可选 feature）

PostgreSQL 18/19 的异步 I/O 支持 `io_method=io_uring`，但需要 `--with-liburing` 构建。
`pgsql` 提供默认关闭的产品 feature `liburing`：

```bash
phprt install pgsql@18 --feature liburing --reinstall
phprt install pgsql@19 --feature liburing --reinstall
```

- feature 依赖 managed `liburing` 2.15（shared 变体），并追加 `--with-liburing`。
- `requires.platform = cfg(target_os = "linux")`：非 Linux 平台不可用。
- 运行时 `postgres` 链接树内 `lib/phprt/liburing.so.2`，`ldd` 不应出现 `not found`。
- `pg_config --configure` 包含 `--with-liburing`，`include/server/pg_config.h`
  定义 `USE_LIBURING 1`。

`io_method` 是 postmaster 级 GUC，PG 18/19 默认都是 `worker`；启用 liburing 后枚举
才包含 `io_uring`：

```bash
T=.phprt/pgsql-18.7
RUN=/tmp/pgsql-uring
mkdir -p "$RUN"
"$T/bin/initdb" -D "$RUN/data" -U postgres -A trust --no-locale -E UTF8
"$T/bin/pg_ctl" -D "$RUN/data" -l "$RUN/postgres.log" \
  -o "-k $RUN -p 55449 -c io_method=io_uring" -w start
"$T/bin/psql" -h "$RUN" -p 55449 -U postgres -d postgres -c "SHOW io_method;"
"$T/bin/pg_ctl" -D "$RUN/data" -m fast -w stop
```

运行期要求 Linux 5.1+ 内核且允许 io_uring；容器 / seccomp 可能禁止 io_uring，
此时以 `io_method=io_uring` 启动会失败，这是运行环境限制，不是构建问题。
默认关闭时不追加 `--with-liburing`，`io_uring` 枚举不可用。

share 烟测脚本：

```bash
TREE=.phprt/pgsql-18.7 bash packages/product/pgsql/share/io-uring-test.sh
TREE=.phprt/pgsql-19.0 PORT=55450 RUN=/tmp/opencode/pgsql-io-uring-19 \
  bash packages/product/pgsql/share/io-uring-test.sh
```

脚本检查 `--with-liburing`、`postgres` 的 `liburing` 链接，以 `io_method=io_uring`
启动临时实例，执行 2 万行表写入 / 扫描 / `CHECKPOINT` / `pg_aios` 查询，通过时输出
`IO_URING_OK`。

## 10. libcurl（libpq OAuth 2.0 客户端流程，可选 feature）

PostgreSQL 18/19 的 libpq 支持 OAuth 2.0 Device Authorization 客户端流程，但需要
`--with-libcurl` 构建。`pgsql` 提供默认关闭的产品 feature `libcurl`：

```bash
phprt install pgsql@18 --feature libcurl --reinstall
phprt install pgsql@19 --feature libcurl --reinstall
```

- feature 依赖 managed `libcurl` 8.24（shared 变体），追加 `--with-libcurl`。
- 平台默认 `[dep_options.libcurl]` 启用 `ssl` / `nghttp2` / `zlib` / `libidn2`；
  PostgreSQL configure 要求 libcurl >= 7.61.0，并检查 libcurl 支持异步 DNS
  （`CURL_VERSION_ASYNCHDNS`）。
- `libpq.so` 不直接链接 libcurl；启用后安装独立 OAuth 模块：
  - PostgreSQL 18：`lib/libpq-oauth-18.so`
  - PostgreSQL 19：`lib/libpq-oauth.so`
  - 两种版本都安装静态库 `lib/libpq-oauth.a`
- libpq 在服务端要求 OAuth 时用 `dlopen()` 加载该模块；模块链接树内
  `lib/phprt/libcurl.so.4`，`libcurl` 的传递依赖（`libnghttp2`、`libidn2`、
  `libunistring`、OpenSSL 等）随产品树收集并写 rpath。
- `pg_config.h` 定义 `USE_LIBCURL 1`、`HAVE_LIBCURL 1`。

限制：pgsql 当前不启用 `--with-python`，PostgreSQL configure 会提示 OAuth 支持测试
需要 `--with-python`；默认烟测不启动外部 OAuth 授权服务器，只验证构建产物、
模块链接隔离、libcurl 树内解析和 libpq 基本连接。

share 烟测脚本：

```bash
TREE=.phprt/pgsql-18.7 bash packages/product/pgsql/share/libcurl-oauth-test.sh
TREE=.phprt/pgsql-19.0 PORT=55452 RUN=/tmp/opencode/pgsql-libcurl-19 \
  bash packages/product/pgsql/share/libcurl-oauth-test.sh
```

脚本检查 `--with-libcurl`、`libpq-oauth*.so` / `libpq-oauth.a`、模块到树内
`libcurl.so.4` 的解析、`libpq.so` 不直接链接 libcurl，并启动临时实例执行基本查询，
通过时输出 `LIBCURL_OK`。默认关闭时没有 `--with-libcurl`，不生成 libpq OAuth 模块。

## 11. 系统集成 feature（libnuma / SELinux / systemd）

三个 feature 都默认关闭，可分别或一起开启：

```bash
phprt install pgsql@18 --feature libnuma --reinstall
phprt install pgsql@18 --feature selinux --reinstall
phprt install pgsql@18 --feature systemd --reinstall
# 或组合：
phprt install pgsql@18 --feature libnuma,selinux,systemd --reinstall
```

### 11.1 libnuma

- 追加 `--with-libnuma`，依赖 managed `libnuma` 2.0.19（numactl 源码，提供
  `numa.h` / `numaif.h` / `libnuma.so` / `numa.pc`）。
- 安装树内 `lib/phprt/libnuma.so.1`；`pg_config.h` 定义 `USE_LIBNUMA 1`、
  `HAVE_LIBNUMA 1`。
- 运行时 `SELECT pg_numa_available();` 返回布尔值；宿主或容器不支持 NUMA 时返回
  `false`，不影响启动。
- share 脚本：

```bash
TREE=.phprt/pgsql-18.7 bash packages/product/pgsql/share/numa-test.sh
```

检查 configure 参数、`USE_LIBNUMA`、`postgres` 的树内 `libnuma.so.1` 解析和
`pg_numa_available()` 查询，通过时输出 `NUMA_OK`。

### 11.2 SELinux（sepgsql）

- 追加 `--with-selinux`，需要宿主 libselinux-devel（feature 通过 pkg-config 模块
  `libselinux` 检查）。
- 构建并安装 contrib/sepgsql：`lib/sepgsql.so`、`share/contrib/sepgsql.sql`。
- `sepgsql.so` 链接宿主 `libselinux.so.1`（不复制到产品树）。
- 实际启用 sepgsql 需要 SELinux 策略、在 `postgresql.conf` 设置
  `shared_preload_libraries = '$libdir/sepgsql'` 并加载 `sepgsql.sql`；烟测只验证
  构建产物、链接和普通连接，不启用 SELinux 策略。

```bash
TREE=.phprt/pgsql-18.7 bash packages/product/pgsql/share/selinux-test.sh
```

通过时输出 `SELINUX_OK`。

### 11.3 systemd

- 追加 `--with-systemd`，需要宿主 systemd-devel / libsystemd（feature 通过 pkg-config
  模块 `libsystemd` 检查）。
- `pg_config.h` 定义 `USE_SYSTEMD 1`，`postgres` 链接 `libsystemd`（运行时解析宿主
  `libsystemd.so.0`）。
- postmaster 在启动完成和关闭时通过 `sd_notify()` 发送 `READY=1` / `STOPPING=1`；
  `NOTIFY_SOCKET` 由 systemd 服务或测试监听器提供。

```bash
TREE=.phprt/pgsql-18.7 bash packages/product/pgsql/share/systemd-test.sh
```

脚本用 python3 建立临时 Unix datagram socket 作为 `NOTIFY_SOCKET`，启动实例后检查
收到 `READY=1` 和 `STOPPING=1`，通过时输出 `SYSTEMD_OK`。

systemd --user 启动测试：

```bash
TREE=.phprt/pgsql-18.7 bash packages/product/pgsql/share/systemd-user-test.sh
```

脚本用 `systemd-run --user --unit=... --collect --property=Type=notify` 启动临时
user service（`postgres -D ... -c unix_socket_directories=... -c port=...`），检查
unit `ActiveState=active`、`Type=notify`、`MainPID` 是 postgres，并用 `psql`
建表查询；随后 `systemctl --user stop` 确认 postgres 退出，通过时输出
`SYSTEMD_USER_OK`。需要可用的 `systemd --user` manager 和 `XDG_RUNTIME_DIR`；
可用 `UNIT` / `PORT` / `RUN` 覆盖测试单元名、端口和运行目录。

三个 feature 默认关闭时都不追加对应 configure 参数；`libnuma` 不生成，`selinux`
不生成 `sepgsql.so` / `sepgsql.sql`，`systemd` 不链接 libsystemd、不定义
`USE_SYSTEMD`。

## 12. PL/Perl（可选 feature）

PL/Perl / PL/PerlU 是默认关闭的产品 feature `plperl`：

```bash
phprt install pgsql@18 --feature plperl --reinstall
phprt install pgsql@19 --feature plperl --reinstall
```

- 追加 `--with-perl`，不新增 phprt 依赖，使用宿主 Perl。
- 宿主需要：
  - Perl 配置 `useshrplib = yes`（存在共享 `libperl.so`）
  - `CORE/perl.h` 等 Perl 头文件
  - `ExtUtils::Embed` 模块
- 产物：
  - `lib/plperl.so`
  - `share/extension/plperl.control` / `plperl--1.0.sql`
  - `share/extension/plperlu.control` / `plperlu--1.0.sql`
- `plperl.so` 动态链接宿主 `libperl.so`（不复制到产品树），开启后产品树依赖宿主
  Perl 运行时；默认关闭时不生成这些文件，也不影响普通 pgsql 产品。

使用示例：

```sql
CREATE EXTENSION plperl;
CREATE FUNCTION perl_add(a int, b int) RETURNS int LANGUAGE plperl AS $$
    return $_[0] + $_[1];
$$;
SELECT perl_add(2, 3);  -- 5
```

`plperlu` 是 untrusted PL/Perl，可执行更多不安全操作，只应由超级用户安装和使用：

```sql
CREATE EXTENSION plperlu;
CREATE FUNCTION perl_upper(s text) RETURNS text LANGUAGE plperlu AS $$
    return uc($_[0]);
$$;
SELECT perl_upper('abc');  -- ABC
```

share 烟测脚本：

```bash
TREE=.phprt/pgsql-18.7 bash packages/product/pgsql/share/plperl-test.sh
TREE=.phprt/pgsql-19.0 PORT=55462 RUN=/tmp/opencode/pgsql-plperl-19 \
  bash packages/product/pgsql/share/plperl-test.sh
```

脚本检查 `--with-perl`、PL/Perl / PL/PerlU 产物、`plperl.so` 的 `libperl` 链接，
启动临时实例创建扩展和函数并验证结果，通过时输出 `PLPERL_OK`。
