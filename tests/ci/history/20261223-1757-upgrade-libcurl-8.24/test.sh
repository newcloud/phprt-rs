#!/usr/bin/env bash
set -euo pipefail
# 2026-12-23 步骤 4：新增 libcurl 8.24 主线，代表系列 PHP 8.6 最小构建
ROOT="$(cd "$(dirname "$0")/../../../.." && pwd)"
DEV_ROOT="${DEV_ROOT:-/tmp/opencode/upgrade-libcurl-8.6}"
SERIES="${SERIES:-8.6}"
OPT_DIR="${OPT_DIR:-/tmp/opencode/upgrade-libcurl-8.6/.phprt/opt}"

cd "$ROOT"

# curl.se 直连可能较慢/查询超时；成功时可加环境代理
cargo run -q -- catalog update --fill-sha256 libcurl

rm -rf "$DEV_ROOT"
mkdir -p "$DEV_ROOT"
cargo run -q -- --root "$DEV_ROOT" --resources "$ROOT" \
  --download-dir /home/z/testphp/downloads --build-dir /home/z/testphp/build \
  --opt-dir "$OPT_DIR" --parallel 8 \
  plan "php@$SERIES" --disable-default-component all --component curl --sapi cli
cargo run -q -- --root "$DEV_ROOT" --resources "$ROOT" \
  --download-dir /home/z/testphp/downloads --build-dir /home/z/testphp/build \
  --opt-dir "$OPT_DIR" --parallel 8 \
  install "php@$SERIES" --disable-default-component all --component curl \
  --sapi cli --offline --ui plain --no-refresh

ENTRY="$DEV_ROOT/myphp-$SERIES"
"$ENTRY" -v
"$ENTRY" "$ROOT/tests/php-ext/curl.php"

python3 - "$DEV_ROOT/.phprt/php-$SERIES/state.json" <<'PY'
import json, sys
s = json.load(open(sys.argv[1]))
assert list(s["components"]) == ["curl"], s["components"]
d = s["deps"]["libcurl"]
assert d["line"] == "8.24", d
assert d["version"] == "8.24.0", d
print("state OK:", d["line"], d["version"])
PY
