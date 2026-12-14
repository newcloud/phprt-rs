#!/usr/bin/env bash
# bundle [dep_variants] 默认 static 与 --dep 'libxcrypt=variant:static|shared'
# 的完整构建验证：实际安装 nginx@1.31，检查 ELF NEEDED 和运行时库。
#
# 用法：
#   PHPRT=/path/to/phprt OFFLINE=1 ./test.sh
#   KEEP=1 ./test.sh                       # 保留临时根
#   DOWNLOAD_DIR=/path/to/downloads ./test.sh
set -euo pipefail
cd "$(dirname "$0")/../../../.."

P=${PHPRT:-}
if [ -n "$P" ] && [ ! -x "$P" ]; then
    echo "PHPRT 不可执行：$P" >&2
    exit 1
fi

phprt() {
    if [ -n "$P" ]; then
        "$P" "$@"
    else
        cargo run --quiet -- "$@"
    fi
}

ROOT=$(mktemp -d /tmp/phprt-dep-variants-XXXXXX)
cleanup() {
    rc=$?
    if [ "${KEEP:-0}" = 1 ] || [ "$rc" -ne 0 ]; then
        echo "安装树：$ROOT" >&2
    else
        rm -rf "$ROOT"
    fi
}
trap cleanup EXIT

DOWNLOAD_DIR="${DOWNLOAD_DIR:-/home/z/testphp/downloads}"
GLOBAL_ARGS=(--root "$ROOT" --recipes "$PWD/recipes")
if [ -d "$DOWNLOAD_DIR" ]; then
    GLOBAL_ARGS+=(--download-dir "$DOWNLOAD_DIR")
fi
INSTALL_ARGS=(--no-refresh --parallel 8)
[ "${OFFLINE:-0}" = "1" ] && INSTALL_ARGS+=(--offline)

TREE="$ROOT/.phprt/nginx-1.31.10"
NGINX="$TREE/sbin/nginx"

install_nginx() {
    local label=$1
    shift
    echo
    echo "== $label"
    phprt "${GLOBAL_ARGS[@]}" install nginx@1.31 "$@" "${INSTALL_ARGS[@]}"
    [ -x "$NGINX" ] || { echo "FAIL: 缺少 $NGINX" >&2; exit 1; }
}

needed() {
    readelf -d "$NGINX" | sed -n 's/.*(NEEDED).*\[\(.*\)\]/\1/p'
}

check_without_libcrypt() {
    local label=$1
    local list
    list=$(needed)
    echo "$list" | sed 's/^/  NEEDED /'
    if echo "$list" | grep -q 'libcrypt\.so'; then
        echo "FAIL: $label 仍然依赖动态 libcrypt" >&2
        exit 1
    fi
    echo "$list" | grep -q 'libcrypto\.so\.' || { echo "FAIL: $label 缺少动态 libcrypto" >&2; exit 1; }
    echo "$list" | grep -q 'libpcre2-8\.so\.' || { echo "FAIL: $label 缺少动态 libpcre2-8" >&2; exit 1; }
    echo "$list" | grep -q 'libz\.so\.' || { echo "FAIL: $label 缺少动态 libz" >&2; exit 1; }
}

check_with_libcrypt() {
    local label=$1
    local list
    list=$(needed)
    echo "$list" | sed 's/^/  NEEDED /'
    echo "$list" | grep -q 'libcrypt\.so\.2' || {
        echo "FAIL: $label 没有动态链接 phprt 的 libcrypt.so.2" >&2
        exit 1
    }
    echo "$list" | grep -q 'libcrypto\.so\.' || { echo "FAIL: $label 缺少动态 libcrypto" >&2; exit 1; }
    find "$TREE/lib" -name 'libcrypt.so.2*' | grep -q . || {
        echo "FAIL: $label 安装树里没有 libcrypt.so.2 运行时库" >&2
        exit 1
    }
    "$NGINX" -v
}

# 1. bundle 默认：libxcrypt = "static"
install_nginx "默认 bundle：libxcrypt static"
check_without_libcrypt "默认 bundle"
[ -f "$TREE/sbin/nginx" ]

# 2. 显式 static：与 bundle 默认一致
install_nginx "--dep libxcrypt=variant:static" --reinstall --dep 'libxcrypt=variant:static'
check_without_libcrypt "--dep libxcrypt=variant:static"

# 3. 显式 shared：覆盖 bundle 默认，构建 shared 变体
install_nginx "--dep libxcrypt=variant:shared" --reinstall --dep 'libxcrypt=variant:shared'
check_with_libcrypt "--dep libxcrypt=variant:shared"

# 4. 再切回 static：确认覆盖是双向可逆的
install_nginx "切回 --dep libxcrypt=variant:static" --reinstall --dep 'libxcrypt=variant:static'
check_without_libcrypt "切回 --dep libxcrypt=variant:static"

echo
echo "PASS: nginx 默认 / --dep static / --dep shared / 切回 static 构建验证通过"
