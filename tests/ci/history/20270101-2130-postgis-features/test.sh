#!/usr/bin/env bash
# PostGIS 功能支持度测试（pgsql@18 + postgis 3.6.4）。
set -euo pipefail

ROOT=${1:-/home/z/testphp/phprtv3}
DIR=$(cd -- "$(dirname -- "$0")" && pwd)
T="$ROOT/.phprt/pgsql-18.7"
RUN=/tmp/opencode/postgis-feature

rm -rf "$RUN"
mkdir -p "$RUN"
"$T/bin/initdb" -D "$RUN/data" -U postgres -A trust --no-locale -E UTF8 \
    >/tmp/opencode/postgis-feature-initdb.log 2>&1
"$T/bin/pg_ctl" -D "$RUN/data" -l "$RUN/postgres.log" \
    -o "-k $RUN -p 55436" -w start
trap '"$T/bin/pg_ctl" -D "$RUN/data" -m fast -w stop >/dev/null 2>&1 || true' EXIT

"$T/bin/psql" -h "$RUN" -p 55436 -U postgres -d postgres -v ON_ERROR_STOP=1 \
    -f "$DIR/features.sql" | tee /tmp/opencode/postgis-feature.log

"$T/bin/psql" -h "$RUN" -p 55436 -U postgres -d postgres -Atc \
    "SELECT name FROM pg_available_extensions WHERE name LIKE 'postgis%' ORDER BY name;"

if "$T/bin/psql" -h "$RUN" -p 55436 -U postgres -d postgres -v ON_ERROR_STOP=1 \
    -c "CREATE EXTENSION postgis_raster;" >/dev/null 2>&1; then
    echo 'unexpected: postgis_raster available'; exit 1
fi
if "$T/bin/psql" -h "$RUN" -p 55436 -U postgres -d postgres -v ON_ERROR_STOP=1 \
    -c "CREATE EXTENSION postgis_sfcgal;" >/dev/null 2>&1; then
    echo 'unexpected: postgis_sfcgal available'; exit 1
fi

"$T/bin/pg_ctl" -D "$RUN/data" -m fast -w stop
trap - EXIT
echo POSTGIS_FEATURES_OK
