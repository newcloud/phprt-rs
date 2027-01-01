# 2027-01-01 21:20 pgsql@18 PostGIS core 组件

新增 `pgsql` 产品的 `postgis` 外部组件，先只做 PostGIS core，不启用 raster（GDAL）
和 SFCGAL。

## 改动

- 新增 `packages/components/pgsql/postgis/`：
  - `package.toml`：`compat."3.6"`，支持 `pgsql` 系列 18 / 19；依赖约束 `geos` 3.14、
    `proj` 9.6、`json-c` 0.18、`protobuf-c` 1.5、`libxml2` 2.15、`pcre2` 10.49。
  - `source.toml`：PostGIS 3.6.4，上游 `download.osgeo.org/postgis/source/`。
  - `postgis.star`：standalone 组件，configure 使用 `pgsql` 安装树的 `pg_config`，
    传 `--with-geosconfig` / `--with-projdir` / `--with-jsondir` /
    `--with-protobufdir` / `--with-xml2config` / `--with-pcredir`，加
    `--without-raster`、`--without-sfcgal`、`--without-gui`、`--prefix={tree}`；
    `ac_cv_path_PROTOCC={dep:protobuf-c}/bin/protoc-c` 指定 protoc-c，
    避免 PATH 找不到。
- `packages/product/pgsql/_profile.star`：增加 `standalone` 模式，steps 为
  `./configure {flags}` / `make` / `make install`，artifacts 覆盖
  `lib/postgis*.so`、`share/extension/postgis*`、`share/contrib/postgis*`。
- `bundles/product/pgsql/pgsql@18.toml` / `pgsql@19.toml`：`[components] postgis = "3.6"`，
  补组件依赖的默认线与 dep_sources。
- `packages/dep/proj/proj.star`：sqlite 共享库没有 SONAME，CMake 的 FindSQLite3 会把
  完整 opt 路径写进 `libproj.so` 的 `DT_NEEDED`；改用 script flow 在 configure 前
  把链接项改成 `-lsqlite3` 并补 sqlite 头文件路径。

## 验证

- `phprt add pgsql@18 postgis` 通过；安装到 `.phprt/pgsql-18.7/`。
- 安装产物：`lib/postgis-3.so`、`lib/postgis_topology-3.so`、
  `share/extension/postgis*`、`share/contrib/postgis-3.6/`。
- `ldd lib/postgis-3.so` / `lib/postgis_topology-3.so` 无 opt 路径或 not found。
- 烟测通过：
  - `CREATE EXTENSION postgis;`
  - `SELECT postgis_version();` → `3.6 USE_GEOS=1 USE_PROJ=1 USE_STATS=1`
  - `ST_Distance(POINT(0 0), POINT(3 4))` → `5`
  - `ST_Transform(POINT(0 0), 4326 → 3857)` 可执行
  - `CREATE EXTENSION postgis_topology;` 成功
  - `postgis_full_version()` 显示 GEOS 3.14.1、PROJ 9.6.2、LIBXML 2.15.4、
    LIBJSON 0.18、LIBPROTOBUF 1.5.2、TOPOLOGY
- 尚未验证：`pgsql@19` 的 postgis 构建、raster/SFCGAL、PostGIS 回归测试。
