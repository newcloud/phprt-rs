#!/usr/bin/env bash
# 宿主 Clang 选择 + OCI 自动安装 clang 的 nginx 验证：Fedora 43 / Debian 13 构建镜像。
# 用法：tests/ci/history/20261224-1200-clang-oci-nginx/test.sh
set -euo pipefail

REPO="$(cd "$(dirname "${BASH_SOURCE[0]}")/../../../.." && pwd)"
BIN="${BIN:-$(cargo metadata --no-deps --format-version 1 --manifest-path "$REPO/Cargo.toml" \
    | sed -n 's/.*"target_directory":"\([^"]*\)".*/\1/p')/release/phprt}"
DOWNLOADS="${DOWNLOADS:-/home/z/testphp/downloads}"
WORK_ROOT="${WORK_ROOT:-/tmp/opencode/clang-oci-nginx}"

[ -x "$BIN" ] || { echo "FAIL: 找不到 release 二进制 $BIN" >&2; exit 1; }

run_case() {
    local label="$1" image="$2" instance="$3"
    local root="$WORK_ROOT/$label"
    rm -rf "$root"
    mkdir -p "$root"
    ln -s "$REPO/packages" "$root/packages"
    ln -s "$REPO/bundles" "$root/bundles"
    local log="$root/install.log"
    "$BIN" --root "$root" --download-dir "$DOWNLOADS" \
        --build-dir "$root/build" --parallel 8 \
        install nginx@1.31 --image "$image" --instance-name "$instance" \
        --toolchain clang --no-lto --no-lto-build-environment \
        >"$log" 2>&1 || { tail -80 "$log" >&2; exit 1; }
    python3 - "$root/.phprt/nginx-1.31/state.json" <<'PY'
import json, sys
s = json.load(open(sys.argv[1]))
assert s["build"]["mode"] == "oci", s.get("build")
c = s["compiler"]
assert c["family"] == "clang", c
assert c["cc"] == "clang" and c["cxx"] == "clang++", c
assert c["source"] == "cli", c
PY
    local bin="$root/.phprt/nginx-1.31.11/sbin/nginx"
    "$bin" -V 2>&1 | grep -q "built by clang"
    echo "PASS $label: $("$bin" -V 2>&1 | grep 'built by clang')"
}

run_case fedora43 "fedora43" "clang-nginx-fedora43"
run_case debian13 "docker.m.daocloud.io/library/debian:13" "clang-nginx-debian13"
