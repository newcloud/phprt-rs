#!/usr/bin/env bash
# 发行包 + Debian 13 build image 构建 GreatSQL 8.4 验证。
# 用法：PKG=/path/to/phprt-0.4.0-x86_64-unknown-linux-gnu ./test.sh
# 先跑 install，再检查静态 abseil 和运行 GreatSQL。
set -euo pipefail

PKG=${PKG:-/home/z/testphp/phprt-local-release-debian13/phprt-0.4.0-x86_64-unknown-linux-gnu}
IMAGE=${IMAGE:-docker.m.daocloud.io/library/debian:13}
INSTANCE=${INSTANCE:-greatsql-debian13}
TREE="$PKG/.phprt/greatsql-8.4.4-5"
REPO=$(cd "$(dirname "$0")/../../../.." && pwd)

cd "$PKG"
[ -f phprt.local.toml ] || { echo "FAIL: 缺少 phprt.local.toml" >&2; exit 1; }
./phprt --version

if [ "${SKIP_INSTALL:-0}" != 1 ]; then
    ./phprt install greatsql@8.4 --reinstall --image "$IMAGE" --instance-name "$INSTANCE" \
        --dep 'libprotobuf=source:managed' --dep 'tirpc=source:managed' \
        --no-refresh --parallel 8
fi

python3 - "$PKG/.phprt/greatsql-8.4/state.json" <<'PY'
import json, sys
s = json.load(open(sys.argv[1]))
assert s["build"]["mode"] == "oci", s.get("build")
assert "debian" in s["build"]["image_ref"], s.get("build")
assert s["deps"]["abseil"]["variants"] == ["static"], s["deps"]["abseil"]
assert s["deps"]["libprotobuf"]["source"] == "managed", s["deps"]["libprotobuf"]
PY

AB=$(for d in "$PKG"/.phprt/opt/abseil-*; do
    [ -f "$d/build.json" ] || continue
    grep -q '"variant": "static"' "$d/build.json" && echo "$d"
done | tail -1)
[ -n "$AB" ] || { echo "FAIL: 找不到 static abseil 前缀" >&2; exit 1; }
[ "$(find "$AB/lib" -maxdepth 1 -type f -name 'libabsl_*.a' | wc -l)" = 85 ] || {
    echo "FAIL: static abseil .a 数量不是 85" >&2; exit 1;
}
[ "$(find "$AB/lib" -maxdepth 1 -name 'libabsl_*.so*' | wc -l)" = 0 ] || {
    echo "FAIL: static abseil 前缀混入 .so" >&2; exit 1;
}

PB=$(for d in "$PKG"/.phprt/opt/libprotobuf-*; do
    [ -f "$d/lib/libprotobuf.so" ] && echo "$d/lib/libprotobuf.so"
done | head -1)
[ -n "$PB" ] || { echo "FAIL: 找不到 libprotobuf.so" >&2; exit 1; }
if readelf -d "$PB" | grep NEEDED | grep 'libabsl_' >/dev/null; then
    echo "FAIL: libprotobuf.so 仍 NEEDED libabsl_*" >&2; exit 1
fi
nm -D "$PB" | grep 'SpinLockWait' >/dev/null || { echo "FAIL: libprotobuf.so 没导出 absl 符号" >&2; exit 1; }
[ "$(find "$TREE/lib/phprt" -maxdepth 1 -type f -name 'libabsl_*.so.*' | wc -l)" = 0 ] || {
    echo "FAIL: lib/phprt 有 libabsl_*.so" >&2; exit 1;
}

for f in "$TREE"/lib/plugin/*.so; do
    out=$(ldd "$f" 2>/dev/null | grep 'not found' || true)
    if [ -n "$out" ]; then
        echo "FAIL: $(basename "$f") 有未解析库: $out" >&2; exit 1
    fi
done

bash "$REPO/tests/ci/history/20261208-0155-greatsql-product/test.sh" "$PKG"
echo "PASS: Debian 13 buildimage + 发行包 GreatSQL 8.4 验证通过"
