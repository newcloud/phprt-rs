#!/usr/bin/env bash
# 可选 openssl feature 与 PHP openssl 扩展共存检查（PHP 8.5）。
set -u
ROOT="/home/z/testphp/phprtv3"
PH="${PHPRT:-/home/z/.cargo/target/debug/phprt}"
LOG_DIR="${LOG_DIR:-/tmp/opencode/xlswriter-openssl-logs}"
SMOKE="$ROOT/tests/ci/history/20261224-1812-ext-xlswriter/smoke.php"
mkdir -p "$LOG_DIR"
cd "$ROOT" || exit 1
FAILURES=0

run_case() {
  local name="$1" mode="$2" component="$3" extra="$4"
  local log="$LOG_DIR/$name.log"
  echo "== $name $(date -Is)"
  local args=(--root "$ROOT" install php@8.5 --reset --disable-default-component all --component "$component" --sapi cli --no-lto --no-refresh --offline --parallel 12)
  [ "$extra" = openssl-ext ] && args+=(--component openssl)
  [ "$mode" = static ] && args+=(--static)
  if ! timeout 900 "$PH" "${args[@]}" >"$log" 2>&1; then
    echo "FAIL $name install"; tail -40 "$log" | sed 's/^/    /'; FAILURES=$((FAILURES+1)); return 1
  fi
  local tree
  tree="$(find "$ROOT/.phprt" -maxdepth 1 -type d -name 'php-8.5.*' ! -name '*-backup-*' | sort | tail -1)"
  local run="$LOG_DIR/$name-smoke"; mkdir -p "$run"
  if [ "$mode" = static ]; then
    "$tree/bin/php" -n "$SMOKE" "$run" >"$LOG_DIR/$name-smoke.log" 2>&1 || { echo "FAIL $name smoke"; cat "$LOG_DIR/$name-smoke.log"; FAILURES=$((FAILURES+1)); return 1; }
    ldd "$tree/bin/php" >"$LOG_DIR/$name-ldd.log"
    grep -Eq 'libz\.so|libcrypto\.so' "$LOG_DIR/$name-ldd.log" && { echo "FAIL $name static ldd dynamic"; cat "$LOG_DIR/$name-ldd.log"; FAILURES=$((FAILURES+1)); return 1; }
  else
    "$tree/bin/php" "$SMOKE" "$run" >"$LOG_DIR/$name-smoke.log" 2>&1 || { echo "FAIL $name smoke"; cat "$LOG_DIR/$name-smoke.log"; FAILURES=$((FAILURES+1)); return 1; }
    local so; so="$(find "$tree" -path '*/lib/php/extensions/*/xlswriter.so' | head -1)"
    ldd "$so" >"$LOG_DIR/$name-ldd.log"
    awk '/libz\.so|libcrypto\.so|libssl\.so/{print}' "$LOG_DIR/$name-ldd.log"
    grep -q 'libcrypto\.so' "$LOG_DIR/$name-ldd.log" || { echo "FAIL $name shared missing libcrypto"; cat "$LOG_DIR/$name-ldd.log"; FAILURES=$((FAILURES+1)); return 1; }
    while read -r lib; do
      [ -n "$lib" ] || continue
      case "$(readlink -f "$lib")" in
        "$tree"/*) ;;
        *) echo "FAIL $name dep not in tree: $lib"; FAILURES=$((FAILURES+1)); return 1 ;;
      esac
    done < <(awk '/libz\.so|libcrypto\.so|libssl\.so/{print $3}' "$LOG_DIR/$name-ldd.log")
  fi
  python3 - "$ROOT/.phprt/php-8.5/state.json" "$mode" "$extra" <<'PY' || { echo "FAIL $name state"; FAILURES=$((FAILURES+1)); return 1; }
import json,sys
s=json.load(open(sys.argv[1])); mode=sys.argv[2]; extra=sys.argv[3]
c=s["components"]["xlswriter"]
assert c["version"]=="3.0.0", c
assert c["mode"]==("" if mode=="shared" else "static"), c
if extra=="openssl-feature":
    assert c["features"]==["openssl"], c
    assert "openssl" in s["deps"], s["deps"]
else:
    assert c["features"]==[], c
    assert "openssl" in s["components"], s["components"]
    assert s["components"]["openssl"]["mode"]=="static", s["components"]
PY
  echo "PASS $name"
}

run_case 85-shared-openssl-feature shared 'xlswriter=feature:[openssl]' openssl-feature || true
run_case 85-static-openssl-feature static 'xlswriter=feature:[openssl]' openssl-feature || true
run_case 85-static-openssl-ext static xlswriter openssl-ext || true
echo "openssl feature tests fail=$FAILURES"
[ "$FAILURES" -eq 0 ]
