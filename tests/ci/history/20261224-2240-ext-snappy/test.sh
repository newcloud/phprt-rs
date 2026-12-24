#!/usr/bin/env bash
# kjdev/php-ext-snappy 0.2.3 最小安装矩阵：PHP 7.4～8.6，shared 与 --static 各跑一遍。
# 依赖 packages/dep/snappy 1.3（1.3.1）；--disable-default-component all。
set -u

ROOT="/home/z/testphp/phprtv3"
PH="${PHPRT:-/home/z/.cargo/target/debug/phprt}"
LOG_DIR="${LOG_DIR:-/tmp/opencode/snappy-matrix-logs}"
SMOKE="$ROOT/tests/ci/history/20261224-2240-ext-snappy/smoke.php"
BUILD_ROOT="/home/z/testphp/build"
mkdir -p "$LOG_DIR"
cd "$ROOT" || exit 1
FAILURES=0
PASSES=0

run_case() {
  local series="$1" mode="$2"
  local name="snappy-$series-$mode"
  local log="$LOG_DIR/$name.log"
  echo "== $name $(date -Is)"
  local args=(--root "$ROOT" install "php@$series" --reset --disable-default-component all --component snappy --sapi cli --no-lto --no-refresh --offline --parallel 12)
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

  local smoke="$LOG_DIR/$name-smoke.log"
  if [ "$mode" = static ]; then
    "$tree/bin/php" -n "$SMOKE" >"$smoke" 2>&1 || { echo "FAIL $name smoke"; cat "$smoke"; FAILURES=$((FAILURES+1)); return 1; }
  else
    "$tree/bin/php" "$SMOKE" >"$smoke" 2>&1 || { echo "FAIL $name smoke"; cat "$smoke"; FAILURES=$((FAILURES+1)); return 1; }
  fi
  grep -q 'snappy smoke ok' "$smoke" || { echo "FAIL $name smoke marker"; cat "$smoke"; FAILURES=$((FAILURES+1)); return 1; }
  grep -Eqi 'deprecated|warning|fatal' "$smoke" && { echo "FAIL $name smoke warning"; cat "$smoke"; FAILURES=$((FAILURES+1)); return 1; }

  local ri="$LOG_DIR/$name-ri.log"
  if [ "$mode" = static ]; then
    "$tree/bin/php" -n --ri snappy >"$ri" 2>&1
  else
    "$tree/bin/php" --ri snappy >"$ri" 2>&1
  fi
  grep -q '^Snappy support => enabled$' "$ri" || { echo "FAIL $name ri enabled"; cat "$ri"; FAILURES=$((FAILURES+1)); return 1; }
  grep -q '^Extension Version => 0\.2\.3$' "$ri" || { echo "FAIL $name ri ext version"; cat "$ri"; FAILURES=$((FAILURES+1)); return 1; }
  grep -q '^Snappy Version => 1\.3\.1$' "$ri" || { echo "FAIL $name ri lib version"; cat "$ri"; FAILURES=$((FAILURES+1)); return 1; }

  if [ "$mode" = shared ]; then
    [ -f "$tree/etc/conf.d/20-snappy.ini" ] || { echo "FAIL $name missing ini"; FAILURES=$((FAILURES+1)); return 1; }
    local so
    so="$(find "$tree" -path '*/lib/php/extensions/*/snappy.so' | head -1)"
    [ -n "$so" ] || { echo "FAIL $name missing snappy.so"; FAILURES=$((FAILURES+1)); return 1; }
    ldd "$so" >"$LOG_DIR/$name-ldd.log"
    grep -q 'not found' "$LOG_DIR/$name-ldd.log" && { echo "FAIL $name shared ldd missing"; cat "$LOG_DIR/$name-ldd.log"; FAILURES=$((FAILURES+1)); return 1; }
    local libsnappy
    libsnappy="$(awk '/libsnappy\.so/{print $3; exit}' "$LOG_DIR/$name-ldd.log")"
    [ -n "$libsnappy" ] || { echo "FAIL $name ldd missing libsnappy"; cat "$LOG_DIR/$name-ldd.log"; FAILURES=$((FAILURES+1)); return 1; }
    case "$(readlink -f "$libsnappy")" in
      "$tree"/*) ;;
      *) echo "FAIL $name libsnappy not in tree: $libsnappy -> $(readlink -f "$libsnappy")"; FAILURES=$((FAILURES+1)); return 1 ;;
    esac
    "$tree/bin/php" -m | grep -qx snappy || { echo "FAIL $name php -m"; FAILURES=$((FAILURES+1)); return 1; }
  else
    [ ! -f "$tree/etc/conf.d/20-snappy.ini" ] || { echo "FAIL $name static has ini"; FAILURES=$((FAILURES+1)); return 1; }
    ldd "$tree/bin/php" >"$LOG_DIR/$name-ldd.log"
    grep -q 'not found' "$LOG_DIR/$name-ldd.log" && { echo "FAIL $name static ldd missing"; cat "$LOG_DIR/$name-ldd.log"; FAILURES=$((FAILURES+1)); return 1; }
    grep -q 'libsnappy\.so' "$LOG_DIR/$name-ldd.log" && { echo "FAIL $name static links libsnappy"; cat "$LOG_DIR/$name-ldd.log"; FAILURES=$((FAILURES+1)); return 1; }
    grep -q 'libstdc++\.so' "$LOG_DIR/$name-ldd.log" || { echo "FAIL $name static missing libstdc++"; cat "$LOG_DIR/$name-ldd.log"; FAILURES=$((FAILURES+1)); return 1; }
    "$tree/bin/php" -n -m | grep -qx snappy || { echo "FAIL $name -n -m no snappy"; FAILURES=$((FAILURES+1)); return 1; }
  fi

  python3 - "$ROOT/.phprt/php-$series/state.json" "$mode" <<'PY' || { echo "FAIL $name state"; FAILURES=$((FAILURES+1)); return 1; }
import json,sys
s=json.load(open(sys.argv[1]))
mode=sys.argv[2]
assert list(s["components"]) == ["snappy"], s["components"]
c=s["components"]["snappy"]
assert c["line"] == "0.2", c
assert c["version"] == "0.2.3", c
assert c["features"] == [], c
assert c["mode"] == ("" if mode == "shared" else "static"), c
assert "snappy" in s["deps"], s["deps"]
d=s["deps"]["snappy"]
assert d["package"] == "snappy", d
assert d["line"] == "1.3", d
assert d["version"] == "1.3.1", d
assert d["variants"] == [mode], d
if mode == "static":
    assert s.get("default_static") is True, s.get("default_static")
else:
    assert not s.get("default_static"), s.get("default_static")
PY

  # 上游 PHPT（源码在组件构建源码根 tests/；用 PHP 源码树的 run-tests.php）
  local php_tree tests_dir
  php_tree="$(find "$BUILD_ROOT/build-php@$series/php" -maxdepth 1 -type d -name "php-$series.*" | sort | tail -1)"
  tests_dir="$BUILD_ROOT/build-php@$series/snappy/0.2.3/tests"
  if [ -n "$php_tree" ] && [ -d "$tests_dir" ] && [ -f "$php_tree/run-tests.php" ]; then
    TEST_PHP_EXECUTABLE="$(realpath "$tree/bin/php")" NO_INTERACTION=1 timeout 120 "$tree/bin/php" "$php_tree/run-tests.php" -q --show-diff "$tests_dir" >"$LOG_DIR/$name-phpt.log" 2>&1 || true
    grep -Eq 'Tests failed *: *0' "$LOG_DIR/$name-phpt.log" && grep -Eq 'Tests passed *: *6' "$LOG_DIR/$name-phpt.log" || {
      echo "FAIL $name phpt"; tail -30 "$LOG_DIR/$name-phpt.log"; FAILURES=$((FAILURES+1)); return 1
    }
  else
    echo "FAIL $name phpt paths missing (php_tree=$php_tree tests_dir=$tests_dir)"
    FAILURES=$((FAILURES+1)); return 1
  fi

  if [ "$series" = 8.5 ] || [ "$series" = 8.6 ]; then
    "$PH" --root "$ROOT" audit "php@$series" --json >"$LOG_DIR/$name-audit.json" 2>"$LOG_DIR/$name-audit.err" || true
    python3 - "$LOG_DIR/$name-audit.json" <<'PY' || { echo "FAIL $name audit"; tail -20 "$LOG_DIR/$name-audit.err"; FAILURES=$((FAILURES+1)); return 1; }
import json,sys
d=json.load(open(sys.argv[1]))
c=next((x for x in d["components"] if x["id"]=="component:snappy"), None)
assert c, "component:snappy missing from audit"
states={o["option"]: o["state"] for o in c["options"]}
assert states.get("--enable-snappy") == "configure", states
assert states.get("--with-snappy-includedir") == "configure", states
assert not c.get("stale"), c.get("stale")
assert c.get("features") == [], c.get("features")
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
echo "snappy matrix done: pass=$PASSES fail=$FAILURES $(date -Is)"
[ "$FAILURES" -eq 0 ]
