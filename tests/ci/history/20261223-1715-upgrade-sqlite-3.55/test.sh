#!/usr/bin/env bash
set -euo pipefail
# 2026-12-23 步骤 3：新增 sqlite 3.55 主线，代表系列 PHP 8.6 最小构建
ROOT="$(cd "$(dirname "$0")/../../../.." && pwd)"
DEV_ROOT="${DEV_ROOT:-/tmp/opencode/upgrade-sqlite-8.6}"
SERIES="${SERIES:-8.6}"

cd "$ROOT"

# 新线 entry 的 sha256 留空后通过 --fill-sha256 回填；sqlite.org 直连很慢时加环境代理
cargo run -q -- catalog update --fill-sha256 sqlite

rm -rf "$DEV_ROOT"
mkdir -p "$DEV_ROOT"
cargo run -q -- --root "$DEV_ROOT" --resources "$ROOT" \
  --download-dir /home/z/testphp/downloads --build-dir /home/z/testphp/build \
  --parallel 4 \
  plan "php@$SERIES" --disable-default-component all \
  --component 'sqlite3,pdo_sqlite' --sapi cli
cargo run -q -- --root "$DEV_ROOT" --resources "$ROOT" \
  --download-dir /home/z/testphp/downloads --build-dir /home/z/testphp/build \
  --parallel 4 \
  install "php@$SERIES" --disable-default-component all \
  --component 'sqlite3,pdo_sqlite' --sapi cli --offline --ui plain --no-refresh

ENTRY="$DEV_ROOT/myphp-$SERIES"
"$ENTRY" -v
"$ENTRY" "$ROOT/tests/php-ext/sqlite3.php"
"$ENTRY" "$ROOT/tests/php-ext/pdo_sqlite.php"

python3 - "$DEV_ROOT/.phprt/php-$SERIES/state.json" <<'PY'
import json, sys
s = json.load(open(sys.argv[1]))
assert set(s["components"]) == {"sqlite3", "pdo_sqlite"}, s["components"]
d = s["deps"]["sqlite"]
assert d["line"] == "3.55", d
assert d["version"] == "3.55.0", d
print("state OK:", d["line"], d["version"])
PY
