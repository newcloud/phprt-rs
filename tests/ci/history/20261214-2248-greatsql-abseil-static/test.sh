#!/usr/bin/env bash
# 真实 GreatSQL 8.4 构建验证：bundle [dep_variants] abseil = "static"、
# abseil static artifacts 通配，以及 --dep 'abseil=variant:shared|static'。
# 直接用项目根 .phprt（已有源码/opt 缓存），只跑 plan 不算数。
set -euo pipefail
cd "$(dirname "$0")/../../../.."

ROOT=${ROOT:-$PWD}
TREE="$ROOT/.phprt/greatsql-8.4.4-5"
INSTALL_ARGS=(
    --root "$ROOT" --recipes "$PWD/recipes"
    --download-dir /home/z/testphp/downloads
    --no-refresh --offline --parallel 8
)
COMMON_DEPS=(--dep 'libprotobuf=source:managed' --dep 'tirpc=source:managed')

install_greatsql() {
    cargo run --quiet -- install greatsql@8.4 --reinstall "${COMMON_DEPS[@]}" "$@" "${INSTALL_ARGS[@]}"
}

needed() {
    readelf -d "$1" | sed -n 's/.*(NEEDED).*\[\(.*\)\]/\1/p'
}

opt_prefix() {
    local name=$1 variant=$2 d
    for d in "$ROOT"/.phprt/opt/"$name"-*; do
        [ -f "$d/build.json" ] || continue
        if grep -q "\"variant\": \"$variant\"" "$d/build.json"; then
            echo "$d"
            return 0
        fi
    done
    echo "FAIL: 找不到 $name $variant 前缀" >&2
    return 1
}

check_plugins() {
    local f out
    for f in "$TREE"/lib/plugin/*.so; do
        out=$(ldd "$f" 2>/dev/null | grep 'not found' || true)
        if [ -n "$out" ]; then
            echo "FAIL: $(basename "$f") 有未解析库: $out" >&2
            exit 1
        fi
    done
}

check_static() {
    local ab pb lib list
    ab=$(opt_prefix abseil static)
    pb=$(opt_prefix libprotobuf shared)
    echo "== static: abseil=$ab libprotobuf=$pb"
    grep -q 'lib/libabsl_\*\.a' "$ab/build.json" || { echo "FAIL: artifacts 不是通配 .a" >&2; exit 1; }
    [ "$(find "$ab/lib" -maxdepth 1 -type f -name 'libabsl_*.a' | wc -l)" = 85 ] || {
        echo "FAIL: static .a 数量不是 85" >&2; exit 1;
    }
    [ "$(find "$ab/lib" -maxdepth 1 -name 'libabsl_*.so*' | wc -l)" = 0 ] || {
        echo "FAIL: static 前缀混入 .so" >&2; exit 1;
    }
    for lib in "$pb"/lib/libprotobuf.so "$pb"/lib/libprotobuf-lite.so "$pb"/lib/libprotoc.so; do
        list=$(needed "$lib")
        if echo "$list" | grep -q 'libabsl_'; then
            echo "FAIL: static abseil 下 $(basename "$lib") 仍 NEEDED libabsl_*" >&2
            exit 1
        fi
    done
    nm -D "$pb/lib/libprotobuf.so" | grep -q 'SpinLockWait' || {
        echo "FAIL: libprotobuf.so 没导出 absl 符号" >&2; exit 1;
    }
    [ "$(find "$TREE/lib/phprt" -maxdepth 1 -type f -name 'libabsl_*.so.*' | wc -l)" = 0 ] || {
        echo "FAIL: static 下 lib/phprt 仍有 libabsl_*.so" >&2; exit 1;
    }
    "$TREE/bin/mysqld" --version
    ldd "$TREE/bin/mysqld" | grep -q 'libprotobuf-lite.* => .*/lib/phprt/' || {
        echo "FAIL: mysqld 的 libprotobuf-lite 没解析到 lib/phprt" >&2; exit 1;
    }
    if ldd "$TREE/bin/mysqld" | grep -q 'libabsl_'; then
        echo "FAIL: static 下 mysqld ldd 仍有 libabsl" >&2; exit 1;
    fi
    check_plugins
}

check_shared() {
    local ab pb lib list absl
    ab=$(opt_prefix abseil shared)
    pb=$(opt_prefix libprotobuf shared)
    echo "== shared: abseil=$ab libprotobuf=$pb"
    grep -q 'lib/libabsl_\*\.so' "$ab/build.json" || { echo "FAIL: shared artifacts 不是通配 .so" >&2; exit 1; }
    for lib in "$pb"/lib/libprotobuf.so "$pb"/lib/libprotobuf-lite.so "$pb"/lib/libprotoc.so; do
        list=$(needed "$lib")
        echo "$list" | grep -q 'libabsl_base\.so\.2308\.0\.0' || {
            echo "FAIL: shared abseil 下 $(basename "$lib") 缺 libabsl_base NEEDED" >&2
            exit 1
        }
    done
    absl=$(find "$TREE/lib/phprt" -maxdepth 1 -type f -name 'libabsl_*.so.*' | wc -l)
    echo "lib/phprt absl 真实文件数: $absl"
    [ "$absl" = 85 ] || { echo "FAIL: absl 真实文件数不是 85" >&2; exit 1; }
    "$TREE/bin/mysqld" --version
    absl=$(ldd "$TREE/bin/mysqld" | grep -c 'libabsl_.* => .*/lib/phprt/')
    echo "mysqld ldd absl -> lib/phprt 条数: $absl"
    [ "$absl" -ge 30 ] || { echo "FAIL: mysqld ldd absl 条数过少" >&2; exit 1; }
    if ldd "$TREE/bin/mysqld" | grep -q 'not found'; then
        echo "FAIL: mysqld ldd 有 not found" >&2; exit 1;
    fi
    check_plugins
}

echo "== 1. 默认 bundle（abseil static）"
install_greatsql
check_static

echo "== 2. --dep 'abseil=variant:shared'"
install_greatsql --dep 'abseil=variant:shared'
check_shared

echo "== 3. 切回 --dep 'abseil=variant:static'"
install_greatsql --dep 'abseil=variant:static'
check_static

echo "PASS: GreatSQL 默认 static / --dep abseil=variant:shared / 切回 static 验证通过"
