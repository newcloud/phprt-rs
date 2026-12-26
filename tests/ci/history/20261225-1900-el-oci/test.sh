#!/usr/bin/env bash
# openEuler / AlmaLinux 构建实例：全新实例 install nginx@1.31（GCC、Clang 关 LTO）
# 和 php@8.5 默认组件（默认 LTO），开启包源镜像（每个 dnf 发行版用自己的键）。
# 用法：test.sh [用例标签...]；不写跑全部。BIN 要用 glibc 足够旧的 phprt（AlmaLinux 8 编译）。
set -uo pipefail
REPO="$(cd "$(dirname "${BASH_SOURCE[0]}")/../../../.." && pwd)"
BIN="${BIN:-/home/z/testphp/el8target2/release/phprt}"
DOWNLOADS="${DOWNLOADS:-/home/z/testphp/downloads}"
WORK="${WORK:-/home/z/testphp/oci-el}"
rc=0
mirror_conf() {
    cat <<C
package_mirror_enable = "enable"

[package_mirror]
apt = "https://mirrors.tuna.tsinghua.edu.cn"
dnf = "https://mirrors.tuna.tsinghua.edu.cn"
openeuler = "https://mirrors.tuna.tsinghua.edu.cn"
almalinux = "https://mirrors.aliyun.com"
C
}
run_case() {
    local label="$1" image="$2" product="$3"; shift 3
    local root="$WORK/$label"
    "$BIN" --root "$root" buildimages rm-instance --force "el-$label" >/dev/null 2>&1 || true
    rm -rf "$root"; mkdir -p "$root"
    # RES：资源快照目录（默认仓库本身）；工作区有别人未完成的 recipe 时用 git archive 的快照
    cp -r "${RES:-$REPO}/packages" "${RES:-$REPO}/bundles" "$root/"
    mirror_conf > "$root/phprt.toml"
    local start=$(date +%s)
    "$BIN" --root "$root" --download-dir "$DOWNLOADS" --build-dir "$root/build" --parallel 8 \
        install "$product" --image "$image" --instance-name "el-$label" "$@" > "$root/install.log" 2>&1
    local status=$? secs=$(( $(date +%s) - start ))
    local mirrored=$(grep -c "包源已换成镜像" "$root/install.log")
    # [families.el] 的效果：实例 /etc/group 里 mail 组是否被删
    local rootfs="$HOME/.local/share/phprt/buildimages/instances/phprt-el-$label/bundle/rootfs"
    local mail=$(grep -c "^mail:" "$rootfs/etc/group" 2>/dev/null || true)
    local built
    case "$product" in
        nginx*) built=$("$root"/.phprt/nginx-*/sbin/nginx -V 2>&1 | grep -o 'built by .*' || true) ;;
        php*) built=$(cd "$root" && ./myphp-8.5 -v 2>&1 | head -1 || true) ;;
    esac
    if [ $status -eq 0 ] && [ -n "$built" ]; then
        echo "PASS $label ${secs}s mirror=$mirrored mail_group=${mail:-?} $built"
    else
        echo "FAIL $label status=$status (log: $root/install.log)"; tail -20 "$root/install.log"; rc=1
    fi
}
OE=docker.m.daocloud.io/openeuler/openeuler:24.03-lts-sp4
A10=docker.m.daocloud.io/library/almalinux:10
A9=docker.m.daocloud.io/library/almalinux:9
CLANG=(--toolchain clang --no-lto --no-lto-build-environment)
DEB=docker.m.daocloud.io/library/debian:13
UBU=docker.m.daocloud.io/library/ubuntu:24.04
FED=quay.io/fedora/fedora:43
cases=(
    "oe2403-gcc|$OE|nginx@1.31|"
    "oe2403-clang|$OE|nginx@1.31|${CLANG[*]}"
    "oe2403-php|$OE|php@8.5|"
    "alma10-gcc|$A10|nginx@1.31|"
    "alma10-clang|$A10|nginx@1.31|${CLANG[*]}"
    "alma10-php|$A10|php@8.5|"
    "alma9-gcc|$A9|nginx@1.31|"
    "alma9-clang|$A9|nginx@1.31|${CLANG[*]}"
    "alma9-php|$A9|php@8.5|"
    # 回归：确认 [families.el] 不命中其他发行版
    "debian13-gcc|$DEB|nginx@1.31|"
    "ubuntu2404-gcc|$UBU|nginx@1.31|"
    "fedora43-gcc|$FED|nginx@1.31|"
)
for entry in "${cases[@]}"; do
    IFS='|' read -r label image product extra <<< "$entry"
    if [ $# -gt 0 ] && [[ " $* " != *" $label "* ]]; then continue; fi
    # shellcheck disable=SC2086
    run_case "$label" "$image" "$product" $extra
done
exit $rc
