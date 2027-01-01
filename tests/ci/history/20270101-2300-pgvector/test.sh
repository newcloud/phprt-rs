#!/usr/bin/env bash
# pgvector 1.0.0 烟测 + 上游 SQL 回归（pgsql@18）。
set -euo pipefail

ROOT=${1:-/home/z/testphp/phprtv3}
T=${TREE:-$ROOT/.phprt/pgsql-18.7}
B=${BUILD:-/home/z/testphp/build/build-pgsql@18/pgvector/v1.0.0}
PORT=${PORT:-55442}
RUN=/tmp/opencode/pgvector-regress

rm -rf "$RUN"
mkdir -p "$RUN"
"$T/bin/initdb" -D "$RUN/data" -U postgres -A trust --no-locale -E UTF8 \
    >/tmp/opencode/pgvector-regress-initdb.log 2>&1
"$T/bin/pg_ctl" -D "$RUN/data" -l "$RUN/postgres.log" \
    -o "-k $RUN -p $PORT" -w start
trap '"$T/bin/pg_ctl" -D "$RUN/data" -m fast -w stop >/dev/null 2>&1 || true' EXIT

"$T/bin/psql" -h "$RUN" -p "$PORT" -U postgres -d postgres -v ON_ERROR_STOP=1 <<'SQL'
CREATE EXTENSION vector;
SELECT extversion FROM pg_extension WHERE extname = 'vector';
CREATE TABLE items (id serial primary key, embedding vector(3));
INSERT INTO items (embedding) VALUES ('[1,2,3]'), ('[4,5,6]'), ('[7,8,9]');
SELECT id FROM items ORDER BY embedding <-> '[1,2,3]' LIMIT 1;
SELECT id FROM items ORDER BY embedding <=> '[1,2,3]' LIMIT 1;
SELECT id FROM items ORDER BY embedding <#> '[1,2,3]' LIMIT 1;
CREATE INDEX items_hnsw ON items USING hnsw (embedding vector_l2_ops);
SET enable_seqscan = off;
EXPLAIN (COSTS OFF) SELECT id FROM items ORDER BY embedding <-> '[1,2,3]' LIMIT 1;
RESET enable_seqscan;
CREATE TABLE ivf_items (id serial primary key, embedding vector(3));
INSERT INTO ivf_items (embedding) SELECT embedding FROM items;
CREATE INDEX ivf_items_idx ON ivf_items USING ivfflat (embedding vector_l2_ops) WITH (lists=1);
SELECT 'PGVECTOR_SMOKE_OK';
SQL

export PATH="$T/bin:$PATH" PGHOST="$RUN" PGPORT="$PORT" PGUSER=postgres
cd "$B"
make PG_CONFIG="$T/bin/pg_config" installcheck
"$T/bin/pg_ctl" -D "$RUN/data" -m fast -w stop
trap - EXIT
echo PGVECTOR_OK
