#!/usr/bin/env bash
# RustFS 1.1 gnu 二进制产品与 PHP S3 联动验收记录。
set -euo pipefail

ROOT=${1:-/home/z/testphp/phprtv3}
P=${PHPRT:-/home/z/.cargo/target/debug/phprt}
PHP_BIN=${PHP_BIN:-/usr/bin/php}
cd "$ROOT"

PLAN=$("$P" plan rustfs@1.1)
printf '%s\n' "$PLAN" | grep -q 'product:rustfs@1.1.0'
if printf '%s\n' "$PLAN" | grep -qiE '(^|[^a-z])(rustc|cargo)([^a-z]|$)'; then
    echo "plan 不应声明 Rust/Cargo" >&2
    exit 1
fi

T="$ROOT/.phprt/rustfs-1.1.0"
test -x "$T/bin/rustfs"
[ "$(find "$T" -maxdepth 3 -name 'rustfs.cpu-symbol-catalog*' | wc -l)" = 0 ]
VERSION=$("$T/bin/rustfs" --version)
printf '%s\n' "$VERSION" | grep -q '^rustfs 1\.1\.0'
LDD=$(ldd "$T/bin/rustfs")
printf '%s\n' "$LDD" | grep -q 'libc\.so\.6'
SHOW=$("$P" show rustfs@1.1)
printf '%s\n' "$SHOW" | grep -q 'rustfs 1.1.0'

OUT=$(PHP_BIN="$PHP_BIN" bash packages/product/rustfs/share/start-test.sh)
printf '%s\n' "$OUT"
printf '%s\n' "$OUT" | grep -q 'PHP_S3_SMOKE_OK'
printf '%s\n' "$OUT" | grep -q 'PHP_S3_AUTH_DENIED_OK'
printf '%s\n' "$OUT" | grep -q 'RUSTFS_SHARE_TEST_OK'

WORK=/tmp/opencode/rustfs-systemd-verify
rm -rf "$WORK"
mkdir -p "$WORK/data" "$WORK/logs" "$WORK/home"
sed -e "s|@TREE@|$T|g" -e "s|@ENV_FILE@|$WORK/rustfs.env|g" \
    -e "s|@DATA_DIR@|$WORK/data|g" \
    packages/product/rustfs/share/rustfs.service.example > "$WORK/rustfs.service"
sed -e "s|@DATA_DIR@|$WORK/data|g" \
    -e "s|@LOG_DIR@|$WORK/logs|g" \
    -e "s|@HOME_DIR@|$WORK/home|g" \
    -e "s|@S3_ADDR@|127.0.0.1:19410|g" \
    -e "s|@CONSOLE_ADDR@|127.0.0.1:19411|g" \
    -e "s|@ACCESS_KEY@|rustfs-test-admin-key|g" \
    -e "s|@SECRET_KEY@|rustfs-test-secret-key-123456|g" \
    -e "s|@WEB_ORIGIN@|http://web.test:3100|g" \
    packages/product/rustfs/share/rustfs.env.example > "$WORK/rustfs.env"
chmod 600 "$WORK/rustfs.env"
systemd-analyze verify "$WORK/rustfs.service"
rm -rf "$WORK"

CAT=$("$P" catalog update --dry-run rustfs)
printf '%s\n' "$CAT" | grep -q '无更新 1.1.0'
python3 scripts/check-bundles.py
cargo test -p phprt-upstream --quiet >/dev/null

echo "rustfs 1.1.0 OK"
