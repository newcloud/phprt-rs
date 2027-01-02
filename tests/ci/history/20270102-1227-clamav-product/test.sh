#!/usr/bin/env bash
# ClamAV 1.5 官方预编译包产品、API 客户端和 RustFS 流式扫描联动验收记录。
set -euo pipefail

ROOT=${1:-/home/z/testphp/phprtv3}
PHP_BIN=${PHP_BIN:-/usr/bin/php}
P=${PHPRT:-/home/z/.cargo/target/debug/phprt}
cd "$ROOT"

PLAN=$("$P" plan clamav@1.5)
printf '%s\n' "$PLAN" | grep -q 'product:clamav@1.5.5'
if printf '%s\n' "$PLAN" | grep -qiE '(^|[^a-z])(rustc|cargo|cmake)([^a-z]|$)'; then
    echo "plan 不应声明 Rust/Cargo/CMake" >&2
    exit 1
fi
SHOW=$("$P" show clamav@1.5)
printf '%s\n' "$SHOW" | grep -q 'clamav 1.5.5'

T="$ROOT/.phprt/clamav-1.5.5"
for f in bin/clamdscan bin/clamscan bin/freshclam bin/clamconf sbin/clamd \
    lib/private/libclamav.so.12 lib/private/libclammspack.so.0 \
    lib/private/libfreshclam.so.4 lib/private/libclamunrar.so.12 \
    etc/certs/clamav.crt; do
    test -e "$T/$f" || { echo "安装树缺少 $f" >&2; exit 1; }
done
VERSION=$("$T/bin/clamscan" --version)
[ "$VERSION" = "ClamAV 1.5.5" ] || { echo "clamscan 版本异常: $VERSION" >&2; exit 1; }
LDD=$(ldd "$T/sbin/clamd")
printf '%s\n' "$LDD" | grep -q "$T/sbin/../lib/private/libclamav.so.12"
printf '%s\n' "$LDD" | grep -q "$T/sbin/../lib/private/libclammspack.so.0"
if printf '%s\n' "$LDD" | grep -q 'not found'; then
    echo "clamd 有未解析库:" >&2
    printf '%s\n' "$LDD" >&2
    exit 1
fi
"$PHP_BIN" -l packages/product/clamav/share/clamd-scan.php >/dev/null
bash -n packages/product/clamav/share/start-test.sh
bash -n tests/ci/history/20270102-1227-clamav-product/rustfs-clamav-test.sh

CLAM_OUT=$(PHP_BIN="$PHP_BIN" bash packages/product/clamav/share/start-test.sh)
printf '%s\n' "$CLAM_OUT"
for marker in CLAMD_API_PING_OK CLAMD_API_CLEAN_OK CLAMD_API_FOUND_OK CLAMD_CLI_OK CLAMAV_SHARE_TEST_OK; do
    printf '%s\n' "$CLAM_OUT" | grep -q "$marker"
done

CROSS_OUT=$(PHP_BIN="$PHP_BIN" bash tests/ci/history/20270102-1227-clamav-product/rustfs-clamav-test.sh)
printf '%s\n' "$CROSS_OUT"
for marker in RUSTFS_CLAMAV_CLEAN_OK RUSTFS_CLAMAV_FOUND_OK RUSTFS_CLAMAV_SCAN_OK; do
    printf '%s\n' "$CROSS_OUT" | grep -q "$marker"
done

WORK=$(mktemp -d /tmp/opencode/clamav-systemd-verify.XXXXXX)
trap 'rm -rf "$WORK"' EXIT
sed -e "s|@TREE@|$T|g" -e "s|@CLAMD_CONF@|$WORK/clamd.conf|g" \
    packages/product/clamav/share/clamd.service.example > "$WORK/clamd.service"
sed -e "s|@TREE@|$T|g" -e "s|@FRESHCLAM_CONF@|$WORK/freshclam.conf|g" \
    packages/product/clamav/share/freshclam.service.example > "$WORK/freshclam.service"
cp packages/product/clamav/share/freshclam.timer.example "$WORK/freshclam.timer"
systemd-analyze verify "$WORK/clamd.service" "$WORK/freshclam.service" "$WORK/freshclam.timer"
rm -rf "$WORK"

CAT=$(HTTPS_PROXY=http://127.0.0.1:10808 timeout 60 "$P" catalog update --dry-run clamav)
printf '%s\n' "$CAT" | grep -q '无更新 1.5.5'

python3 scripts/check-bundles.py
cargo test -p phprt-extract --quiet >/dev/null

python3 - <<'PY'
from pathlib import Path
import re
paths = [
    Path('docs/manual/CLAMAV.md'),
    Path('docs/history/completed/CLAMAV-PRODUCT.md'),
    Path('packages/product/clamav/share/NOTES.md'),
    Path('docs/manual/RUSTFS.md'),
    Path('packages/product/rustfs/share/NOTES.md'),
    Path('docs/README.md'),
    Path('docs/manual/README.md'),
    Path('docs/manual/USER.md'),
]
pat = re.compile(r'\[[^\]]*\]\(([^)\s]+(?:\s[^)]*)?)\)')
for p in paths:
    for m in pat.finditer(p.read_text()):
        t = m.group(1).strip().strip('<>').split('#', 1)[0]
        if not t or t.startswith(('http://', 'https://', 'mailto:', '#')):
            continue
        if not (p.parent / t).resolve().exists():
            print('BROKEN', p, t)
            raise SystemExit(1)
print('links ok')
PY

echo "CLAMAV_HISTORY_OK"
