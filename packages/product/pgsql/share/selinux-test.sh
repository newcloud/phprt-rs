#!/usr/bin/env bash
# 验证已启用 selinux feature 的 pgsql 安装树：sepgsql 模块和 libselinux 链接。
set -euo pipefail

ROOT=${1:-$(pwd)}
ROOT=$(cd "$ROOT" && pwd)
T=${TREE:-$ROOT/.phprt/pgsql-18.7}
RUN=${RUN:-/tmp/opencode/pgsql-selinux-smoke}
PORT=${PORT:-55456}

if [ ! -x "$T/bin/postgres" ] || [ ! -x "$T/bin/psql" ] \
    || ! "$T/bin/pg_config" --configure | grep -q -- '--with-selinux'; then
    echo "安装树没有启用 selinux feature（pg_config --configure 缺少 --with-selinux）。" >&2
    echo "请先启用 selinux feature 重新安装：phprt install pgsql@18 --feature selinux --reinstall" >&2
    exit 2
fi

T=$(cd "$T" && pwd)
if [ ! -f "$T/lib/sepgsql.so" ] || [ ! -f "$T/share/contrib/sepgsql.sql" ]; then
    echo "缺少 sepgsql 产物（lib/sepgsql.so 或 share/contrib/sepgsql.sql）" >&2
    exit 2
fi
if command -v ldd >/dev/null 2>&1; then
    if ldd "$T/lib/sepgsql.so" 2>/dev/null | grep -q 'not found'; then
        echo "sepgsql.so 存在未解析的共享库" >&2
        ldd "$T/lib/sepgsql.so" >&2 || true
        exit 2
    fi
    if ! ldd "$T/lib/sepgsql.so" 2>/dev/null | grep -q 'libselinux'; then
        echo "sepgsql.so 没有链接 libselinux" >&2
        exit 2
    fi
fi

rm -rf "$RUN"
mkdir -p "$RUN"
"$T/bin/initdb" -D "$RUN/data" -U postgres -A trust --no-locale -E UTF8 \
    >/tmp/opencode/pgsql-selinux-initdb.log 2>&1
"$T/bin/pg_ctl" -D "$RUN/data" -l "$RUN/postgres.log" \
    -o "-k $RUN -p $PORT" -w start
trap '"$T/bin/pg_ctl" -D "$RUN/data" -m fast -w stop >/dev/null 2>&1 || true' EXIT

OUT=$("$T/bin/psql" -h "$RUN" -p "$PORT" -U postgres -d postgres -X -At \
    -v ON_ERROR_STOP=1 <<'SQL'
SELECT 'version=' || current_setting('server_version');
CREATE TABLE selinux_t (id int);
INSERT INTO selinux_t VALUES (1), (2);
SELECT 'rows=' || count(*) FROM selinux_t;
SQL
)
printf '%s\n' "$OUT" | grep -q '^version=' || {
    echo "psql 基本连接失败" >&2
    printf '%s\n' "$OUT" >&2
    exit 1
}
printf '%s\n' "$OUT" | grep -qx 'rows=2' || {
    echo "基本查询结果不符合预期" >&2
    printf '%s\n' "$OUT" >&2
    exit 1
}

"$T/bin/pg_ctl" -D "$RUN/data" -m fast -w stop
trap - EXIT
echo SELINUX_OK
