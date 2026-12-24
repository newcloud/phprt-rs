#!/usr/bin/env bash
# PECL simdjson 4.0 最小安装矩阵：PHP 7.4～8.6，shared 与 --static 各跑一遍。
# 无外部库；--disable-default-component all --component simdjson。
set -u

ROOT="/home/z/testphp/phprtv3"
PH="${PHPRT:-/home/z/.cargo/target/debug/phprt}"
LOG_DIR="${LOG_DIR:-/tmp/opencode/simdjson-matrix-logs}"
SMOKE="$ROOT/tests/ci/history/20261224-1914-ext-simdjson/smoke.php"
mkdir -p "$LOG_DIR"
cd "$ROOT" || exit 1
FAILURES=0
PASSES=0

run_case() {
  local series="$1" mode="$2"
  local name="simdjson-$series-$mode"
  local log="$LOG_DIR/$name.log"
  echo "== $name $(date -Is)"
  local args=(--root "$ROOT" install "php@$series" --reset --disable-default-component all --component simdjson --sapi cli --no-lto --no-refresh --offline --parallel 12)
  [ "$mode" = static ] && args+=(--static)
  if ! timeout 900 "$PH" "${args[@]}" >"$log" 2>&1; then
    echo "FAIL $name install (log: $log)"
    tail -50 "$log" | sed 's/^/    /'
    FAILURES=$((FAILURES+1))
    return 1
  fi
  local tree
  tree="$(find "$ROOT/.phprt" -maxdepth 1 -type d -name "php-$series.*" ! -name '*-backup-*' | sort | tail -1)"
  [ -n "$tree" ] || { echo "FAIL $name no tree"; FAILURES=$((FAILURES+1)); return 1; }

  local run="$LOG_DIR/$name-run"
  mkdir -p "$run"
  local smoke="$LOG_DIR/$name-smoke.log"
  if [ "$mode" = static ]; then
    "$tree/bin/php" -n "$SMOKE" >"$smoke" 2>&1 || { echo "FAIL $name smoke"; cat "$smoke"; FAILURES=$((FAILURES+1)); return 1; }
  else
    "$tree/bin/php" "$SMOKE" >"$smoke" 2>&1 || { echo "FAIL $name smoke"; cat "$smoke"; FAILURES=$((FAILURES+1)); return 1; }
  fi
  grep -q 'simdjson smoke ok' "$smoke" || { echo "FAIL $name smoke marker"; cat "$smoke"; FAILURES=$((FAILURES+1)); return 1; }
  grep -qi 'deprecated\|warning' "$smoke" && { echo "FAIL $name smoke warning"; cat "$smoke"; FAILURES=$((FAILURES+1)); return 1; }

  local ri="$LOG_DIR/$name-ri.log"
  if [ "$mode" = static ]; then
    "$tree/bin/php" -n --ri simdjson >"$ri" 2>&1
  else
    "$tree/bin/php" --ri simdjson >"$ri" 2>&1
  fi
  grep -q '^simdjson support => enabled$' "$ri" || { echo "FAIL $name ri support"; cat "$ri"; FAILURES=$((FAILURES+1)); return 1; }
  grep -q '^Version => 4\.0\.0$' "$ri" || { echo "FAIL $name ri version"; cat "$ri"; FAILURES=$((FAILURES+1)); return 1; }

  if [ "$mode" = shared ]; then
    [ -f "$tree/etc/conf.d/20-simdjson.ini" ] || { echo "FAIL $name missing ini"; FAILURES=$((FAILURES+1)); return 1; }
    local so
    so="$(find "$tree" -path '*/lib/php/extensions/*/simdjson.so' | head -1)"
    [ -n "$so" ] || { echo "FAIL $name missing simdjson.so"; FAILURES=$((FAILURES+1)); return 1; }
    ldd "$so" >"$LOG_DIR/$name-ldd.log"
    grep -q 'not found' "$LOG_DIR/$name-ldd.log" && { echo "FAIL $name shared ldd missing"; cat "$LOG_DIR/$name-ldd.log"; FAILURES=$((FAILURES+1)); return 1; }
    "$tree/bin/php" -m | grep -qx simdjson || { echo "FAIL $name php -m"; FAILURES=$((FAILURES+1)); return 1; }
  else
    [ ! -f "$tree/etc/conf.d/20-simdjson.ini" ] || { echo "FAIL $name static has ini"; FAILURES=$((FAILURES+1)); return 1; }
    ldd "$tree/bin/php" >"$LOG_DIR/$name-ldd.log"
    grep -q 'not found' "$LOG_DIR/$name-ldd.log" && { echo "FAIL $name static ldd missing"; cat "$LOG_DIR/$name-ldd.log"; FAILURES=$((FAILURES+1)); return 1; }
    "$tree/bin/php" -n -m | grep -qx simdjson || { echo "FAIL $name -n -m no simdjson"; FAILURES=$((FAILURES+1)); return 1; }
  fi

  python3 - "$ROOT/.phprt/php-$series/state.json" "$mode" <<'PY' || { echo "FAIL $name state"; FAILURES=$((FAILURES+1)); return 1; }
import json,sys
s=json.load(open(sys.argv[1]))
mode=sys.argv[2]
assert list(s["components"]) == ["simdjson"], s["components"]
c=s["components"]["simdjson"]
assert c["line"] == "4.0", c
assert c["version"] == "4.0.0", c
assert c["features"] == [], c
assert c["mode"] == ("" if mode == "shared" else "static"), c
if mode == "static":
    assert s.get("default_static") is True, s.get("default_static")
else:
    assert not s.get("default_static"), s.get("default_static")
PY

  if [ "$series" = 8.5 ] || [ "$series" = 8.6 ]; then
    "$PH" --root "$ROOT" audit "php@$series" --json >"$LOG_DIR/$name-audit.json" 2>"$LOG_DIR/$name-audit.err" || true
    python3 - "$LOG_DIR/$name-audit.json" <<'PY' || { echo "FAIL $name audit"; tail -20 "$LOG_DIR/$name-audit.err"; FAILURES=$((FAILURES+1)); return 1; }
import json,sys
d=json.load(open(sys.argv[1]))
c=next((x for x in d["components"] if x["id"]=="component:simdjson"), None)
assert c, "component:simdjson missing from audit"
states={o["option"]: o["state"] for o in c["options"]}
assert states.get("--enable-simdjson") == "configure", states
assert not c.get("stale"), c.get("stale")
PY
  fi

  echo "PASS $name"
  PASSES=$((PASSES+1))
}

for series in 7.4 8.0 8.1 8.2 8.3 8.4 8.5 8.6; do
  for mode in shared static; do
    run_case "$series" "$mode" || true
  done
done
echo "simdjson matrix done: pass=$PASSES fail=$FAILURES $(date -Is)"
[ "$FAILURES" -eq 0 ]
