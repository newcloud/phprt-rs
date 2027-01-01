#!/usr/bin/env bash
# pgsql@18 PostGIS core 烟测（不含 raster / SFCGAL）。
set -euo pipefail

ROOT=${1:-/home/z/testphp/phprtv3}
T="$ROOT/.phprt/pgsql-18.7"
RUN=/tmp/opencode/postgis-smoke

test -f "$T/lib/postgis-3.so"
test -f "$T/lib/postgis_topology-3.so"
test -f "$T/share/extension/postgis.control"
ldd "$T/lib/postgis-3.so" | grep -q 'not found' && { echo 'postgis has missing libs'; exit 1; } || true
ldd "$T/lib/postgis_topology-3.so" | grep -q '/.phprt/opt/' && { echo 'topology has opt rpath'; exit 1; } || true

rm -rf "$RUN"
mkdir -p "$RUN"
"$T/bin/initdb" -D "$RUN/data" -U postgres -A trust --no-locale -E UTF8 \
    >/tmp/opencode/postgis-initdb.log 2>&1
"$T/bin/pg_ctl" -D "$RUN/data" -l "$RUN/postgres.log" \
    -o "-k $RUN -p 55435" -w start
trap '"$T/bin/pg_ctl" -D "$RUN/data" -m fast -w stop >/dev/null 2>&1 || true' EXIT
"$T/bin/psql" -h "$RUN" -p 55435 -U postgres -d postgres -v ON_ERROR_STOP=1 <<'SQL' \
    | grep -q 'POSTGIS_SMOKE_OK'
CREATE EXTENSION postgis;
SELECT postgis_version();
SELECT ST_Distance(ST_GeomFromText('POINT(0 0)'), ST_GeomFromText('POINT(3 4)'));
SELECT ST_AsText(ST_Transform(ST_GeomFromText('POINT(0 0)', 4326), 3857));
CREATE EXTENSION postgis_topology;
SELECT 'POSTGIS_SMOKE_OK' AS result;
SQL
"$T/bin/pg_ctl" -D "$RUN/data" -m fast -w stop
trap - EXIT
