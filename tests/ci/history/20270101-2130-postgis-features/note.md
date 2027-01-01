# 2027-01-01 21:30 PostGIS 功能支持度测试

在 `pgsql@18` + `postgis` 3.6.4 安装上运行 `features.sql`，逐项验证支持情况。

## 结果矩阵

| 功能 | 结果 | 说明 |
| --- | --- | --- |
| PostGIS core | 支持 | `postgis_version()` = `3.6 USE_GEOS=1 USE_PROJ=1 USE_STATS=1` |
| 几何类型与输入输出 | 支持 | Point / LineString / Polygon / MultiPoint / GeometryCollection、EWKT / EWKB / SRID |
| GEOS 运算 | 支持 | Distance、Buffer、Intersection、Contains、IsValid、Centroid、ConvexHull、Simplify、Delaunay、Voronoi |
| PROJ 坐标转换 | 支持 | EPSG 4326 → 3857 / 32633；`ST_DistanceSphere`、geography 距离 |
| JSON-C（GeoJSON） | 支持 | `ST_AsGeoJSON` / `ST_GeomFromGeoJSON` |
| libxml2（GML/KML） | 支持 | `ST_GeomFromGML` / `ST_AsGML` / `ST_GeomFromKML` / `ST_AsKML` |
| protobuf-c（MVT/Geobuf） | 支持 | `ST_AsMVT`、`ST_AsMVTGeom`、`ST_AsGeobuf`；PostGIS 3.6 没有 `ST_FromGeobuf` |
| GiST 空间索引 | 支持 | `&&` 与 `ST_DWithin` 均命中索引测试数据 |
| address_standardizer | 支持 | `parse_address`、`standardize_address`（数字 US 数据扩展） |
| topology | 支持 | `CreateTopology`、`ST_AddIsoNode`、topology 元数据表 |
| tiger geocoder | 部分支持 | 扩展可创建，`normalize_address` 可用；未加载 Tiger 数据集，未测试实际 geocode |
| postgis_raster / GDAL | 不支持（预期） | 未构建 raster，`CREATE EXTENSION postgis_raster` 报 not available |
| postgis_sfcgal / SFCGAL | 不支持（预期） | 未构建 SFCGAL，`CREATE EXTENSION postgis_sfcgal` 报 not available |

## 注意事项

- `postgis_full_version()` 里 PROJ 的 `DATABASE_PATH` 显示为
  `/home/z/testphp/phprtv3/.phprt/opt/proj-9.6.2-db383436/share/proj/proj.db`，
  即 opt 前缀路径。虽然 PROJ recipe 打开了 `EMBED_RESOURCE_FILES=ON`，当前运行仍显示
  外部 proj.db 路径；**尚未验证删掉/搬走 opt 后坐标转换是否仍可用**，后续需要检查并
  在必要位置修正。
- tiger geocoder 只验证了扩展加载与地址规范化；实际 geocode 需要额外下载 Tiger 数据，
  不属于当前测试。
- 未运行 PostGIS 自带完整回归套件（`make check` / `installcheck`）。
