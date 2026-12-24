#!/usr/bin/env bash
# 构建实例包源镜像：Debian 13 / Fedora 43 / Ubuntu 24.04 镜像里 install nginx（Clang，关 LTO），
# 每个用例都是全新实例，phprt.toml 开启 package_mirror（清华 TUNA）。
set -uo pipefail
REPO="$(cd "$(dirname "${BASH_SOURCE[0]}")/../../../.." && pwd)"
BIN="${BIN:-/home/z/.cargo/target/release/phprt}"
DOWNLOADS="${DOWNLOADS:-/home/z/testphp/downloads}"
WORK="${WORK:-/tmp/opencode/package-mirror-oci}"
MIRROR="${MIRROR:-https://mirrors.tuna.tsinghua.edu.cn}"
rc=0
run_case() {
    local label="$1" image="$2"
    local root="$WORK/$label"
    "$BIN" --root "$root" buildimages rm-instance --force "mirror-$label" >/dev/null 2>&1 || true
    rm -rf "$root"; mkdir -p "$root"
    ln -s "$REPO/packages" "$root/packages"
    ln -s "$REPO/bundles" "$root/bundles"
    printf 'package_mirror_enable = "enable"\n\n[package_mirror]\napt = "%s"\ndnf = "%s"\n' "$MIRROR" "$MIRROR" > "$root/phprt.toml"
    local start=$(date +%s)
    "$BIN" --root "$root" --download-dir "$DOWNLOADS" --build-dir "$root/build" --parallel 8 \
        install nginx@1.31 --image "$image" --instance-name "mirror-$label" \
        --toolchain clang --no-lto --no-lto-build-environment > "$root/install.log" 2>&1
    local status=$? secs=$(( $(date +%s) - start ))
    local mirrored=$(grep -c "包源已换成镜像" "$root/install.log")
    local built=$("$root/.phprt/nginx-1.31.11/sbin/nginx" -V 2>&1 | grep -o 'built by .*' || true)
    if [ $status -eq 0 ] && [ -n "$built" ]; then
        echo "PASS $label ${secs}s mirror_files=$mirrored $built"
    else
        echo "FAIL $label status=$status (log: $root/install.log)"; tail -20 "$root/install.log"; rc=1
    fi
}
run_case debian13 docker.m.daocloud.io/library/debian:13
run_case fedora43 quay.io/fedora/fedora:43
run_case ubuntu2404 docker.m.daocloud.io/library/ubuntu:24.04
exit $rc
