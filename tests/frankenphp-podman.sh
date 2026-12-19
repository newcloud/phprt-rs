#!/usr/bin/env bash
# FrankenPHP + Go 策略回归：在 podman 的 Debian 13 里从零编译。
#
# 覆盖三件事：
#   1. goruntime = "system" 且容器里没有 go  -> 必须明确报错；
#   2. goruntime = "auto"（默认）           -> 用 phprt 下载的 Go 编译，
#      三个缓存目录落在 <build>/goruntime/；
#   3. 容器里装好 Go 后 goruntime = "system" -> 用系统 Go 重编，验证策略生效。
#
# 用法：
#   tests/frankenphp-podman.sh
#   IMAGE=docker.io/library/debian:13 tests/frankenphp-podman.sh
#   MIRROR=http://mirrors.aliyun.com tests/frankenphp-podman.sh   # 容器内 apt 源
#   BUILD_DIR=/data/build DOWNLOAD_DIR=/data/downloads PHP_PATH=/opt/php \
#     tests/frankenphp-podman.sh
#   KEEP=1 tests/frankenphp-podman.sh     # 保留临时根，便于排查
#
# 前置：podman；Debian 13 镜像；一个已经装好的 ZTS + embed PHP 树（默认
# <repo>/.phprt/php-8.6.0，需要 bin/php、bin/php-config、lib/libphp.so）。
# PHP 用现成的树，脚本不重编 PHP；只清空 BUILD_DIR 的内容（缓存可以重建），
# 下载缓存和 PHP 树不动。
set -euo pipefail

REPO="$(cd "$(dirname "${BASH_SOURCE[0]}")/.." && pwd)"
PARENT="$(cd "$REPO/.." && pwd)"
IMAGE="${IMAGE:-docker.m.daocloud.io/library/debian:13}"
BUILD_DIR="${BUILD_DIR:-$PARENT/build}"
DOWNLOAD_DIR="${DOWNLOAD_DIR:-$PARENT/downloads}"
PHP_PATH="${PHP_PATH:-$REPO/.phprt/php-8.6.0}"
GO_TARBALL="${GO_TARBALL:-$DOWNLOAD_DIR/go/go1.27.5.linux-amd64.tar.gz}"
# 容器内 apt 换的源；只换 deb.debian.org 部分，debian-security 一起跟上。
# 用 http：debian:13 基础镜像里没有 ca-certificates，https 会证书校验失败；
# 包本身仍由 apt 的 keyring 验签。
MIRROR="${MIRROR:-http://mirrors.tuna.tsinghua.edu.cn}"
KEEP="${KEEP:-0}"

fail() {
    echo "FAIL: $*" >&2
    exit 1
}

command -v podman >/dev/null || fail "找不到 podman"
[ -d "$BUILD_DIR" ] || fail "BUILD_DIR 不存在：$BUILD_DIR"
[ -d "$DOWNLOAD_DIR" ] || fail "DOWNLOAD_DIR 不存在：$DOWNLOAD_DIR"
[ -x "$PHP_PATH/bin/php" ] || fail "PHP 树不完整：$PHP_PATH/bin/php"
[ -x "$PHP_PATH/bin/php-config" ] || fail "PHP 树不完整：$PHP_PATH/bin/php-config"
[ -e "$PHP_PATH/lib/libphp.so" ] || fail "PHP 树不完整：$PHP_PATH/lib/libphp.so"
[ -e "$GO_TARBALL" ] || fail "找不到 Go 预编译包：$GO_TARBALL"

# 清空构建目录。GOMODCACHE 是 0444/0555，先加写权限，否则 rm 会失败。
[ "$BUILD_DIR" != "/" ] || fail "BUILD_DIR 不能是 /"
chmod -R u+w "$BUILD_DIR" 2>/dev/null || true
find "$BUILD_DIR" -mindepth 1 -maxdepth 1 -exec rm -rf {} +

# 在宿主编译 phprt（容器里不装 Rust）。
cargo build --release --manifest-path "$REPO/Cargo.toml" >/dev/null
TARGET_DIR="$(cargo metadata --no-deps --format-version 1 --manifest-path "$REPO/Cargo.toml" \
    | sed -n 's/.*"target_directory":"\([^"]*\)".*/\1/p')"
[ -n "$TARGET_DIR" ] || fail "拿不到 cargo target_directory"
BIN="$TARGET_DIR/release/phprt"
[ -x "$BIN" ] || fail "找不到 phprt：$BIN"

WORK="$(mktemp -d "${TMPDIR:-/tmp}/phprt-frankenphp-podman-XXXXXX")"
cleanup() { [ "$KEEP" = 1 ] || rm -rf "$WORK"; }
ln -s "$REPO/packages" "$WORK/packages"
ln -s "$REPO/bundles" "$WORK/bundles"
trap cleanup EXIT

cat >"$WORK/inner.sh" <<'INNER'
set -euo pipefail
export DEBIAN_FRONTEND=noninteractive

fail() { echo "FAIL: $*" >&2; exit 1; }

write_config() {
    local policy=$1
    cat >"$WORK/phprt.toml" <<EOF
download_dir = "$DOWNLOAD_DIR"
local_build_dir = "$BUILD_DIR"
goproxy_enable = "enable"
goproxy = "https://goproxy.cn,direct"
enable_github_proxy_download = "enable"
goruntime = "$policy"
gocache = "local"
EOF
}

phprt() { /usr/local/bin/phprt --root "$WORK" "$@"; }

echo "== 换 Debian 源：$MIRROR"
if [ -f /etc/apt/sources.list.d/debian.sources ]; then
    sed -i "s|http://deb.debian.org|$MIRROR|g" /etc/apt/sources.list.d/debian.sources
else
    sed -i "s|http://deb.debian.org|$MIRROR|g" /etc/apt/sources.list
fi
grep -h '^URIs:' /etc/apt/sources.list.d/debian.sources 2>/dev/null || true

echo "== 安装构建命令"
apt-get update -qq
apt-get install -y -qq --no-install-recommends \
    build-essential cmake pkg-config ca-certificates xz-utils >/dev/null

echo "== 1/3 goruntime=system，没有 go：应当报错"
write_config system
if phprt install frankenphp@1.14 --php-path="$PHP_PATH" >"$WORK/system-missing.log" 2>&1; then
    cat "$WORK/system-missing.log" >&2
    fail "system 模式没有 go 时没有失败"
fi
grep -q 'goruntime = "system"' "$WORK/system-missing.log" \
    || { cat "$WORK/system-missing.log" >&2; fail "报错里没有策略说明"; }
grep -q '找不到 go' "$WORK/system-missing.log" \
    || { cat "$WORK/system-missing.log" >&2; fail "报错里没有说明缺 go"; }
echo "   ok"

echo "== 2/3 goruntime=auto：下载 Go 并编译"
write_config auto
phprt plan frankenphp@1.14 --php-path="$PHP_PATH" | grep -Eq 'go [0-9.]+ \(store\)' \
    || fail "plan 没有解析到 store 的 go"
phprt install frankenphp@1.14 --php-path="$PHP_PATH"
"$WORK/.phprt/frankenphp-1.14.0/bin/frankenphp" version >/dev/null \
    || fail "编译出来的 frankenphp 跑不起来"

[ -d "$BUILD_DIR/goruntime/gocache" ] || fail "缺少 build/goruntime/gocache"
[ -d "$BUILD_DIR/goruntime/gomodcache" ] || fail "缺少 build/goruntime/gomodcache"
[ -d "$BUILD_DIR/goruntime/gopath" ] || fail "缺少 build/goruntime/gopath"
for dir in gocache gomodcache gopath; do
    [ ! -e "$BUILD_DIR/$dir" ] || fail "build 顶层不应该有 $dir"
done
extra="$(ls -A "$BUILD_DIR" | grep -vE '^(build-.*|goruntime|logs|tools)$' || true)"
[ -z "$extra" ] || fail "build 顶层多了：$extra"
echo "   ok"

echo "== 3/3 装好系统 Go 后 goruntime=system：重编 FrankenPHP"
tar -xzf "$GO_TARBALL" -C /usr/local
ln -sf /usr/local/go/bin/go /usr/local/bin/go
go version
write_config system
phprt plan frankenphp@1.14 --php-path="$PHP_PATH" | grep -Eq 'go [0-9.]+ \(host\)' \
    || fail "plan 没有解析到系统 go"
phprt install frankenphp@1.14 --php-path="$PHP_PATH" 2>&1 | tee "$WORK/system-install.log"
grep -q '构建参数有变化' "$WORK/system-install.log" \
    || fail "system 模式没有触发重编（策略变化没进指纹？）"
"$WORK/.phprt/frankenphp-1.14.0/bin/frankenphp" version >/dev/null \
    || fail "system Go 重编的 frankenphp 跑不起来"
[ -d "$BUILD_DIR/goruntime/gomodcache" ] || fail "system 模式下缓存目录丢了"
echo "   ok"

echo
echo "全部通过：build 顶层 = $(ls -A "$BUILD_DIR" | tr '\n' ' ')"
INNER

podman run --rm \
    --network=host \
    --security-opt label=disable \
    -v "$REPO:$REPO" \
    -v "$BUILD_DIR:$BUILD_DIR" \
    -v "$DOWNLOAD_DIR:$DOWNLOAD_DIR" \
    -v "$WORK:$WORK" \
    -v "$BIN:/usr/local/bin/phprt:ro" \
    -e PHPRT_IN_CONTAINER=1 \
    -e WORK="$WORK" \
    -e REPO="$REPO" \
    -e BUILD_DIR="$BUILD_DIR" \
    -e DOWNLOAD_DIR="$DOWNLOAD_DIR" \
    -e PHP_PATH="$PHP_PATH" \
    -e GO_TARBALL="$GO_TARBALL" \
    -e MIRROR="$MIRROR" \
    "$IMAGE" bash "$WORK/inner.sh"

echo "frankenphp podman 测试通过"
