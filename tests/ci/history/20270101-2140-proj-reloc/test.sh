#!/usr/bin/env bash
# 验证 PROJ 内嵌 proj.db：移走 opt/proj 前缀后 ST_Transform 仍可用。
set -euo pipefail

ROOT=${1:-/home/z/testphp/phprtv3}
T="$ROOT/.phprt/pgsql-18.7"
RUN=/tmp/opencode/postgis-reloc

rm -rf "$RUN"
mkdir -p "$RUN"
"$T/bin/initdb" -D "$RUN/data" -U postgres -A trust --no-locale -E UTF8 \
    >/tmp/opencode/postgis-reloc-initdb.log 2>&1
"$T/bin/pg_ctl" -D "$RUN/data" -l "$RUN/postgres.log" \
    -o "-k $RUN -p 55437" -w start

OPT_PROJ=""
cleanup() {
    if [ -n "$OPT_PROJ" ] && [ -d "$OPT_PROJ.moved" ]; then
        mv "$OPT_PROJ.moved" "$OPT_PROJ" 2>/dev/null || true
    fi
    "$T/bin/pg_ctl" -D "$RUN/data" -m fast -w stop >/dev/null 2>&1 || true
}
trap cleanup EXIT

"$T/bin/psql" -h "$RUN" -p 55437 -U postgres -d postgres -v ON_ERROR_STOP=1 \
    -c "CREATE EXTENSION postgis;" >/dev/null
BEFORE=$("$T/bin/psql" -h "$RUN" -p 55437 -U postgres -d postgres -Atc \
    "SELECT ST_AsText(ST_Transform(ST_SetSRID(ST_MakePoint(12.5,41.9),4326),32633));")

VERSION=$("$T/bin/psql" -h "$RUN" -p 55437 -U postgres -d postgres -Atc \
    "SELECT postgis_full_version();")
REL=$(sed -n 's/.*DATABASE_PATH=\(.*\/share\/proj\/proj\.db\).*/\1/p' <<<"$VERSION")
OPT_PROJ=${REL%/share/proj/proj.db}
[ -n "$OPT_PROJ" ] && [ -d "$OPT_PROJ" ] || { echo "proj opt not found: $REL"; exit 1; }

mv "$OPT_PROJ" "$OPT_PROJ.moved"
AFTER=$("$T/bin/psql" -h "$RUN" -p 55437 -U postgres -d postgres -Atc \
    "SELECT ST_AsText(ST_Transform(ST_SetSRID(ST_MakePoint(12.5,41.9),4326),32633));")
mv "$OPT_PROJ.moved" "$OPT_PROJ"
OPT_PROJ=""

[ "$BEFORE" = "$AFTER" ] || { echo "transform changed: $BEFORE != $AFTER"; exit 1; }
echo "$AFTER"
"$T/bin/pg_ctl" -D "$RUN/data" -m fast -w stop
trap - EXIT
echo PROJ_RELOC_OK
