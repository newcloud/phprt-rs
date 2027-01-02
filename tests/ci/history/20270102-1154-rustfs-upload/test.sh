#!/usr/bin/env bash
# RustFS 直传/清理 share 验收记录。
set -euo pipefail

ROOT=${1:-/home/z/testphp/phprtv3}
PHP_BIN=${PHP_BIN:-/usr/bin/php}
cd "$ROOT"

"$PHP_BIN" -l packages/product/rustfs/share/s3-presign.php >/dev/null
"$PHP_BIN" -l packages/product/rustfs/share/upload-flow.php >/dev/null
bash -n packages/product/rustfs/share/upload-test.sh
bash -n packages/product/rustfs/share/start-test.sh

UP_OUT=$(PHP_BIN="$PHP_BIN" bash packages/product/rustfs/share/upload-test.sh)
printf '%s\n' "$UP_OUT"
for marker in CORS_PREFLIGHT_OK PRESIGN_DIRECT_PUT_OK PRESIGN_NEGATIVE_OK \
    VALIDATION_REJECT_OK CANCEL_OK REPLACE_OK CLEANUP_OK RUSTFS_UPLOAD_TEST_OK; do
    printf '%s\n' "$UP_OUT" | grep -q "$marker"
done

START_OUT=$(PHP_BIN="$PHP_BIN" bash packages/product/rustfs/share/start-test.sh)
printf '%s\n' "$START_OUT"
printf '%s\n' "$START_OUT" | grep -q 'PHP_S3_SMOKE_OK'
printf '%s\n' "$START_OUT" | grep -q 'PHP_S3_AUTH_DENIED_OK'
printf '%s\n' "$START_OUT" | grep -q 'RUSTFS_SHARE_TEST_OK'

WORK=$(mktemp -d /tmp/opencode/rustfs-systemd-verify.XXXXXX)
trap 'rm -rf "$WORK"' EXIT
mkdir -p "$WORK/data" "$WORK/logs" "$WORK/home"
TREE="$ROOT/.phprt/rustfs-1.1.0"
sed -e "s|@TREE@|$TREE|g" -e "s|@ENV_FILE@|$WORK/rustfs.env|g" \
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
grep -q '^RUSTFS_CORS_ALLOWED_ORIGINS=http://web.test:3100$' "$WORK/rustfs.env"
systemd-analyze verify "$WORK/rustfs.service"

python3 - <<'PY'
from pathlib import Path
import re
paths = [
    Path('docs/manual/RUSTFS.md'),
    Path('docs/history/completed/RUSTFS-UPLOAD.md'),
    Path('packages/product/rustfs/share/NOTES.md'),
    Path('docs/README.md'),
    Path('docs/manual/README.md'),
]
pat = re.compile(r'\[[^\]]*\]\(([^)\s]+(?:\s[^)]*)?)\)')
for p in paths:
    if not p.exists():
        print('MISSING', p)
        raise SystemExit(1)
    for m in pat.finditer(p.read_text()):
        t = m.group(1).strip().strip('<>').split('#', 1)[0]
        if not t or t.startswith(('http://', 'https://', 'mailto:', '#')):
            continue
        if not (p.parent / t).resolve().exists():
            print('BROKEN', p, t)
            raise SystemExit(1)
print('links ok')
PY

python3 scripts/check-bundles.py
echo "RUSTFS_UPLOAD_HISTORY_OK"
