# 2027-01-01 23:40 PHP 关联测试（PostGIS / pgvector）

新增 `packages/product/pgsql/share/` 下的 PHP 烟测脚本，用 PHP 的 `pgsql` /
`pdo_pgsql` 扩展连接 `pgsql@18` 实例，验证 PostGIS 与 pgvector。

## 文件

- `packages/product/pgsql/share/php-postgis-pgvector-smoke.php`
- `packages/product/pgsql/share/php-integration-test.sh`
- `docs/manual/PGSQL.md`：补充 PHP 关联测试章节

## 验证

使用启用了 `pgsql` / `pdo_pgsql` 的 PHP 8.5 运行：

```bash
PHP_BIN=/home/z/testphp/phprtv3/.phprt/php-full-ext-8.5.14-backup-2026-12-30-1408/bin/php \
  bash packages/product/pgsql/share/php-integration-test.sh
```

结果：

- `PHP_PGSQL_POSTGIS_PGVECTOR_OK`
- `PHP_INTEGRATION_OK`

覆盖：

- pgsql 扩展 + PostGIS：`postgis_version()`、`ST_Distance()`、`ST_AsGeoJSON()`（含参数化查询）
- pgsql 扩展 + pgvector：`vector(3)` 最近邻查询、`CAST($1 AS vector)` 距离
- PDO pgsql + PostGIS：`postgis_version()`、`ST_Distance()`
- PDO pgsql + pgvector：prepared insert、最近邻查询、参数化距离

注意：测试使用本机已有的 full-ext PHP 备份二进制（路径如上）；脚本本身只要求
`PHP_BIN` 指向启用 `pgsql` / `pdo_pgsql` 的 PHP。
