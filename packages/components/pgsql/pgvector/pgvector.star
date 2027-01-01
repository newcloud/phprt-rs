# pgvector 1.0：PostgreSQL 向量类型与 HNSW / IVFFlat 索引扩展。
#
# 没有 configure，只有 PGXS Makefile；由 pgsql profile 的 pgxs 模式用
# `make PG_CONFIG={tree}/bin/pg_config` 构建和安装。无外部依赖。
def target(ctx):
    return component(
        modes = ["pgxs"],
        needs = [],
        desc = "pgvector 1.0 向量检索扩展（vector / halfvec / sparsevec / bit，HNSW / IVFFlat）",
    )


TARGET = target
