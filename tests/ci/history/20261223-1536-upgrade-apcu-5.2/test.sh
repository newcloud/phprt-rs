#!/usr/bin/env bash
set -euo pipefail
# 2026-12-23 步骤 1：新增 apcu 5.2 主线，先在 PHP 8.6 做单组件最小构建
ROOT="$(cd "$(dirname "$0")/../../../.." && pwd)"
DEV_ROOT="${DEV_ROOT:-/tmp/opencode/upgrade-apcu-8.6}"
SERIES="${SERIES:-8.6}"

cd "$ROOT"

# 新线 entry 的 sha256 留空时回填（PECL 直连本次可用；直连慢时加环境代理）
# 已执行过则无副作用
cargo run -q -- catalog update --fill-sha256 apcu

rm -rf "$DEV_ROOT"
mkdir -p "$DEV_ROOT"

cargo run -q -- --root "$DEV_ROOT" --resources "$ROOT" \
  --download-dir /home/z/testphp/downloads --build-dir /home/z/testphp/build \
  plan "php@$SERIES" --disable-default-component all --component apcu --sapi cli

cargo run -q -- --root "$DEV_ROOT" --resources "$ROOT" \
  --download-dir /home/z/testphp/downloads --build-dir /home/z/testphp/build \
  --parallel 4 \
  install "php@$SERIES" --disable-default-component all --component apcu \
  --sapi cli --offline --ui plain --no-refresh

ENTRY="$DEV_ROOT/myphp-$SERIES"
"$ENTRY" -v
"$ENTRY" /home/z/testphp/phprtv3/tests/php-ext/apcu.php

python3 - "$DEV_ROOT/.phprt/php-$SERIES/state.json" <<'PY'
import json, sys
s = json.load(open(sys.argv[1]))
apcu = s["components"]["apcu"]
assert list(s["components"]) == ["apcu"], s["components"]
assert apcu["line"] == "5.2", apcu
assert apcu["version"] == "5.2.0", apcu
assert apcu["installed"] is True, apcu
print("state OK:", apcu["line"], apcu["version"])
PY
