#!/usr/bin/env bash
# net-snmp 不再链宿主 libnl：宿主装了 libnl3-devel 时，runtime-lib 单独装 net-snmp
# 的 shared / static 两个变体，net-snmp-config 和 DT_NEEDED 里都不能出现 libnl。
# 用法：tests/ci/history/20261230-1520-netsnmp-libnl-runtime-lib/test.sh
set -euo pipefail
REPO="$(cd "$(dirname "${BASH_SOURCE[0]}")/../../../.." && pwd)"
BIN="${BIN:-$(cargo metadata --no-deps --format-version 1 --manifest-path "$REPO/Cargo.toml" \
    | sed -n 's/.*"target_directory":"\([^"]*\)".*/\1/p')/release/phprt}"
ROOT="${WORK_ROOT:-/home/z/testphp/build/rtlib-netsnmp}"
mkdir -p "$ROOT"; ln -sfn "$REPO/packages" "$ROOT/packages"; ln -sfn "$REPO/bundles" "$ROOT/bundles"
rpm -q libnl3-devel >/dev/null || echo "注意：宿主没有 libnl3-devel，本测试测不出泄漏"
for v in shared static; do
    extra=(); [ "$v" = static ] && extra=(--lib-variant static --deps-variant static)
    "$BIN" --root "$ROOT" --download-dir /home/z/testphp/downloads --build-dir "$ROOT/build" \
        install --type=runtime-lib net-snmp@5.9 --dep openssl=3.5 "${extra[@]}" --ui plain \
        >"$ROOT/$v.log" 2>&1
    prefix=$(grep -o '\.phprt/opt/net-snmp-[^ :]*' "$ROOT/$v.log" | tail -1)
    ! grep -q 'libnl\|nl-3' "$ROOT/$prefix/bin/net-snmp-config"
    if [ "$v" = shared ]; then
        ! readelf -d "$ROOT/$prefix"/lib/*.so.* | grep -q 'libnl'
    fi
    echo "PASS $v: $prefix"
done
