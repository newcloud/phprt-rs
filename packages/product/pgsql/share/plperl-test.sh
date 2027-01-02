#!/usr/bin/env bash
# 验证已启用 plperl feature 的 pgsql 安装树：PL/Perl 与 PL/PerlU 可用。
set -euo pipefail

ROOT=${1:-$(pwd)}
ROOT=$(cd "$ROOT" && pwd)
T=${TREE:-$ROOT/.phprt/pgsql-18.7}
RUN=${RUN:-/tmp/opencode/pgsql-plperl-smoke}
PORT=${PORT:-55461}

if [ ! -x "$T/bin/postgres" ] || [ ! -x "$T/bin/psql" ] \
    || ! "$T/bin/pg_config" --configure | grep -q -- '--with-perl'; then
    echo "安装树没有启用 plperl feature（pg_config --configure 缺少 --with-perl）。" >&2
    echo "请先启用 plperl feature 重新安装：phprt install pgsql@18 --feature plperl --reinstall" >&2
    exit 2
fi

T=$(cd "$T" && pwd)
for f in \
    "$T/lib/plperl.so" \
    "$T/share/extension/plperl.control" \
    "$T/share/extension/plperl--1.0.sql" \
    "$T/share/extension/plperlu.control" \
    "$T/share/extension/plperlu--1.0.sql"; do
    [ -f "$f" ] || {
        echo "缺少 PL/Perl 产物：$f" >&2
        exit 2
    }
done
if command -v ldd >/dev/null 2>&1; then
    if ldd "$T/lib/plperl.so" 2>/dev/null | grep -q 'not found'; then
        echo "plperl.so 存在未解析的共享库（需要宿主 libperl）" >&2
        ldd "$T/lib/plperl.so" >&2 || true
        exit 2
    fi
    if ! ldd "$T/lib/plperl.so" 2>/dev/null | grep -q 'libperl'; then
        echo "plperl.so 没有链接 libperl" >&2
        exit 2
    fi
fi

rm -rf "$RUN"
mkdir -p "$RUN"
"$T/bin/initdb" -D "$RUN/data" -U postgres -A trust --no-locale -E UTF8 \
    >/tmp/opencode/pgsql-plperl-initdb.log 2>&1
"$T/bin/pg_ctl" -D "$RUN/data" -l "$RUN/postgres.log" \
    -o "-k $RUN -p $PORT" -w start
trap '"$T/bin/pg_ctl" -D "$RUN/data" -m fast -w stop >/dev/null 2>&1 || true' EXIT

OUT=$("$T/bin/psql" -h "$RUN" -p "$PORT" -U postgres -d postgres -X -At \
    -v ON_ERROR_STOP=1 <<'SQL'
CREATE EXTENSION plperl;
CREATE FUNCTION perl_add(a int, b int) RETURNS int LANGUAGE plperl AS $$
    return $_[0] + $_[1];
$$;
SELECT 'add=' || perl_add(2, 3);
CREATE EXTENSION plperlu;
CREATE FUNCTION perl_upper(s text) RETURNS text LANGUAGE plperlu AS $$
    my ($s) = @_;
    return uc($s);
$$;
SELECT 'upper=' || perl_upper('abc');
SQL
)

printf '%s\n' "$OUT" | grep -qx 'add=5' || {
    echo "plperl 函数调用结果不符合预期" >&2
    printf '%s\n' "$OUT" >&2
    exit 1
}
printf '%s\n' "$OUT" | grep -qx 'upper=ABC' || {
    echo "plperlu 函数调用结果不符合预期" >&2
    printf '%s\n' "$OUT" >&2
    exit 1
}

"$T/bin/pg_ctl" -D "$RUN/data" -m fast -w stop
trap - EXIT
echo PLPERL_OK
