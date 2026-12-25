#!/usr/bin/env bash
# C2 完整矩阵：xz 7.4～8.6 shared/static；fastchart 8.1～8.6 shared/static
# 及 PNG/JPEG/WebP feature（shared 全系列 + static 8.5/8.6）；mysqlnd_ed25519 +
# mysqlnd_parsec 8.2～8.6 shared（同根同时验证两插件）+ 8.6 --static 意图。
set -u

HERE="$(cd "$(dirname "${BASH_SOURCE[0]}")" && pwd)"
REPO="/home/z/testphp/phprtv3"
PH="${PHPRT:-/home/z/.cargo/target/debug/phprt}"
DOWNLOADS="${DOWNLOADS:-/home/z/testphp/downloads}"
BUILD_DIR="${BUILD_DIR:-/home/z/testphp/build}"
OPT_DIR="${OPT_DIR:-/tmp/opencode/scope-opt}"
ROOT_BASE="${ROOT_BASE:-/home/z/testphp/c2-matrix-roots}"
LOG_DIR="${LOG_DIR:-/home/z/testphp/c2-matrix-logs}"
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

run_one() {
  local name="$1"; shift
  local log="$LOG_DIR/$name.log"
  echo "== $name"
  if "$@" >"$log" 2>&1; then
    echo "PASS $name"
    PASSES=$((PASSES + 1))
    return 0
  else
    echo "FAIL $name (log: $log)"
    tail -40 "$log" | sed 's/^/    /'
    FAILURES=$((FAILURES + 1))
    return 1
  fi
}

php_tree() {
  local root="$1" series="$2"
  find "$root/.phprt" -maxdepth 1 -type d -name "php-$series.*" | head -1
}

audit_check() {
  local root="$1" series="$2"; shift 2
  "$PH" --root "$root" audit "php@$series" --json >"$LOG_DIR/_audit_${series}.json" 2>"$LOG_DIR/_audit_${series}.err" || return 1
  python3 - "$LOG_DIR/_audit_${series}.json" "$@" <<'PY'
import json,sys
report=json.load(open(sys.argv[1]))
want=set(sys.argv[2:])
rows={c["id"]: c for c in report["components"]}
for cid in sorted(want):
    c=rows.get(cid)
    assert c is not None, f"missing audit component {cid}"
    missing=[o for o in c["options"] if o["disposal"]=="Missing"] if "disposal" in (c["options"][0] if c["options"] else {}) else [o for o in c["options"] if o.get("state")=="missing"]
    assert not missing, (cid, missing)
    assert not c.get("stale"), (cid, c.get("stale"))
PY
}

build_xz() {
  local series="$1" mode="$2" root="$ROOT_BASE/xz-$series-$mode"
  prepare_root "$root"
  local args=(--root "$root" install "php@$series" --disable-default-component all --component xz --no-refresh --offline)
  [ "$mode" = static ] && args+=(--static)
  "$PH" "${args[@]}" || return 1
  local smoke="$LOG_DIR/smoke-xz.php"
  cat >"$smoke" <<'PHP'
<?php
if (!extension_loaded('xz')) { fwrite(STDERR, "xz missing\n"); exit(1); }
$s = str_repeat('xz matrix ', 1000);
$c = xzencode($s, 6);
if (xzdecode($c) !== $s) { fwrite(STDERR, "xz roundtrip failed\n"); exit(2); }
echo "xz smoke ok\n";
PHP
  "$root/myphp-$series" "$smoke" >"$LOG_DIR/xz-$series-$mode-smoke.log" 2>&1 || { cat "$LOG_DIR/xz-$series-$mode-smoke.log" >&2; return 1; }
  grep -q 'xz smoke ok' "$LOG_DIR/xz-$series-$mode-smoke.log"
  local tree; tree="$(php_tree "$root" "$series")"
  if [ "$mode" = shared ]; then
    [ -f "$tree/etc/conf.d/20-xz.ini" ] || return 1
    local so; so="$(find "$tree" -path '*/lib/php/extensions/*/xz.so' | head -1)"
    [ -n "$so" ] || return 1
    ldd "$so" | grep -q 'phprt/liblzma.so' || { ldd "$so" >&2; return 1; }
  else
    [ ! -f "$tree/etc/conf.d/20-xz.ini" ] || return 1
    if ldd "$tree/bin/php" 2>/dev/null | grep -q 'liblzma'; then ldd "$tree/bin/php" >&2; return 1; fi
  fi
  python3 - "$root/.phprt/php-$series/state.json" <<'PY'
import json,sys
s=json.load(open(sys.argv[1]))
assert list(s["components"]) == ["xz"], s["components"]
assert s["deps"]["xz"]["package"] == "xz", s["deps"]
assert s["deps"]["xz"]["line"] == "5.8", s["deps"]
PY
  audit_check "$root" "$series" component:xz
}

build_fastchart() {
  local series="$1" mode="$2" features="$3" root="$ROOT_BASE/fastchart-$series-$mode-f$features"
  prepare_root "$root"
  local comp="fastchart"
  [ "$features" = 1 ] && comp='fastchart=feature:[png,jpeg,webp]'
  local args=(--root "$root" install "php@$series" --disable-default-component all --component "$comp" --no-refresh --offline)
  [ "$mode" = static ] && args+=(--static)
  "$PH" "${args[@]}" || return 1
  local smoke="$LOG_DIR/smoke-fastchart.php"
  cat >"$smoke" <<'PHP'
<?php
if (!extension_loaded('fastchart')) { fwrite(STDERR, "fastchart missing\n"); exit(1); }
$c = (new FastChart\LineChart(320, 180))
    ->setTitle('matrix')
    ->setSeries([['data' => [1, 2, 3, 4]]])
    ->setCategoryLabels(['a', 'b', 'c', 'd']);
$svg = $c->renderSvg();
if (!is_string($svg) || !str_contains($svg, '<svg')) { fwrite(STDERR, "svg failed\n"); exit(2); }
echo "fastchart smoke ok\n";
PHP
  "$root/myphp-$series" "$smoke" >"$LOG_DIR/fastchart-$series-$mode-f$features-smoke.log" 2>&1 || { cat "$LOG_DIR/fastchart-$series-$mode-f$features-smoke.log" >&2; return 1; }
  grep -q 'fastchart smoke ok' "$LOG_DIR/fastchart-$series-$mode-f$features-smoke.log"
  local ri="$LOG_DIR/fastchart-$series-$mode-f$features.ri"
  "$root/myphp-$series" --ri fastchart >"$ri" 2>&1 || return 1
  grep -q 'fastchart support => enabled' "$ri"
  if [ "$features" = 0 ]; then
    grep -q 'libpng => (not compiled in)' "$ri" || return 1
    grep -q 'libjpeg => (not compiled in)' "$ri" || return 1
    grep -q 'libwebp => (not compiled in)' "$ri" || return 1
  else
    grep -Eq 'libpng => [0-9]' "$ri" || return 1
    grep -Eq 'libjpeg => [0-9]' "$ri" || return 1
    grep -Eq 'libwebp => [0-9]' "$ri" || return 1
  fi
  local tree; tree="$(php_tree "$root" "$series")"
  if [ "$mode" = shared ]; then
    local so; so="$(find "$tree" -path '*/lib/php/extensions/*/fastchart.so' | head -1)"
    [ -n "$so" ] || return 1
    ldd "$so" | grep -q 'phprt/libfreetype.so' || { ldd "$so" >&2; return 1; }
    if [ "$features" = 1 ]; then
      ldd "$so" | grep -q 'phprt/libjpeg.so' || { ldd "$so" >&2; return 1; }
      ldd "$so" | grep -q 'phprt/libwebp.so' || { ldd "$so" >&2; return 1; }
    fi
  else
    if ldd "$tree/bin/php" 2>/dev/null | grep -Eq 'libfreetype|libpng|libjpeg|libwebp'; then ldd "$tree/bin/php" >&2; return 1; fi
  fi
  python3 - "$root/.phprt/php-$series/state.json" <<'PY'
import json,sys
s=json.load(open(sys.argv[1]))
assert list(s["components"]) == ["fastchart"], s["components"]
assert "freetype" in s["deps"], s["deps"]
PY
  audit_check "$root" "$series" component:fastchart
}

build_mysqlnd() {
  local series="$1" mode="$2" root="$ROOT_BASE/mysqlnd-$series-$mode"
  prepare_root "$root"
  local args=(--root "$root" install "php@$series" --disable-default-component all --component mysqlnd_ed25519 --component mysqlnd_parsec --no-refresh --offline)
  [ "$mode" = static ] && args+=(--static)
  "$PH" "${args[@]}" || return 1
  local smoke="$LOG_DIR/smoke-mysqlnd.php"
  cat >"$smoke" <<'PHP'
<?php
foreach (['mysqli', 'mysqlnd', 'mysqlnd_ed25519', 'mysqlnd_parsec'] as $e) {
    if (!extension_loaded($e)) { fwrite(STDERR, "missing $e\n"); exit(1); }
}
echo "mysqlnd smoke ok\n";
PHP
  "$root/myphp-$series" "$smoke" >"$LOG_DIR/mysqlnd-$series-$mode-smoke.log" 2>&1 || { cat "$LOG_DIR/mysqlnd-$series-$mode-smoke.log" >&2; return 1; }
  grep -q 'mysqlnd smoke ok' "$LOG_DIR/mysqlnd-$series-$mode-smoke.log"
  local tree; tree="$(php_tree "$root" "$series")"
  local so_ed so_par
  so_ed="$(find "$tree" -path '*/lib/php/extensions/*/mysqlnd_ed25519.so' | head -1)"
  so_par="$(find "$tree" -path '*/lib/php/extensions/*/mysqlnd_parsec.so' | head -1)"
  [ -n "$so_ed" ] && [ -n "$so_par" ] || return 1
  ldd "$so_ed" | grep -q 'phprt/libsodium.so' || { ldd "$so_ed" >&2; return 1; }
  ldd "$so_par" | grep -q 'phprt/libsodium.so' || { ldd "$so_par" >&2; return 1; }
  ldd "$so_par" | grep -Eq 'phprt/lib(ssl|crypto)\.so' || { ldd "$so_par" >&2; return 1; }
  "$root/myphp-$series" --ri mysqlnd_ed25519 >"$LOG_DIR/mysqlnd-$series-$mode-ed.ri" 2>&1 || return 1
  "$root/myphp-$series" --ri mysqlnd_parsec >"$LOG_DIR/mysqlnd-$series-$mode-par.ri" 2>&1 || return 1
  grep -q '^mysqlnd_ed25519$' "$LOG_DIR/mysqlnd-$series-$mode-ed.ri" || return 1
  grep -q '^mysqlnd_parsec$' "$LOG_DIR/mysqlnd-$series-$mode-par.ri" || return 1
  if [ "$mode" = shared ]; then
    [ -f "$tree/etc/conf.d/20-mysqlnd_ed25519.ini" ] || return 1
    [ -f "$tree/etc/conf.d/20-mysqlnd_parsec.ini" ] || return 1
  fi
  python3 - "$root/.phprt/php-$series/state.json" <<'PY'
import json,sys
s=json.load(open(sys.argv[1]))
assert sorted(s["components"]) == ["mysqlnd_ed25519", "mysqlnd_parsec"], s["components"]
assert "libsodium" in s["deps"] and "openssl" in s["deps"], s["deps"]
PY
  audit_check "$root" "$series" component:mysqlnd_ed25519 component:mysqlnd_parsec
}

echo "C2 matrix start $(date -Is)"
for series in 7.4 8.0 8.1 8.2 8.3 8.4 8.5 8.6; do
  for mode in shared static; do
    run_one "xz-$series-$mode" build_xz "$series" "$mode" || true
  done
done
for series in 8.1 8.2 8.3 8.4 8.5 8.6; do
  for mode in shared static; do
    run_one "fastchart-$series-$mode-f0" build_fastchart "$series" "$mode" 0 || true
  done
  run_one "fastchart-$series-shared-f1" build_fastchart "$series" shared 1 || true
done
for series in 8.5 8.6; do
  run_one "fastchart-$series-static-f1" build_fastchart "$series" static 1 || true
done
for series in 8.2 8.3 8.4 8.5 8.6; do
  run_one "mysqlnd-$series-shared" build_mysqlnd "$series" shared || true
done
run_one "mysqlnd-8.6-static" build_mysqlnd 8.6 static || true
echo "C2 matrix done: pass=$PASSES fail=$FAILURES $(date -Is)"
[ "$FAILURES" -eq 0 ]
