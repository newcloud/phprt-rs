#!/usr/bin/env bash
set -euo pipefail
# 2026-12-23 步骤 2：新增 redis 6.4 主线，代表系列 PHP 8.6 最小构建
ROOT="$(cd "$(dirname "$0")/../../../.." && pwd)"
DEV_ROOT="${DEV_ROOT:-/tmp/opencode/upgrade-redis-8.6}"
SERIES="${SERIES:-8.6}"

cd "$ROOT"

# PECL 直连可用；新线 entry 的 sha256 留空后通过 --fill-sha256 回填
cargo run -q -- catalog update --fill-sha256 redis

rm -rf "$DEV_ROOT"
mkdir -p "$DEV_ROOT"
cargo run -q -- --root "$DEV_ROOT" --resources "$ROOT" \
  --download-dir /home/z/testphp/downloads --build-dir /home/z/testphp/build \
  --parallel 4 \
  plan "php@$SERIES" --disable-default-component all --component redis --sapi cli
cargo run -q -- --root "$DEV_ROOT" --resources "$ROOT" \
  --download-dir /home/z/testphp/downloads --build-dir /home/z/testphp/build \
  --parallel 4 \
  install "php@$SERIES" --disable-default-component all --component redis \
  --sapi cli --offline --ui plain --no-refresh

ENTRY="$DEV_ROOT/myphp-$SERIES"
"$ENTRY" -v
"$ENTRY" "$ROOT/tests/php-ext/redis.php"

python3 - "$DEV_ROOT/.phprt/php-$SERIES/state.json" <<'PY'
import json, sys
s = json.load(open(sys.argv[1]))
r = s["components"]["redis"]
assert list(s["components"]) == ["redis"], s["components"]
assert r["line"] == "6.4", r
assert r["version"] == "6.4.0", r
assert r["installed"] is True, r
print("state OK:", r["line"], r["version"])
PY
