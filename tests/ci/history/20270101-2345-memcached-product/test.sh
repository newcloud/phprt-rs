#!/usr/bin/env bash
# Memcached 产品、libevent 依赖、产品 share 和 PHP memcached 扩展 share 验收记录。
set -euo pipefail

ROOT=${1:-/home/z/testphp/phprtv3}
P=${PHPRT:-/home/z/.cargo/target/debug/phprt}
cd "$ROOT"

# 1. 依赖/产品/安装树
PLAN=$("$P" plan memcached@1.6)
printf '%s\n' "$PLAN" | grep -q 'dep:libevent'
printf '%s\n' "$PLAN" | grep -q 'memcached@1.6.47'
if printf '%s\n' "$PLAN" | grep -qiE 'dep:openssl|component:openssl|--enable-(tls|sasl|seccomp)'; then
    echo "plan 不应引入未启用的 TLS/SASL/seccomp/OpenSSL 依赖" >&2
    exit 1
fi

T="$ROOT/.phprt/memcached-1.6.47"
test -x "$T/bin/memcached"
"$T/bin/memcached" -V | grep -q 'memcached 1\.6\.47'
ldd "$T/bin/memcached" | grep -q 'libevent-2.1.so.7 .*/lib/phprt/libevent-2.1.so.7'
"$P" show memcached@1.6 | grep -q 'memcached 1.6.47'

# 2. 产品 share
OUT=$(bash packages/product/memcached/share/start-test.sh)
printf '%s\n' "$OUT"
printf '%s\n' "$OUT" | grep -q 'MEMCACHED_SHARE_TEST_OK'

WORK=/tmp/opencode/memcached-systemd-verify
rm -rf "$WORK"
mkdir -p "$WORK"
sed -e "s|@TREE@|$T|g" -e 's|@LISTEN@|127.0.0.1|g' \
    -e 's|@PORT@|11229|g' -e 's|@MEMORY_MB@|64|g' \
    packages/product/memcached/share/memcached.service.example > "$WORK/memcached.service"
systemd-analyze verify "$WORK/memcached.service"
rm -rf "$WORK"

# 3. 扩展 share（fresh phprt-built shared PHP 树；不存在时使用 full-ext 树）
if [ -x /tmp/opencode/php-memcached-test-root/myphp-8.5 ]; then
    PHP_BIN=/tmp/opencode/php-memcached-test-root/myphp-8.5
else
    PHP_BIN="$ROOT/.phprt/php-full-ext-8.5.14-backup-2026-12-30-1408/bin/php"
fi
EXT_OUT=$(PHP_BIN="$PHP_BIN" bash packages/components/php/memcached/share/test.sh)
printf '%s\n' "$EXT_OUT"
printf '%s\n' "$EXT_OUT" | grep -q 'PHP_MEMCACHED_SHARE_TEST_OK'

# 4. catalog / 上游检查
CAT_MEM=$("$P" catalog update --dry-run memcached)
printf '%s\n' "$CAT_MEM" | grep -q '无更新 1.6.47'
CAT_EVT=$("$P" catalog update --dry-run libevent)
printf '%s\n' "$CAT_EVT" | grep -q '无更新 2.1.13'
python3 scripts/check-bundles.py
cargo test -p phprt-upstream --quiet >/dev/null

echo "memcached 1.6.47 OK"
