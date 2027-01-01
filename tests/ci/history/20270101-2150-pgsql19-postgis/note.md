# 2027-01-01 21:50 pgsql@19 PostGIS 构建与功能烟测

完成 `pgsql@19` 上的 `postgis` 组件实际构建，并复用 PostGIS 功能支持测试。

## 结果

- `phprt add pgsql@19 postgis` 通过；安装树 `.phprt/pgsql-19.0/`。
- 产物：`lib/postgis-3.so`、`lib/postgis_topology-3.so`、`lib/address_standardizer-3.so`、
  `share/extension/postgis*`、`share/contrib/postgis-3.6/`。
- 运行 `features.sql`（29 项支持检查）全部为 `t`，无 WARNING / ERROR：
  - core 几何/IO、GEOS、PROJ、GeoJSON、GML/KML、MVT/Geobuf、GiST
  - address_standardizer、topology、tiger geocoder `normalize_address`
- 可用扩展：`postgis`、`postgis_topology`、`postgis_tiger_geocoder`。
- `postgis_raster`、`postgis_sfcgal` 仍按预期不可用（未构建）。
- 与 `pgsql@18` 上的结果一致。
