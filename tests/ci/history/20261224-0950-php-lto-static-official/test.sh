#!/usr/bin/env bash
set -euo pipefail
ROOT=/tmp/opencode/php-lto-static
REPO=/home/z/testphp/phprtv3
SRC=/home/z/testphp/build/build-php@8.6/php/php-8.6.1
mkdir -p "$ROOT"
cp /tmp/opencode/php-lto-test/phprt.toml "$ROOT/phprt.toml" 2>/dev/null || true
cd "$REPO"
cargo run --quiet -- --root "$ROOT" --parallel 24 install php@8.6 \
  --lto --static --sapi cli --offline
TREE="$ROOT/.phprt/php-8.6.1"
"$TREE/bin/php" -v
ldd "$TREE/bin/php"
! readelf -S "$TREE/bin/php" | grep -q '\.gnu\.lto'
cd "$SRC"
NO_INTERACTION=1 TEST_PHP_EXECUTABLE="$TREE/bin/php" \
  "$TREE/bin/php" -n "$SRC/run-tests.php" -n -q -j24 --offline \
  -p "$TREE/bin/php" "$SRC/sapi/cli/tests"
