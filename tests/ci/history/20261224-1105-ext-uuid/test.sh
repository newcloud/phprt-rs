#!/usr/bin/env bash
# uuid 最小安装矩阵：PHP 7.4～8.6 shared + --static（xz 同一套最小组件）。
set -u

REPO="/home/z/testphp/phprtv3"
PH="${PHPRT:-/home/z/.cargo/target/debug/phprt}"
DOWNLOADS="/home/z/testphp/downloads"
BUILD_DIR="/home/z/testphp/build"
OPT_DIR="/tmp/opencode/scope-opt"
ROOT_BASE="/tmp/opencode/uuid-roots"
LOG_DIR="/tmp/opencode/uuid-logs"
mkdir -p "$ROOT_BASE" "$LOG_DIR"
FAILURES=0
PASSES=0

prepare_root() {
  local root="$1"
  rm -rf "$root"
  mkdir -p "$root"
  ln -s "$REPO/packages" "$root/packages"
  ln -s "$REPO/bundles" "$root/bundles"
  cat >"$root/phprt.toml" <<EOF
download_dir = "$DOWNLOADS"
local_build_dir = "$BUILD_DIR"
opt_dir = "$OPT_DIR"
parallel = 12
EOF
}

php_tree() {
  local root="$1" series="$2"
  find "$root/.phprt" -maxdepth 1 -type d -name "php-$series.*" | head -1
}

run_case() {
  local series="$1" mode="$2"
  local name="uuid-$series-$mode"
  local root="$ROOT_BASE/$name"
  local log="$LOG_DIR/$name.log"
  echo "== $name $(date -Is)"
  prepare_root "$root"
  local args=(--root "$root" install "php@$series" --disable-default-component all --component uuid --no-refresh --offline)
  [ "$mode" = static ] && args+=(--static)
  if ! timeout 1500 "$PH" "${args[@]}" >"$log" 2>&1; then
    echo "FAIL $name install (log: $log)"
    tail -50 "$log" | sed 's/^/    /'
    FAILURES=$((FAILURES+1))
    return 1
  fi
  cat >"$LOG_DIR/uuid-smoke.php" <<'PHP'
<?php
if (!extension_loaded('uuid')) { fwrite(STDERR, "uuid missing\n"); exit(1); }
$u = uuid_create();
if (!preg_match('/^[0-9a-f]{8}-[0-9a-f]{4}-[0-9a-f]{4}-[0-9a-f]{4}-[0-9a-f]{12}$/', $u)) {
    fwrite(STDERR, "bad uuid: $u\n"); exit(2);
}
if (!uuid_is_valid($u) || uuid_is_valid('not-a-uuid')) { fwrite(STDERR, "valid failed\n"); exit(3); }
if (uuid_compare($u, $u) !== 0) { fwrite(STDERR, "compare failed\n"); exit(4); }
if (!uuid_is_null('00000000-0000-0000-0000-000000000000') || uuid_is_null($u)) {
    fwrite(STDERR, "null failed\n"); exit(5);
}
if (uuid_type($u) < 0 || uuid_variant($u) < 0 || uuid_variant($u) > 3) {
    fwrite(STDERR, "type/variant failed\n"); exit(6);
}
$bin = uuid_parse($u);
if (!is_string($bin) || strlen($bin) !== 16) { fwrite(STDERR, "parse failed\n"); exit(7); }
if (uuid_unparse($bin) !== $u) { fwrite(STDERR, "unparse failed\n"); exit(8); }
$t = uuid_create(UUID_TYPE_TIME);
if (!is_int(uuid_time($t)) || uuid_time($t) <= 0) { fwrite(STDERR, "time failed\n"); exit(9); }
echo "uuid smoke ok\n";
PHP
  local smoke="$LOG_DIR/$name-smoke.log"
  if [ "$mode" = static ]; then
    "$root/myphp-$series" -n "$LOG_DIR/uuid-smoke.php" >"$smoke" 2>&1 || { echo "FAIL $name smoke"; cat "$smoke"; FAILURES=$((FAILURES+1)); return 1; }
  else
    "$root/myphp-$series" "$LOG_DIR/uuid-smoke.php" >"$smoke" 2>&1 || { echo "FAIL $name smoke"; cat "$smoke"; FAILURES=$((FAILURES+1)); return 1; }
  fi
  grep -q 'uuid smoke ok' "$smoke" || { echo "FAIL $name smoke marker"; cat "$smoke"; FAILURES=$((FAILURES+1)); return 1; }
  local tree; tree="$(php_tree "$root" "$series")"
  [ -n "$tree" ] || { echo "FAIL $name no tree"; FAILURES=$((FAILURES+1)); return 1; }
  if [ "$mode" = shared ]; then
    [ -f "$tree/etc/conf.d/20-uuid.ini" ] || { echo "FAIL $name missing ini"; FAILURES=$((FAILURES+1)); return 1; }
    local so; so="$(find "$tree" -path '*/lib/php/extensions/*/uuid.so' | head -1)"
    [ -n "$so" ] || { echo "FAIL $name missing uuid.so"; FAILURES=$((FAILURES+1)); return 1; }
    ldd "$so" | grep -q 'phprt/libuuid.so' || { echo "FAIL $name ldd uuid.so"; ldd "$so"; FAILURES=$((FAILURES+1)); return 1; }
  else
    [ ! -f "$tree/etc/conf.d/20-uuid.ini" ] || { echo "FAIL $name static has ini"; FAILURES=$((FAILURES+1)); return 1; }
    ldd "$tree/bin/php" | grep -q 'libuuid' && { echo "FAIL $name static ldd has libuuid"; ldd "$tree/bin/php"; FAILURES=$((FAILURES+1)); return 1; }
    "$root/myphp-$series" -n -m | grep -qx uuid || { echo "FAIL $name -n -m no uuid"; FAILURES=$((FAILURES+1)); return 1; }
  fi
  python3 - "$root/.phprt/php-$series/state.json" "$mode" <<'PY' || { echo "FAIL $name state"; FAILURES=$((FAILURES+1)); return 1; }
import json,sys
s=json.load(open(sys.argv[1]))
mode=sys.argv[2]
assert list(s["components"]) == ["uuid"], s["components"]
assert s["components"]["uuid"]["line"] == "1.3", s["components"]
assert s["components"]["uuid"]["version"] == "1.3.0", s["components"]
assert s["deps"]["libuuid"]["package"] == "libuuid", s["deps"]
assert s["deps"]["libuuid"]["line"] == "1.0", s["deps"]
assert s["deps"]["libuuid"]["variants"] == [mode], s["deps"]
if mode == "static":
    assert s.get("default_static") is True, s.get("default_static")
    assert s["components"]["uuid"]["mode"] == "static", s["components"]
PY
  if [ "$series" = 8.5 ] || [ "$series" = 8.6 ]; then
    "$PH" --root "$root" audit "php@$series" --json >"$LOG_DIR/$name-audit.json" 2>"$LOG_DIR/$name-audit.err" || true
    python3 - "$LOG_DIR/$name-audit.json" <<'PY' || { echo "FAIL $name audit"; FAILURES=$((FAILURES+1)); return 1; }
import json,sys
d=json.load(open(sys.argv[1]))
c=next((x for x in d["components"] if x["id"]=="component:uuid"), None)
assert c, "component:uuid missing from audit"
states=[(o["option"], o["state"]) for o in c["options"]]
assert ("--with-uuid", "configure") in states, states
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
echo "uuid matrix done: pass=$PASSES fail=$FAILURES $(date -Is)"
[ "$FAILURES" -eq 0 ]
