#!/usr/bin/env bash
# PostGIS 上游回归子集（pgsql@18；pgsql@19 用同参数替换 TREE/BUILD/PORT/DB）。
set -euo pipefail

ROOT=${1:-/home/z/testphp/phprtv3}
T=${TREE:-$ROOT/.phprt/pgsql-18.7}
B=${BUILD:-/home/z/testphp/build/build-pgsql@18/postgis/postgis-3.6.4}
PORT=${PORT:-55439}
DB=${DB:-postgis_reg_18}
RUN=/tmp/opencode/postgis-regress

rm -rf "$RUN"
mkdir -p "$RUN"
"$T/bin/initdb" -D "$RUN/data" -U postgres -A trust --no-locale -E UTF8 \
    >/tmp/opencode/postgis-regress-initdb.log 2>&1
"$T/bin/pg_ctl" -D "$RUN/data" -l "$RUN/postgres.log" \
    -o "-k $RUN -p $PORT" -w start
trap '"$T/bin/pg_ctl" -D "$RUN/data" -m fast -w stop >/dev/null 2>&1 || true' EXIT

(cd "$B/topology/test" && make load_topology.sql >/dev/null)
cd "$B"
export PATH="$T/bin:$PATH" PGHOST="$RUN" PGPORT="$PORT" PGUSER=postgres
export POSTGIS_TOP_BUILD_DIR="$B" POSTGIS_REGRESS_DB="$DB"

perl regress/run_test.pl --extension --topology --build-dir "$B" \
  regress/core/regress regress/core/lwgeom_regress regress/core/geography \
  regress/core/out_geometry regress/core/in_geojson regress/core/out_geojson \
  regress/core/in_gml regress/core/out_gml regress/core/mvt regress/core/geobuf \
  regress/core/regress_index regress/core/regress_proj_basic \
  regress/core/regress_proj_pipeline \
  topology/test/regress/createtopology topology/test/regress/addnode \
  topology/test/regress/addedge topology/test/regress/addface \
  topology/test/regress/sqlmm topology/test/regress/topoelement \
  topology/test/regress/st_addisonode topology/test/regress/validatetopology

cd "$B/extensions/address_standardizer"
make installcheck

"$T/bin/pg_ctl" -D "$RUN/data" -m fast -w stop
trap - EXIT
echo POSTGIS_REGRESS_OK
