#!/usr/bin/env bash
# 临时验证：构建环境里有 go 时，goruntime / gocache 的实际行为，以及是否污染系统。
set -euo pipefail

REPO=/home/z/testphp/phprtv3
BUILD=/tmp/opencode/go-policy-build
DOWNLOAD_DIR=/home/z/testphp/downloads
PHP_PATH=$REPO/.phprt/php-8.6.0
GO_TARBALL=$DOWNLOAD_DIR/go/go1.27.4.linux-amd64.tar.gz
BIN=/home/z/.cargo/target/release/phprt

rm -rf "$BUILD"; mkdir -p "$BUILD"
WORK=$(mktemp -d /tmp/opencode/go-policy-work-XXXXXX)

cat >"$WORK/inner.sh" <<'INNER'
set -euo pipefail
export DEBIAN_FRONTEND=noninteractive
fail() { echo "FAIL: $*" >&2; exit 1; }

sed -i 's|http://deb.debian.org|http://mirrors.tuna.tsinghua.edu.cn|g' \
    /etc/apt/sources.list.d/debian.sources
apt-get update -qq
apt-get install -y -qq --no-install-recommends \
    build-essential cmake pkg-config ca-certificates xz-utils >/dev/null

# 系统 Go + 记录调用的包装器：能证明 phprt 到底调没调系统 go。
tar -xzf "$GO_TARBALL" -C /usr/local
mv /usr/local/go/bin/go /usr/local/go/bin/go.real
cat >/usr/local/go/bin/go <<'WRAP'
#!/bin/sh
echo "go $*" >> /tmp/go-calls.log
exec /usr/local/go/bin/go.real "$@"
WRAP
chmod +x /usr/local/go/bin/go
ln -sf /usr/local/go/bin/go /usr/local/bin/go
/usr/local/go/bin/go.real version

write_config() {
    cat >"$WORK/phprt.toml" <<EOF
download_dir = "$DOWNLOAD_DIR"
local_build_dir = "$BUILD_DIR"
goproxy_enable = "enable"
goproxy = "https://goproxy.cn,direct"
goruntime = "$1"
gocache = "$2"
EOF
}
phprt() { /usr/local/bin/phprt --root "$WORK" --recipes "$REPO/recipes" "$@"; }
plan_go() { phprt plan frankenphp@1.14 --php-path="$PHP_PATH" | grep -E '^  go '; }

echo "== 有系统 go 时三种 goruntime 的解析（gocache=local）"
write_config auto local;   echo -n "  auto   -> "; plan_go
write_config local local;  echo -n "  local  -> "; plan_go
write_config system local; echo -n "  system -> "; plan_go

snapshot() {
    echo "  /root/.cache: $(ls -A /root/.cache 2>/dev/null | tr '\n' ' ')"
    echo "  /root/go: $(ls -A /root/go 2>/dev/null | tr '\n' ' ')"
    echo "  go env 文件: $(md5sum /root/.config/go/env 2>/dev/null | cut -d' ' -f1)"
    echo "  GOCACHE=$(/usr/local/go/bin/go.real env GOCACHE) GOMODCACHE=$(/usr/local/go/bin/go.real env GOMODCACHE) GOPATH=$(/usr/local/go/bin/go.real env GOPATH)"
}
echo "== 构建前系统状态"
snapshot

echo "== A: goruntime=local（有系统 go，但只用 store）"
write_config local local
: >/tmp/go-calls.log
phprt install frankenphp@1.14 --php-path="$PHP_PATH" >/tmp/a.log 2>&1 || { tail -20 /tmp/a.log; fail "local 构建失败"; }
[ -x "$WORK/.phprt/frankenphp-1.14.0/bin/frankenphp" ] || fail "local 产物缺失"
if [ -s /tmp/go-calls.log ]; then
    echo "  调用了系统 go："; cat /tmp/go-calls.log
    fail "goruntime=local 仍然调用了系统 go"
fi
echo "  系统 go 调用次数 = 0 ✓"
echo "== A 构建后系统状态"
snapshot

echo "== B: goruntime=system + gocache=local"
write_config system local
: >/tmp/go-calls.log
phprt install frankenphp@1.14 --php-path="$PHP_PATH" >/tmp/b.log 2>&1 || { tail -20 /tmp/b.log; fail "system 构建失败"; }
[ -s /tmp/go-calls.log ] || fail "goruntime=system 没有调用系统 go"
echo "  系统 go 调用了 $(wc -l </tmp/go-calls.log) 次 ✓"
[ -d "$BUILD_DIR/goruntime/gocache" ] || fail "缓存没有落到 build/goruntime"
grep -q '构建参数有变化' /tmp/b.log || fail "没有触发重编"
echo "== B 构建后系统状态（应为：无 /root/.cache/go-build、无 /root/go）"
snapshot

echo "== C: goruntime=system + gocache=system（三个缓存变量都不注入）"
c_before=$(stat -c %Y "$BUILD_DIR/goruntime/gocache")
write_config system system
phprt install frankenphp@1.14 --php-path="$PHP_PATH" >/tmp/c.log 2>&1 || { tail -20 /tmp/c.log; fail "system/system 构建失败"; }
c_after=$(stat -c %Y "$BUILD_DIR/goruntime/gocache")
[ "$c_before" = "$c_after" ] || fail "gocache=system 时仍然写了 build/goruntime/gocache"
[ -d /root/.cache/go-build ] || fail "gocache=system 时没有用构建环境自己的 GOCACHE"
echo "  build/goruntime/gocache 未被写 ✓；/root/.cache/go-build 出现 ✓"
echo "== C 构建后系统状态"
snapshot

echo "== 系统 go 自身的配置有没有被改"
/usr/local/go/bin/go.real env GOROOT
[ ! -f /root/.config/go/env ] || cat /root/.config/go/env
echo "DONE"
INNER

podman run --rm --network=host --security-opt label=disable \
    -v "$REPO:$REPO" -v "$BUILD:$BUILD" -v "$DOWNLOAD_DIR:$DOWNLOAD_DIR" \
    -v "$WORK:$WORK" -v "$BIN:/usr/local/bin/phprt:ro" \
    -e PHPRT_IN_CONTAINER=1 -e WORK="$WORK" -e REPO="$REPO" \
    -e BUILD_DIR="$BUILD" -e DOWNLOAD_DIR="$DOWNLOAD_DIR" \
    -e PHP_PATH="$PHP_PATH" -e GO_TARBALL="$GO_TARBALL" \
    docker.m.daocloud.io/library/debian:13 bash "$WORK/inner.sh"
