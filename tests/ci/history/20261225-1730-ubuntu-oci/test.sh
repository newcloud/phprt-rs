#!/usr/bin/env bash
# Ubuntu 24.04 构建实例（chown_unmapped = "ignore"）：全新实例 install nginx@1.31，
# 开启包源镜像（TUNA），Clang 和 GCC 两条路径；Debian 13 / Fedora 43 对照。
set -uo pipefail
REPO="$(cd "$(dirname "${BASH_SOURCE[0]}")/../../../.." && pwd)"
BIN="${BIN:-/home/z/.cargo/target/release/phprt}"
DOWNLOADS="${DOWNLOADS:-/home/z/testphp/downloads}"
WORK="${WORK:-/home/z/testphp/oci-ubuntu}"
MIRROR="${MIRROR:-https://mirrors.tuna.tsinghua.edu.cn}"
rc=0
run_case() {
    local label="$1" image="$2"; shift 2
    local root="$WORK/$label"
    "$BIN" --root "$root" buildimages rm-instance --force "ubu-$label" >/dev/null 2>&1 || true
    rm -rf "$root"; mkdir -p "$root"
    cp -r "$REPO/packages" "$REPO/bundles" "$root/"
    printf 'package_mirror_enable = "enable"\n\n[package_mirror]\napt = "%s"\ndnf = "%s"\n' "$MIRROR" "$MIRROR" > "$root/phprt.toml"
    local start=$(date +%s)
    "$BIN" --root "$root" --download-dir "$DOWNLOADS" --build-dir "$root/build" --parallel 8 \
        install nginx@1.31 --image "$image" --instance-name "ubu-$label" "$@" > "$root/install.log" 2>&1
    local status=$? secs=$(( $(date +%s) - start ))
    local built=$("$root/.phprt/nginx-1.31.11/sbin/nginx" -V 2>&1 | grep -o 'built by .*' || true)
    local ignored=$(grep -c "忽略无映射 id" "$root/install.log") mirrored=$(grep -c "包源已换成镜像" "$root/install.log")
    if [ $status -eq 0 ] && [ -n "$built" ]; then
        echo "PASS $label ${secs}s mirror=$mirrored chown_ignored=$ignored $built"
    else
        echo "FAIL $label status=$status (log: $root/install.log)"; tail -20 "$root/install.log"; rc=1
    fi
}
U=docker.m.daocloud.io/library/ubuntu:24.04
run_case ubuntu2404-clang $U --toolchain clang --no-lto --no-lto-build-environment
run_case ubuntu2404-gcc $U
run_case debian13 docker.m.daocloud.io/library/debian:13
run_case fedora43 quay.io/fedora/fedora:43
exit $rc
