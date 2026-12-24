#!/usr/bin/env bash
# PECL decimal 最小安装矩阵：PHP 8.2～8.6，shared 与 --static 各跑一遍。
# 依赖 packages/dep/libmpdec 4.0.1；--disable-default-component all。
set -u

ROOT="/home/z/testphp/phprtv3"
PH="${PHPRT:-/home/z/.cargo/target/debug/phprt}"
LOG_DIR="${LOG_DIR:-/tmp/opencode/decimal-matrix-logs}"
mkdir -p "$LOG_DIR"
cd "$ROOT" || exit 1
FAILURES=0
PASSES=0

cat >"$LOG_DIR/decimal-smoke.php" <<'PHP'
<?php
use Decimal\Decimal;
use Decimal\Rational;
if (!extension_loaded('decimal')) { fwrite(STDERR, "decimal missing\n"); exit(1); }
$sum = Decimal::valueOf('0.1')->add(Decimal::valueOf('0.2'));
if ((string) $sum !== '0.3') { fwrite(STDERR, "sum=" . (string) $sum . "\n"); exit(2); }
if ((string) Decimal::valueOf('1.2300')->trim() !== '1.23') { fwrite(STDERR, "trim failed\n"); exit(3); }
if (!Decimal::valueOf('3')->isInteger() || Decimal::valueOf('3.5')->isInteger()) { fwrite(STDERR, "integer failed\n"); exit(4); }
if (!class_exists('Decimal\\Rational') || !class_exists('Decimal\\Number')) { fwrite(STDERR, "classes missing\n"); exit(5); }
$tenth = Rational::valueOf('0.1');
if ((string) $tenth !== '1/10') { fwrite(STDERR, "rational=" . (string) $tenth . "\n"); exit(6); }
echo "decimal smoke ok\n";
PHP

run_case() {
  local series="$1" mode="$2"
  local name="decimal-$series-$mode"
  local log="$LOG_DIR/$name.log"
  echo "== $name $(date -Is)"
  local args=(--root "$ROOT" install "php@$series" --reset --disable-default-component all --component decimal --sapi cli --no-lto --no-refresh --offline --parallel 12)
  [ "$mode" = static ] && args+=(--static)
  if ! timeout 400 "$PH" "${args[@]}" >"$log" 2>&1; then
    echo "FAIL $name install (log: $log)"
    tail -40 "$log" | sed 's/^/    /'
    FAILURES=$((FAILURES+1))
    return 1
  fi
  local tree
  tree="$(find .phprt -maxdepth 1 -type d -name "php-$series.*" ! -name '*-backup-*' | head -1)"
  [ -n "$tree" ] || { echo "FAIL $name no tree"; FAILURES=$((FAILURES+1)); return 1; }
  local smoke="$LOG_DIR/$name-smoke.log"
  if [ "$mode" = static ]; then
    "$tree/bin/php" -n "$LOG_DIR/decimal-smoke.php" >"$smoke" 2>&1 || { echo "FAIL $name smoke"; cat "$smoke"; FAILURES=$((FAILURES+1)); return 1; }
  else
    "$tree/bin/php" "$LOG_DIR/decimal-smoke.php" >"$smoke" 2>&1 || { echo "FAIL $name smoke"; cat "$smoke"; FAILURES=$((FAILURES+1)); return 1; }
  fi
  grep -q 'decimal smoke ok' "$smoke" || { echo "FAIL $name smoke marker"; cat "$smoke"; FAILURES=$((FAILURES+1)); return 1; }
  if [ "$mode" = shared ]; then
    [ -f "$tree/etc/conf.d/20-decimal.ini" ] || { echo "FAIL $name missing ini"; FAILURES=$((FAILURES+1)); return 1; }
    local so; so="$(find "$tree" -path '*/lib/php/extensions/*/decimal.so' | head -1)"
    [ -n "$so" ] || { echo "FAIL $name missing decimal.so"; FAILURES=$((FAILURES+1)); return 1; }
    ldd "$so" | grep -q 'phprt/libmpdec.so' || { echo "FAIL $name ldd decimal.so"; ldd "$so"; FAILURES=$((FAILURES+1)); return 1; }
  else
    [ ! -f "$tree/etc/conf.d/20-decimal.ini" ] || { echo "FAIL $name static has ini"; FAILURES=$((FAILURES+1)); return 1; }
    ldd "$tree/bin/php" | grep -q 'libmpdec' && { echo "FAIL $name static ldd has libmpdec"; ldd "$tree/bin/php"; FAILURES=$((FAILURES+1)); return 1; }
    "$tree/bin/php" -n -m | grep -qx decimal || { echo "FAIL $name -n -m no decimal"; FAILURES=$((FAILURES+1)); return 1; }
  fi
  python3 - ".phprt/php-$series/state.json" "$mode" <<'PY' || { echo "FAIL $name state"; FAILURES=$((FAILURES+1)); return 1; }
import json,sys
s=json.load(open(sys.argv[1]))
mode=sys.argv[2]
assert list(s["components"]) == ["decimal"], s["components"]
assert s["components"]["decimal"]["line"] == "2.0", s["components"]
assert s["components"]["decimal"]["version"] == "2.0.1", s["components"]
assert s["deps"]["libmpdec"]["package"] == "libmpdec", s["deps"]
assert s["deps"]["libmpdec"]["line"] == "4.0", s["deps"]
assert s["deps"]["libmpdec"]["variants"] == [mode], s["deps"]
if mode == "static":
    assert s.get("default_static") is True, s.get("default_static")
    assert s["components"]["decimal"]["mode"] == "static", s["components"]
PY
  if [ "$series" = 8.5 ] || [ "$series" = 8.6 ]; then
    "$PH" --root "$ROOT" audit "php@$series" --json >"$LOG_DIR/$name-audit.json" 2>"$LOG_DIR/$name-audit.err" || true
    python3 - "$LOG_DIR/$name-audit.json" <<'PY' || { echo "FAIL $name audit"; FAILURES=$((FAILURES+1)); return 1; }
import json,sys
d=json.load(open(sys.argv[1]))
c=next((x for x in d["components"] if x["id"]=="component:decimal"), None)
assert c, "component:decimal missing from audit"
states={o["option"]: o["state"] for o in c["options"]}
assert states.get("--enable-decimal") == "configure", states
assert states.get("--with-libmpdec-path") == "configure", states
assert not c.get("stale"), c.get("stale")
PY
  fi
  echo "PASS $name"
  PASSES=$((PASSES+1))
}

for series in 8.2 8.3 8.4 8.5 8.6; do
  for mode in shared static; do
    run_case "$series" "$mode" || true
  done
done
echo "decimal matrix done: pass=$PASSES fail=$FAILURES $(date -Is)"
[ "$FAILURES" -eq 0 ]
