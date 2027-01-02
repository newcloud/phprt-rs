#!/usr/bin/env bash
# 验证已启用 liburing feature 的 pgsql 安装树能用 io_method=io_uring 启动并执行 I/O。
#
# 需要先构建带 liburing feature 的产品树，例如：
#   phprt install pgsql@18 --feature liburing --reinstall
# 默认检查 pgsql@18；检查 pgsql@19 时传 TREE=.phprt/pgsql-19.0。
set -euo pipefail

ROOT=${1:-$(pwd)}
ROOT=$(cd "$ROOT" && pwd)
T=${TREE:-$ROOT/.phprt/pgsql-18.7}
RUN=${RUN:-/tmp/opencode/pgsql-io-uring-smoke}
PORT=${PORT:-55449}

if [ ! -x "$T/bin/postgres" ] || [ ! -x "$T/bin/psql" ] \
    || ! "$T/bin/pg_config" --configure | grep -q -- '--with-liburing'; then
    echo "安装树没有启用 liburing feature（pg_config --configure 缺少 --with-liburing）。" >&2
    echo "请先启用 liburing feature 重新安装：phprt install pgsql@18 --feature liburing --reinstall" >&2
    exit 2
fi

if command -v ldd >/dev/null 2>&1; then
    if ! ldd "$T/bin/postgres" 2>/dev/null | grep -q 'liburing'; then
        echo "postgres 没有链接到 liburing（或 liburing.so 未解析）" >&2
        exit 2
    fi
fi

rm -rf "$RUN"
mkdir -p "$RUN"
"$T/bin/initdb" -D "$RUN/data" -U postgres -A trust --no-locale -E UTF8 \
    >/tmp/opencode/pgsql-io-uring-initdb.log 2>&1
if ! "$T/bin/pg_ctl" -D "$RUN/data" -l "$RUN/postgres.log" \
    -o "-k $RUN -p $PORT -c io_method=io_uring" -w start; then
    echo "以 io_method=io_uring 启动失败；当前内核或容器可能禁止 io_uring：" >&2
    tail -40 "$RUN/postgres.log" >&2 || true
    exit 1
fi
trap '"$T/bin/pg_ctl" -D "$RUN/data" -m fast -w stop >/dev/null 2>&1 || true' EXIT

OUT=$("$T/bin/psql" -h "$RUN" -p "$PORT" -U postgres -d postgres -X -At \
    -v ON_ERROR_STOP=1 <<'SQL'
SHOW io_method;
CREATE TABLE uring_t (id int PRIMARY KEY, v text);
INSERT INTO uring_t SELECT i, repeat('x', 100) FROM generate_series(1, 20000) AS i;
SELECT 'rows=' || count(*) || ',bytes=' || sum(length(v)) FROM uring_t;
CHECKPOINT;
SELECT 'recheck=' || count(*) FROM uring_t;
SELECT 'aios_ok=' || (count(*) >= 0) FROM pg_aios;
SQL
)

printf '%s\n' "$OUT" | grep -qx 'io_uring' || {
    echo "SHOW io_method 不是 io_uring：" >&2
    printf '%s\n' "$OUT" >&2
    exit 1
}
printf '%s\n' "$OUT" | grep -qx 'rows=20000,bytes=2000000' || {
    echo "表扫描结果不符合预期" >&2
    printf '%s\n' "$OUT" >&2
    exit 1
}
printf '%s\n' "$OUT" | grep -qx 'recheck=20000' || {
    echo "CHECKPOINT 后表扫描结果不符合预期" >&2
    printf '%s\n' "$OUT" >&2
    exit 1
}
printf '%s\n' "$OUT" | grep -qx 'aios_ok=true' || {
    echo "pg_aios 视图查询不符合预期" >&2
    printf '%s\n' "$OUT" >&2
    exit 1
}

"$T/bin/pg_ctl" -D "$RUN/data" -m fast -w stop
trap - EXIT
echo IO_URING_OK
