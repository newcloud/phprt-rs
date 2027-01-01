# 2027-01-01 23:00 pgvector 1.0.0 接入

新增 `pgsql` 产品的 `pgvector` 外部组件，版本 1.0.0（兼容 PostgreSQL 15+，覆盖 18/19）。

## 改动

- `packages/components/pgsql/pgvector/`：
  - `package.toml`：`compat."1.0"`，支持 `pgsql` 系列 18 / 19。
  - `source.toml`：GitHub tag `v1.0.0`，sha256
    `4c51677b5620bce4544f06b34e354805ce05662be58927ae6119ce54c4d15952`。
  - `pgvector.star`：`component(modes = ["pgxs"], needs = [])`。
- `packages/product/pgsql/_profile.star`：增加 `pgxs` standalone 模式：
  `make PG_CONFIG={tree}/bin/pg_config` / `make ... install`，产物
  `lib/vector.so`、`share/extension/vector*`。
- `bundles/product/pgsql/pgsql@18.toml` / `pgsql@19.toml`：`[components] pgvector = "1.0"`，
  不放入默认安装。
- `docs/manual/PGSQL.md`：增加 pgvector 安装、支持情况和说明。

## 验证

- `phprt add pgsql@18 pgvector`、`phprt add pgsql@19 pgvector` 均通过。
- 安装产物：`lib/vector.so`、`share/extension/vector*`；`ldd lib/vector.so` 无 opt 路径。
- `pgsql@18` SQL 烟测通过：
  - `CREATE EXTENSION vector;`，`extversion = 1.0.0`
  - `vector(3)` 的 `<->`、`<=>`、`<#>` 距离查询
  - `USING hnsw` 索引创建，`EXPLAIN` 显示 Index Scan
  - `USING ivfflat` 索引创建
  - `halfvec`、`sparsevec`、`bit`（Hamming 用 `<~>`）可用
- `make installcheck`（pgvector 上游 SQL 回归）：
  - `pgsql@18`：14/14 通过
  - `pgsql@19`：14/14 通过
  - 覆盖 bit、btree、cast、copy、halfvec、hnsw_*、ivfflat_*、sparsevec、vector_type
- `cargo test -p phprt-upstream` 通过（45 passed）。
- `python3 scripts/check-bundles.py` 通过。
- `tests/ci/history/20270101-2300-pgvector/test.sh` 通过（`PGVECTOR_OK`）。

## 备注

- pgvector 1.0.0 Makefile 的 `OPTFLAGS` 默认为空（未启用 `-march=native`），当前保持默认，
  产物不绑定构建机 CPU 指令集。
- 未跑 pgvector 的 Perl TAP 测试（`prove_installcheck`）。
