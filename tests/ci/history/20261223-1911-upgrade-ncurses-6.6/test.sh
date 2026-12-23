#!/usr/bin/env bash
set -euo pipefail
# 2026-12-23 步骤 5：新增 ncurses 6.6 主线，代表系列 PHP 8.6 最小构建
ROOT="$(cd "$(dirname "$0")/../../../.." && pwd)"
DEV_ROOT="${DEV_ROOT:-/tmp/opencode/upgrade-ncurses-8.6}"
SERIES="${SERIES:-8.6}"

cd "$ROOT"

# ftp.gnu.org 直连可能超时；慢时加环境代理
cargo run -q -- catalog update --fill-sha256 ncurses

rm -rf "$DEV_ROOT"
mkdir -p "$DEV_ROOT"
cargo run -q -- --root "$DEV_ROOT" --resources "$ROOT" \
  --download-dir /home/z/testphp/downloads --build-dir /home/z/testphp/build \
  --parallel 4 \
  plan "php@$SERIES" --disable-default-component all --component readline --sapi cli
cargo run -q -- --root "$DEV_ROOT" --resources "$ROOT" \
  --download-dir /home/z/testphp/downloads --build-dir /home/z/testphp/build \
  --parallel 4 \
  install "php@$SERIES" --disable-default-component all --component readline \
  --sapi cli --offline --ui plain --no-refresh

ENTRY="$DEV_ROOT/myphp-$SERIES"
"$ENTRY" -v
"$ENTRY" "$ROOT/tests/php-ext/readline.php"

python3 - "$DEV_ROOT/.phprt/php-$SERIES/state.json" <<'PY'
import json, sys
s = json.load(open(sys.argv[1]))
assert list(s["components"]) == ["readline"], s["components"]
d = s["deps"]["ncurses"]
assert d["line"] == "6.6" and d["version"] == "6.6", d
print("state OK:", d["line"], d["version"])
PY
