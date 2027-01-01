# 2027-01-01 21:40 PROJ 数据路径与 opt 可删验证

验证 `postgis_full_version()` 中 PROJ `DATABASE_PATH` 指向 opt 前缀是否影响
`product-local` 的“产品树自包含、opt 可删”。

## 验证步骤

1. 启动 `pgsql@18` 临时集群并 `CREATE EXTENSION postgis`。
2. 执行 `ST_Transform(POINT(12.5 41.9), 4326 → 32633)` 记录结果。
3. 把 `.phprt/opt/proj-9.6.2-db383436` 临时改名移走，再执行同一转换。
4. 恢复目录并停止集群。

## 结果

- opt 存在时：`DATABASE_PATH=/home/z/testphp/phprtv3/.phprt/opt/proj-9.6.2-db383436/share/proj/proj.db`，
  `ST_Transform` → `POINT(292624.8752543277 4641695.877909009)`。
- opt 移走后：`ST_Transform` 仍返回相同坐标；
  `postgis_full_version()` 的 `DATABASE_PATH` 显示内嵌资源
  `file:/proj.db?immutable=1&...`。
- 结论：PROJ 的 `EMBED_RESOURCE_FILES=ON` 生效；opt 存在时优先显示外部路径，
  但删除 / 移走 opt 后 PostGIS 坐标转换仍可用，不需要改 recipe。
- 验证脚本：`tests/ci/history/20270101-2140-proj-reloc/test.sh`。
