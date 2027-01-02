#!/usr/bin/env bash
# 验证已启用 libnuma feature 的 pgsql 安装树：NUMA 库解析和 pg_numa_available()。
set -euo pipefail

ROOT=${1:-$(pwd)}
ROOT=$(cd "$ROOT" && pwd)
T=${TREE:-$ROOT/.phprt/pgsql-18.7}
RUN=${RUN:-/tmp/opencode/pgsql-numa-smoke}
PORT=${PORT:-55455}

if [ ! -x "$T/bin/postgres" ] || [ ! -x "$T/bin/psql" ] \
    || ! "$T/bin/pg_config" --configure | grep -q -- '--with-libnuma'; then
    echo "安装树没有启用 libnuma feature（pg_config --configure 缺少 --with-libnuma）。" >&2
    echo "请先启用 libnuma feature 重新安装：phprt install pgsql@18 --feature libnuma --reinstall" >&2
    exit 2
fi

T=$(cd "$T" && pwd)
if ! grep -q '#define USE_LIBNUMA 1' "$T/include/server/pg_config.h"; then
    echo "pg_config.h 未定义 USE_LIBNUMA" >&2
    exit 2
fi
if command -v ldd >/dev/null 2>&1; then
    if ! ldd "$T/bin/postgres" 2>/dev/null | grep -q 'libnuma'; then
        echo "postgres 没有链接 libnuma" >&2
        exit 2
    fi
    if ! ldd "$T/bin/postgres" 2>/dev/null | grep 'libnuma.so.1 =>' | grep -q 'lib/phprt/libnuma.so.1'; then
        echo "postgres 的 libnuma 没有解析到产品树 lib/phprt/libnuma.so.1" >&2
        ldd "$T/bin/postgres" >&2 || true
        exit 2
    fi
fi

rm -rf "$RUN"
mkdir -p "$RUN"
"$T/bin/initdb" -D "$RUN/data" -U postgres -A trust --no-locale -E UTF8 \
    >/tmp/opencode/pgsql-numa-initdb.log 2>&1
"$T/bin/pg_ctl" -D "$RUN/data" -l "$RUN/postgres.log" \
    -o "-k $RUN -p $PORT" -w start
trap '"$T/bin/pg_ctl" -D "$RUN/data" -m fast -w stop >/dev/null 2>&1 || true' EXIT

OUT=$("$T/bin/psql" -h "$RUN" -p "$PORT" -U postgres -d postgres -X -At \
    -v ON_ERROR_STOP=1 <<'SQL'
SELECT 'numa=' || pg_numa_available();
SELECT 'version=' || current_setting('server_version');
SQL
)
printf '%s\n' "$OUT" | grep -Eq '^numa=(true|false)$' || {
    echo "pg_numa_available() 查询结果不符合预期" >&2
    printf '%s\n' "$OUT" >&2
    exit 1
}
printf '%s\n' "$OUT" | grep -q '^version=' || {
    echo "psql 基本连接失败" >&2
    printf '%s\n' "$OUT" >&2
    exit 1
}

"$T/bin/pg_ctl" -D "$RUN/data" -m fast -w stop
trap - EXIT
echo NUMA_OK
