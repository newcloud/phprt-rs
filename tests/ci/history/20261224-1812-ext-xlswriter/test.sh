#!/usr/bin/env bash
# PECL xlswriter 3.0 最小安装矩阵：PHP 7.4～8.6，shared 与 --static 各跑一遍。
# 依赖 packages/dep/zlib 1.3（解析到树内 zlib-ng-compat 2.3.3）；--disable-default-component all。
set -u

ROOT="/home/z/testphp/phprtv3"
PH="${PHPRT:-/home/z/.cargo/target/debug/phprt}"
LOG_DIR="${LOG_DIR:-/tmp/opencode/xlswriter-matrix-logs}"
SMOKE="$ROOT/tests/ci/history/20261224-1812-ext-xlswriter/smoke.php"
mkdir -p "$LOG_DIR"
cd "$ROOT" || exit 1
FAILURES=0
PASSES=0

run_case() {
  local series="$1" mode="$2"
  local name="xlswriter-$series-$mode"
  local log="$LOG_DIR/$name.log"
  echo "== $name $(date -Is)"
  local args=(--root "$ROOT" install "php@$series" --reset --disable-default-component all --component xlswriter --sapi cli --no-lto --no-refresh --offline --parallel 12)
  [ "$mode" = static ] && args+=(--static)
  if ! timeout 900 "$PH" "${args[@]}" >"$log" 2>&1; then
    echo "FAIL $name install (log: $log)"
    tail -40 "$log" | sed 's/^/    /'
    FAILURES=$((FAILURES+1))
    return 1
  fi
  local tree
  tree="$(find "$ROOT/.phprt" -maxdepth 1 -type d -name "php-$series.*" ! -name '*-backup-*' | sort | tail -1)"
  [ -n "$tree" ] || { echo "FAIL $name no tree"; FAILURES=$((FAILURES+1)); return 1; }

  local run="$LOG_DIR/$name-smoke"
  mkdir -p "$run"
  local smoke="$LOG_DIR/$name-smoke.log"
  if [ "$mode" = static ]; then
    "$tree/bin/php" -n "$SMOKE" "$run" >"$smoke" 2>&1 || { echo "FAIL $name smoke"; cat "$smoke"; FAILURES=$((FAILURES+1)); return 1; }
  else
    "$tree/bin/php" "$SMOKE" "$run" >"$smoke" 2>&1 || { echo "FAIL $name smoke"; cat "$smoke"; FAILURES=$((FAILURES+1)); return 1; }
  fi
  grep -q 'xlswriter smoke ok' "$smoke" || { echo "FAIL $name smoke marker"; cat "$smoke"; FAILURES=$((FAILURES+1)); return 1; }

  local ri="$LOG_DIR/$name-ri.log"
  if [ "$mode" = static ]; then
    "$tree/bin/php" -n --ri xlswriter >"$ri" 2>&1
  else
    "$tree/bin/php" --ri xlswriter >"$ri" 2>&1
  fi
  grep -q '^Version => 3\.0\.0$' "$ri" || { echo "FAIL $name ri version"; cat "$ri"; FAILURES=$((FAILURES+1)); return 1; }
  grep -q '^bundled libxlsx reader => enabled$' "$ri" || { echo "FAIL $name ri reader"; cat "$ri"; FAILURES=$((FAILURES+1)); return 1; }

  if [ "$mode" = shared ]; then
    [ -f "$tree/etc/conf.d/20-xlswriter.ini" ] || { echo "FAIL $name missing ini"; FAILURES=$((FAILURES+1)); return 1; }
    local so
    so="$(find "$tree" -path '*/lib/php/extensions/*/xlswriter.so' | head -1)"
    [ -n "$so" ] || { echo "FAIL $name missing xlswriter.so"; FAILURES=$((FAILURES+1)); return 1; }
    local ldd_out="$LOG_DIR/$name-ldd.log"
    ldd "$so" >"$ldd_out"
    local libz
    libz="$(awk '/libz\.so/{print $3; exit}' "$ldd_out")"
    [ -n "$libz" ] || { echo "FAIL $name ldd missing libz"; cat "$ldd_out"; FAILURES=$((FAILURES+1)); return 1; }
    case "$(readlink -f "$libz")" in
      "$tree"/*) ;;
      *) echo "FAIL $name libz not in tree: $libz -> $(readlink -f "$libz")"; cat "$ldd_out"; FAILURES=$((FAILURES+1)); return 1 ;;
    esac
    "$tree/bin/php" -m | grep -qx xlswriter || { echo "FAIL $name php -m"; FAILURES=$((FAILURES+1)); return 1; }
  else
    [ ! -f "$tree/etc/conf.d/20-xlswriter.ini" ] || { echo "FAIL $name static has ini"; FAILURES=$((FAILURES+1)); return 1; }
    ldd "$tree/bin/php" >"$LOG_DIR/$name-ldd.log"
    grep -q 'libz\.so' "$LOG_DIR/$name-ldd.log" && { echo "FAIL $name static ldd has libz"; cat "$LOG_DIR/$name-ldd.log"; FAILURES=$((FAILURES+1)); return 1; }
    "$tree/bin/php" -n -m | grep -qx xlswriter || { echo "FAIL $name -n -m no xlswriter"; FAILURES=$((FAILURES+1)); return 1; }
  fi

  python3 - "$ROOT/.phprt/php-$series/state.json" "$mode" <<'PY' || { echo "FAIL $name state"; FAILURES=$((FAILURES+1)); return 1; }
import json,sys
s=json.load(open(sys.argv[1]))
mode=sys.argv[2]
assert list(s["components"]) == ["xlswriter"], s["components"]
c=s["components"]["xlswriter"]
assert c["line"] == "3.0", c
assert c["version"] == "3.0.0", c
assert c["features"] == [], c
assert c["mode"] == ("" if mode == "shared" else "static"), c
assert "zlib" in s["deps"], s["deps"]
d=s["deps"]["zlib"]
assert d["package"] == "zlib-ng-compat", d
assert d["line"] == "2.3", d
assert d["version"] == "2.3.3", d
assert d["variants"] == [mode], d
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
c=next((x for x in d["components"] if x["id"]=="component:xlswriter"), None)
assert c, "component:xlswriter missing from audit"
states={o["option"]: o["state"] for o in c["options"]}
assert states.get("--with-xlswriter") == "configure", states
assert states.get("--with-openssl") == "feature", states
assert states.get("--enable-debug") == "ignored", states
assert not c.get("stale"), c.get("stale")
assert any(f.get("name") == "openssl" for f in c.get("features", [])), c.get("features")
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
echo "xlswriter matrix done: pass=$PASSES fail=$FAILURES $(date -Is)"
[ "$FAILURES" -eq 0 ]
