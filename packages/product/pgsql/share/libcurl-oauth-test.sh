#!/usr/bin/env bash
# 验证已启用 libcurl feature 的 pgsql 安装树：libpq OAuth 模块、libcurl 树内链接和基本连接。
#
# 需要先构建带 libcurl feature 的产品树，例如：
#   phprt install pgsql@18 --feature libcurl --reinstall
# 默认检查 pgsql@18；检查 pgsql@19 时传 TREE=.phprt/pgsql-19.0。
set -euo pipefail

ROOT=${1:-$(pwd)}
ROOT=$(cd "$ROOT" && pwd)
T=${TREE:-$ROOT/.phprt/pgsql-18.7}
RUN=${RUN:-/tmp/opencode/pgsql-libcurl-smoke}
PORT=${PORT:-55451}

if [ ! -x "$T/bin/postgres" ] || [ ! -x "$T/bin/psql" ] \
    || ! "$T/bin/pg_config" --configure | grep -q -- '--with-libcurl'; then
    echo "安装树没有启用 libcurl feature（pg_config --configure 缺少 --with-libcurl）。" >&2
    echo "请先启用 libcurl feature 重新安装：phprt install pgsql@18 --feature libcurl --reinstall" >&2
    exit 2
fi

T=$(cd "$T" && pwd)
MOD=$(ls "$T"/lib/libpq-oauth*.so 2>/dev/null | head -1 || true)
if [ -z "$MOD" ] || [ ! -f "$T/lib/libpq-oauth.a" ]; then
    echo "缺少 libpq OAuth 产物（lib/libpq-oauth*.so 或 libpq-oauth.a）" >&2
    exit 2
fi

if command -v ldd >/dev/null 2>&1; then
    if ldd "$MOD" 2>/dev/null | grep -q 'not found'; then
        echo "libpq OAuth 模块存在未解析的共享库：" >&2
        ldd "$MOD" >&2 || true
        exit 2
    fi
    if ! ldd "$MOD" 2>/dev/null | grep -q "$T/lib/phprt/libcurl.so.4"; then
        echo "libpq OAuth 模块没有解析到产品树内 libcurl.so.4" >&2
        ldd "$MOD" >&2 || true
        exit 2
    fi
    if ldd "$T/lib/libpq.so" 2>/dev/null | grep -q 'libcurl'; then
        echo "libpq.so 不应直接链接 libcurl（应通过 libpq-oauth 模块隔离）" >&2
        exit 2
    fi
fi

rm -rf "$RUN"
mkdir -p "$RUN"
"$T/bin/initdb" -D "$RUN/data" -U postgres -A trust --no-locale -E UTF8 \
    >/tmp/opencode/pgsql-libcurl-initdb.log 2>&1
"$T/bin/pg_ctl" -D "$RUN/data" -l "$RUN/postgres.log" \
    -o "-k $RUN -p $PORT" -w start
trap '"$T/bin/pg_ctl" -D "$RUN/data" -m fast -w stop >/dev/null 2>&1 || true' EXIT

OUT=$("$T/bin/psql" -h "$RUN" -p "$PORT" -U postgres -d postgres -X -At \
    -v ON_ERROR_STOP=1 <<'SQL'
SELECT 'version=' || current_setting('server_version');
SELECT 'oauth_guc=' || (count(*) = 1) FROM pg_settings
 WHERE name = 'oauth_validator_libraries';
CREATE TABLE curl_t (id int PRIMARY KEY, v text);
INSERT INTO curl_t SELECT i, 'v' || i FROM generate_series(1, 1000) AS i;
SELECT 'rows=' || count(*) FROM curl_t;
SQL
)

printf '%s\n' "$OUT" | grep -q '^version=' || {
    echo "psql 基本连接失败" >&2
    printf '%s\n' "$OUT" >&2
    exit 1
}
printf '%s\n' "$OUT" | grep -qx 'oauth_guc=true' || {
    echo "缺少 oauth_validator_libraries 设置" >&2
    printf '%s\n' "$OUT" >&2
    exit 1
}
printf '%s\n' "$OUT" | grep -qx 'rows=1000' || {
    echo "基本查询结果不符合预期" >&2
    printf '%s\n' "$OUT" >&2
    exit 1
}

"$T/bin/pg_ctl" -D "$RUN/data" -m fast -w stop
trap - EXIT
echo LIBCURL_OK
