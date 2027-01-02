#!/usr/bin/env bash
# 验证已启用 llvm feature 的 pgsql 安装树能在运行期用宿主 LLVM 做 JIT。
#
# 需要先构建带 llvm feature 的产品树，例如：
#   phprt install pgsql@18 --feature llvm --reinstall
# 默认检查 pgsql@18；检查 pgsql@19 时传 TREE=.phprt/pgsql-19.0。
set -euo pipefail

ROOT=${1:-$(pwd)}
ROOT=$(cd "$ROOT" && pwd)
T=${TREE:-$ROOT/.phprt/pgsql-18.7}
RUN=${RUN:-/tmp/opencode/pgsql-llvm-jit-smoke}
PORT=${PORT:-55447}

if [ ! -x "$T/bin/postgres" ] || [ ! -x "$T/bin/psql" ] \
    || [ ! -f "$T/lib/llvmjit.so" ] || [ ! -f "$T/lib/llvmjit_types.bc" ]; then
    echo "安装树缺少 LLVM JIT 产物（$T/lib/llvmjit.so / llvmjit_types.bc）。" >&2
    echo "请先启用 llvm feature 重新安装：phprt install pgsql@18 --feature llvm --reinstall" >&2
    exit 2
fi

if command -v ldd >/dev/null 2>&1; then
    if ! ldd "$T/lib/llvmjit.so" 2>/dev/null | grep -q 'libLLVM'; then
        echo "llvmjit.so 没有解析到宿主 libLLVM（目标机需要匹配的 LLVM 运行时）" >&2
        exit 2
    fi
fi

rm -rf "$RUN"
mkdir -p "$RUN"
"$T/bin/initdb" -D "$RUN/data" -U postgres -A trust --no-locale -E UTF8 \
    >/tmp/opencode/pgsql-llvm-jit-initdb.log 2>&1
"$T/bin/pg_ctl" -D "$RUN/data" -l "$RUN/postgres.log" \
    -o "-k $RUN -p $PORT" -w start
trap '"$T/bin/pg_ctl" -D "$RUN/data" -m fast -w stop >/dev/null 2>&1 || true' EXIT

OUT=$("$T/bin/psql" -h "$RUN" -p "$PORT" -U postgres -d postgres -X -At \
    -v ON_ERROR_STOP=1 <<'SQL'
SET jit = on;
SELECT 'provider=' || current_setting('jit_provider');
SELECT 'available=' || pg_jit_available();
CREATE TEMP TABLE jit_t AS SELECT i AS x FROM generate_series(1, 200000) AS i;
SET jit_above_cost = 0;
SET jit_inline_above_cost = 0;
SET jit_optimize_above_cost = 0;
EXPLAIN (ANALYZE, COSTS ON) SELECT sum(x) FROM jit_t WHERE x > 0;
SQL
)

printf '%s\n' "$OUT" | grep -qx 'provider=llvmjit' || {
    echo "jit_provider 不是 llvmjit：" >&2
    printf '%s\n' "$OUT" >&2
    exit 1
}
printf '%s\n' "$OUT" | grep -qx 'available=true' || {
    echo "pg_jit_available() 不为 true（LLVM JIT provider 未加载）" >&2
    printf '%s\n' "$OUT" >&2
    exit 1
}
printf '%s\n' "$OUT" | grep -q 'JIT:' || {
    echo "EXPLAIN (ANALYZE, COSTS ON) 没有 JIT 段" >&2
    printf '%s\n' "$OUT" >&2
    exit 1
}
printf '%s\n' "$OUT" | grep -q 'Options: Inlining true, Optimization true, Expressions true, Deforming true' || {
    echo "JIT 段缺少预期的 Options" >&2
    printf '%s\n' "$OUT" >&2
    exit 1
}
printf '%s\n' "$OUT" | grep -q 'Generation ' || {
    echo "JIT 段缺少 Generation 计时" >&2
    printf '%s\n' "$OUT" >&2
    exit 1
}

"$T/bin/pg_ctl" -D "$RUN/data" -m fast -w stop
trap - EXIT
echo LLVM_JIT_OK
