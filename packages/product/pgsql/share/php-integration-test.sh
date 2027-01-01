#!/usr/bin/env bash
# 用 PHP pgsql / pdo_pgsql 扩展连接临时 pgsql 实例，测试 PostGIS 与 pgvector。
set -euo pipefail

ROOT=${1:-$(pwd)}
ROOT=$(cd "$ROOT" && pwd)
DIR=$(cd -- "$(dirname -- "$0")" && pwd)
T=${TREE:-$ROOT/.phprt/pgsql-18.7}
RUN=${RUN:-/tmp/opencode/pgsql-php-smoke}
PORT=${PORT:-55444}

if [ -z "${PHP_BIN:-}" ]; then
    for candidate in "$ROOT/myphp-full-ext-8.5" "$ROOT/myphp-8.5" "$ROOT/myphp"; do
        if [ -x "$candidate" ] \
            && "$candidate" -m 2>/dev/null | grep -qx pgsql \
            && "$candidate" -m 2>/dev/null | grep -qx pdo_pgsql; then
            PHP_BIN=$candidate
            break
        fi
    done
fi
if [ -z "${PHP_BIN:-}" ] || [ ! -x "$PHP_BIN" ]; then
    echo "需要 PHP_BIN 指向启用了 pgsql 和 pdo_pgsql 的 PHP" >&2
    exit 2
fi
"$PHP_BIN" -m 2>/dev/null | grep -qx pgsql || { echo "PHP 缺少 pgsql 扩展: $PHP_BIN" >&2; exit 2; }
"$PHP_BIN" -m 2>/dev/null | grep -qx pdo_pgsql || { echo "PHP 缺少 pdo_pgsql 扩展: $PHP_BIN" >&2; exit 2; }

rm -rf "$RUN"
mkdir -p "$RUN"
"$T/bin/initdb" -D "$RUN/data" -U postgres -A trust --no-locale -E UTF8 \
    >/tmp/opencode/pgsql-php-initdb.log 2>&1
"$T/bin/pg_ctl" -D "$RUN/data" -l "$RUN/postgres.log" \
    -o "-k $RUN -p $PORT" -w start
trap '"$T/bin/pg_ctl" -D "$RUN/data" -m fast -w stop >/dev/null 2>&1 || true' EXIT

PGHOST="$RUN" PGPORT="$PORT" PGUSER=postgres PGDATABASE=postgres \
    "$PHP_BIN" "$DIR/php-postgis-pgvector-smoke.php"

"$T/bin/pg_ctl" -D "$RUN/data" -m fast -w stop
trap - EXIT
echo PHP_INTEGRATION_OK
