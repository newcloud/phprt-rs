#!/usr/bin/env bash
# amphp/ext-uv 0.3.1 最小安装矩阵：PHP 8.0～8.6，shared 与 --static 各跑一遍。
# 依赖 packages/dep/libuv 1.53（1.53.0）与组件 sockets；--disable-default-component all。
set -u

ROOT="/home/z/testphp/phprtv3"
PH="${PHPRT:-/home/z/.cargo/target/debug/phprt}"
LOG_DIR="${LOG_DIR:-/tmp/opencode/uv-matrix-logs}"
SMOKE="$ROOT/tests/ci/history/20261225-0850-ext-uv/smoke.php"
BUILD_ROOT="/home/z/testphp/build"
mkdir -p "$LOG_DIR"
cd "$ROOT" || exit 1
FAILURES=0
PASSES=0

run_tty_phpt() {
  local tree="$1" php_tree="$2" tests_dir="$3" out="$4"
  python3 - "$tree" "$php_tree" "$tests_dir" "$out" <<'PY'
import os, pty, sys
T, php_tree, tests_dir, out = sys.argv[1], sys.argv[2], sys.argv[3], sys.argv[4]
pid, fd = pty.fork()
if pid == 0:
    os.environ["TEST_PHP_EXECUTABLE"] = os.path.realpath(f"{T}/bin/php")
    os.environ["NO_INTERACTION"] = "1"
    os.execvp(f"{T}/bin/php", [f"{T}/bin/php", f"{php_tree}/run-tests.php", "--offline", "-q", "--show-diff",
                              f"{tests_dir}/800-uv_tty.phpt"])
buf = bytearray()
while True:
    try:
        data = os.read(fd, 65536)
    except OSError:
        break
    if not data:
        break
    buf += data
_, status = os.waitpid(pid, 0)
open(out, "wb").write(buf)
sys.exit(os.waitstatus_to_exitcode(status))
PY
}

run_case() {
  local series="$1" mode="$2"
  local name="uv-$series-$mode"
  local log="$LOG_DIR/$name.log"
  echo "== $name $(date -Is)"
  local args=(--root "$ROOT" install "php@$series" --reset --disable-default-component all --component uv --sapi cli --no-lto --no-refresh --offline --parallel 12)
  [ "$mode" = static ] && args+=(--static)
  if ! timeout 1200 "$PH" "${args[@]}" >"$log" 2>&1; then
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
  grep -q 'uv smoke ok' "$smoke" || { echo "FAIL $name smoke marker"; cat "$smoke"; FAILURES=$((FAILURES+1)); return 1; }
  grep -Eqi 'deprecated|warning|fatal|notice' "$smoke" && { echo "FAIL $name smoke warning"; cat "$smoke"; FAILURES=$((FAILURES+1)); return 1; }

  local ri="$LOG_DIR/$name-ri.log"
  if [ "$mode" = static ]; then
    "$tree/bin/php" -n --ri uv >"$ri" 2>&1
  else
    "$tree/bin/php" --ri uv >"$ri" 2>&1
  fi
  grep -q '^uv$' "$ri" || { echo "FAIL $name ri name"; cat "$ri"; FAILURES=$((FAILURES+1)); return 1; }
  grep -q '^Version => 0\.3\.1$' "$ri" || { echo "FAIL $name ri ext version"; cat "$ri"; FAILURES=$((FAILURES+1)); return 1; }
  grep -q '^libuv Version => 1\.53$' "$ri" || { echo "FAIL $name ri libuv version"; cat "$ri"; FAILURES=$((FAILURES+1)); return 1; }

  if [ "$mode" = shared ]; then
    [ -f "$tree/etc/conf.d/21-uv.ini" ] || { echo "FAIL $name missing ini"; FAILURES=$((FAILURES+1)); return 1; }
    local so
    so="$(find "$tree" -path '*/lib/php/extensions/*/uv.so' | head -1)"
    [ -n "$so" ] || { echo "FAIL $name missing uv.so"; FAILURES=$((FAILURES+1)); return 1; }
    ldd "$so" >"$LOG_DIR/$name-ldd.log"
    grep -q 'not found' "$LOG_DIR/$name-ldd.log" && { echo "FAIL $name shared ldd missing"; cat "$LOG_DIR/$name-ldd.log"; FAILURES=$((FAILURES+1)); return 1; }
    local libuv
    libuv="$(awk '/libuv\.so/{print $3; exit}' "$LOG_DIR/$name-ldd.log")"
    [ -n "$libuv" ] || { echo "FAIL $name ldd missing libuv"; cat "$LOG_DIR/$name-ldd.log"; FAILURES=$((FAILURES+1)); return 1; }
    case "$(readlink -f "$libuv")" in
      "$tree"/*) ;;
      *) echo "FAIL $name libuv not in tree: $libuv -> $(readlink -f "$libuv")"; FAILURES=$((FAILURES+1)); return 1 ;;
    esac
    "$tree/bin/php" -m | grep -qx uv || { echo "FAIL $name php -m uv"; FAILURES=$((FAILURES+1)); return 1; }
    "$tree/bin/php" -m | grep -qx sockets || { echo "FAIL $name php -m sockets"; FAILURES=$((FAILURES+1)); return 1; }
  else
    [ ! -f "$tree/etc/conf.d/21-uv.ini" ] || { echo "FAIL $name static has ini"; FAILURES=$((FAILURES+1)); return 1; }
    ldd "$tree/bin/php" >"$LOG_DIR/$name-ldd.log"
    grep -q 'not found' "$LOG_DIR/$name-ldd.log" && { echo "FAIL $name static ldd missing"; cat "$LOG_DIR/$name-ldd.log"; FAILURES=$((FAILURES+1)); return 1; }
    grep -q 'libuv\.so' "$LOG_DIR/$name-ldd.log" && { echo "FAIL $name static links libuv"; cat "$LOG_DIR/$name-ldd.log"; FAILURES=$((FAILURES+1)); return 1; }
    "$tree/bin/php" -n -m | grep -qx uv || { echo "FAIL $name -n -m no uv"; FAILURES=$((FAILURES+1)); return 1; }
    "$tree/bin/php" -n -m | grep -qx sockets || { echo "FAIL $name -n -m no sockets"; FAILURES=$((FAILURES+1)); return 1; }
  fi

  python3 - "$ROOT/.phprt/php-$series/state.json" "$mode" <<'PY' || { echo "FAIL $name state"; FAILURES=$((FAILURES+1)); return 1; }
import json,sys
s=json.load(open(sys.argv[1]))
mode=sys.argv[2]
assert list(s["components"]) == ["uv"], s["components"]
c=s["components"]["uv"]
assert c["line"] == "0.3", c
assert c["version"] == "0.3.1", c
assert c["features"] == [], c
assert c["mode"] == ("" if mode == "shared" else "static"), c
assert "libuv" in s["deps"], s["deps"]
d=s["deps"]["libuv"]
assert d["package"] == "libuv", d
assert d["line"] == "1.53", d
assert d["version"] == "1.53.0", d
assert d["variants"] == [mode], d
if mode == "static":
    assert s.get("default_static") is True, s.get("default_static")
else:
    assert not s.get("default_static"), s.get("default_static")
PY

  # 上游 PHPT（源码在组件构建源码根 tests/；用 PHP 源码树的 run-tests.php）
  local php_tree tests_dir
  php_tree="$(find "$BUILD_ROOT/build-php@$series/php" -maxdepth 1 -type d -name "php-$series.*" | sort | tail -1)"
  tests_dir="$BUILD_ROOT/build-php@$series/uv/v0.3.1/tests"
  if [ -n "$php_tree" ] && [ -d "$tests_dir" ] && [ -f "$php_tree/run-tests.php" ]; then
    TEST_PHP_EXECUTABLE="$(realpath "$tree/bin/php")" NO_INTERACTION=1 timeout 180 "$tree/bin/php" "$php_tree/run-tests.php" --offline -q --show-diff "$tests_dir" >"$LOG_DIR/$name-phpt.log" 2>&1 || true
    grep -Eq 'Tests failed *: *1 ' "$LOG_DIR/$name-phpt.log" && grep -Eq 'Tests passed *: *54 ' "$LOG_DIR/$name-phpt.log" && grep -Eq 'Tests skipped *: *2 ' "$LOG_DIR/$name-phpt.log" && grep -aq 'FAIL.*800-uv_tty\.phpt' "$LOG_DIR/$name-phpt.log" || {
      echo "FAIL $name phpt summary"; tail -30 "$LOG_DIR/$name-phpt.log" | sed 's/\x1b\[[0-9;]*m//g'; FAILURES=$((FAILURES+1)); return 1
    }
    # 800-uv_tty 需要终端；无 tty 的正常运行记为环境失败，在 pty 下单独复核通过。
    if run_tty_phpt "$tree" "$php_tree" "$tests_dir" "$LOG_DIR/$name-uv_tty.log"; then
      grep -Eq 'Tests passed *: *1 ' "$LOG_DIR/$name-uv_tty.log" && grep -Eq 'Tests failed *: *0 ' "$LOG_DIR/$name-uv_tty.log" || {
        echo "FAIL $name uv_tty pty summary"; tail -20 "$LOG_DIR/$name-uv_tty.log" | sed 's/\x1b\[[0-9;]*m//g'; FAILURES=$((FAILURES+1)); return 1
      }
    else
      echo "FAIL $name uv_tty pty run"; tail -20 "$LOG_DIR/$name-uv_tty.log" | sed 's/\x1b\[[0-9;]*m//g'; FAILURES=$((FAILURES+1)); return 1
    fi
  else
    echo "FAIL $name phpt paths missing (php_tree=$php_tree tests_dir=$tests_dir)"
    FAILURES=$((FAILURES+1)); return 1
  fi

  if [ "$series" = 8.5 ] || [ "$series" = 8.6 ]; then
    "$PH" --root "$ROOT" audit "php@$series" --json >"$LOG_DIR/$name-audit.json" 2>"$LOG_DIR/$name-audit.err" || true
    python3 - "$LOG_DIR/$name-audit.json" <<'PY' || { echo "FAIL $name audit"; tail -20 "$LOG_DIR/$name-audit.err"; FAILURES=$((FAILURES+1)); return 1; }
import json,sys
d=json.load(open(sys.argv[1]))
c=next((x for x in d["components"] if x["id"]=="component:uv"), None)
assert c, "component:uv missing from audit"
states={o["option"]: o["state"] for o in c["options"]}
assert states.get("--with-uv") == "configure", states
assert states.get("--enable-debug") == "ignored", states
assert states.get("--enable-uv-debug") == "ignored", states
assert states.get("--enable-dtrace") == "ignored", states
assert not c.get("stale"), c.get("stale")
assert c.get("features") == [], c.get("features")
PY
  fi

  echo "PASS $name"
  PASSES=$((PASSES+1))
}

for series in 8.0 8.1 8.2 8.3 8.4 8.5 8.6; do
  for mode in shared static; do
    run_case "$series" "$mode" || true
  done
done
echo "uv matrix done: pass=$PASSES fail=$FAILURES $(date -Is)"
[ "$FAILURES" -eq 0 ]
