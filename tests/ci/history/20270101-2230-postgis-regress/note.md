# 2027-01-01 22:30 PostGIS 上游回归子集（pgsql@18 / pgsql@19）

运行 PostGIS 3.6.4 自带回归框架，覆盖 core、topology、address_standardizer 子集。

## 前置

- 使用构建目录 `build-pgsql@18/postgis/postgis-3.6.4` 和 `build-pgsql@19/postgis/postgis-3.6.4`。
- 拓扑回归需要先生成 `topology/test/load_topology.sql`：
  `make -C topology/test load_topology.sql`（首次直接跑会因缺这个生成文件导致
  `st_addisonode` / `validatetopology` 失败，生成后通过，不是 PostGIS 功能问题）。
- 启动对应 pgsql 的临时集群，设置 `PGHOST` / `PGPORT` / `PGUSER=postgres`，
  `POSTGIS_REGESS_DB=postgis_reg_18|19`，运行 `regress/run_test.pl --extension --topology`。
- address_standardizer 用 `make -C extensions/address_standardizer installcheck` 跑
  PGXS `pg_regress`。

## 结果（pgsql@18 和 pgsql@19 一致）

core 13 项全部 ok：

- `regress`, `lwgeom_regress`, `geography`, `out_geometry`, `in_geojson`,
  `out_geojson`, `in_gml`, `out_gml`, `mvt`, `geobuf`, `regress_index`,
  `regress_proj_basic`, `regress_proj_pipeline`

topology 8 项全部 ok：

- `createtopology`, `addnode`, `addedge`, `addface`, `sqlmm`, `topoelement`,
  `st_addisonode`, `validatetopology`

address_standardizer 5 项全部 ok：

- `test-init-extensions`, `test-parseaddress`, `test-standardize_address_1`,
  `test-standardize_address_2`, `test-debug_standardize_address`

`uninstall` 也 ok。两套环境各自 `Run tests: 22 / Failed: 0`（core+topology），
address_standardizer `All 5 tests passed`。

## 备注

- `make installcheck` 时 address_standardizer 的 Makefile 有 PGXS 警告：
  `覆盖关于目标“install”的配方`（upstream Makefile 自定义了 install 目标），
  测试本身全通过，仅影响 make 警告输出。
- 本次仍是子集；未跑完整 PostGIS 套件（全部 core/loader/dumper/upgrade、raster、sfcgal 等）。
- 18 / 19 的回归输出一致；无失败用例。
