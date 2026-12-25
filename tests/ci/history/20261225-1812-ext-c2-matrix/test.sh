#!/usr/bin/env bash
# C2 余下四项完整矩阵（合并编译）：同一系列同一模式把兼容组件放进一次
# `phprt install`，减少重复编译 PHP。
#   - 7.4 / 8.0：xz
#   - 8.1：xz + fastchart
#   - 8.2～8.6：xz + fastchart + mysqlnd_ed25519 + mysqlnd_parsec
# 每个系列 shared / --static 各一次；另跑 fastchart 的 PNG/JPEG/WebP feature
# （shared 8.1～8.6，static 8.5 / 8.6）。
set -u

HERE="$(cd "$(dirname "${BASH_SOURCE[0]}")" && pwd)"
REPO="/home/z/testphp/phprtv3"
PH="${PHPRT:-/home/z/.cargo/target/debug/phprt}"
DOWNLOADS="${DOWNLOADS:-/home/z/testphp/downloads}"
BUILD_DIR="${BUILD_DIR:-/home/z/testphp/build}"
OPT_DIR="${OPT_DIR:-/home/z/testphp/phprtv3/.phprt/opt}"
ROOT="${ROOT:-/tmp/opencode/c2-matrix-root}"
LOG_DIR="${LOG_DIR:-/tmp/opencode/c2-matrix-logs}"
mkdir -p "$LOG_DIR"
FAILURES=0
PASSES=0

prepare_root() {
  rm -rf "$ROOT"
  mkdir -p "$ROOT"
  ln -s "$REPO/packages" "$ROOT/packages"
  ln -s "$REPO/bundles" "$ROOT/bundles"
  cat >"$ROOT/phprt.toml" <<EOF
download_dir = "$DOWNLOADS"
local_build_dir = "$BUILD_DIR"
opt_dir = "$OPT_DIR"
parallel = 12
EOF
}

php_tree() {
  local series="$1"
  find "$ROOT/.phprt" -maxdepth 1 -type d -name "php-$series.*" ! -name '*-backup-*' | sort | tail -1
}

note_fail() {
  echo "FAIL $1: $2"
  FAILURES=$((FAILURES + 1))
}

run_smoke() {
  local name="$1" tree="$2" script="$3" arg="${4:-}"
  local mode="$5" log="$LOG_DIR/$name-smoke-$mode.log"
  local cmd=("$tree/bin/php")
  if [ "$mode" = static ]; then
    if [ "$script" = "smoke-mysqlnd.php" ]; then
      # mysqlnd 认证插件只支持 shared，静态 PHP 仍通过 conf.d 加载 .so。
      :
    else
      cmd+=(-n)
    fi
  fi
  cmd+=("$HERE/$script")
  [ -n "$arg" ] && cmd+=("$arg")
  if ! "${cmd[@]}" >"$log" 2>&1; then
    note_fail "$name" "smoke $script failed (log: $log)"
    tail -20 "$log" | sed 's/^/    /'
    return 1
  fi
  if grep -Eqi 'deprecated|warning|fatal|notice' "$log"; then
    note_fail "$name" "smoke $script emitted warning/notice (log: $log)"
    cat "$log"
    return 1
  fi
  return 0
}

combined_components() {
  local series="$1"
  case "$series" in
    7.4|8.0) echo "xz" ;;
    8.1) echo "xz fastchart" ;;
    *) echo "xz fastchart mysqlnd_ed25519 mysqlnd_parsec" ;;
  esac
}

run_combined() {
  local series="$1" mode="$2"
  local name="combined-$series-$mode"
  local root="$ROOT"
  local log="$LOG_DIR/$name.log"
  local -a comps
  read -r -a comps <<<"$(combined_components "$series")"
  echo "== $name $(date -Is)"

  prepare_root
  local -a args=(--root "$root" install "php@$series" --disable-default-component all)
  local c
  for c in "${comps[@]}"; do
    args+=(--component "$c")
  done
  args+=(--sapi cli --thread-safety nts --no-lto --no-refresh --offline --parallel 12)
  [ "$mode" = static ] && args+=(--static)

  if ! timeout 1800 "$PH" "${args[@]}" >"$log" 2>&1; then
    note_fail "$name" "install failed (log: $log)"
    tail -50 "$log" | sed 's/^/    /'
    return 1
  fi

  local tree
  tree="$(php_tree "$series")"
  if [ -z "$tree" ] || [ ! -x "$tree/bin/php" ]; then
    note_fail "$name" "installed tree missing (tree=$tree)"
    return 1
  fi

  # 状态：组件、行、模式、features、依赖变体。
  python3 - "$root/.phprt/php-$series/state.json" "$mode" "$series" <<'PY' || { note_fail "$name" "state assertion failed"; return 1; }
import json, sys
s = json.load(open(sys.argv[1]))
mode, series = sys.argv[2], sys.argv[3]
series_num = tuple(int(x) for x in series.split('.'))
expect = {
    'xz': ('1.2', '1.2.2'),
}
if series_num >= (8, 1):
    expect['fastchart'] = ('1.9', '1.9.0')
if series_num >= (8, 2):
    expect['mysqlnd_ed25519'] = ('1.0', '1.0.2')
    expect['mysqlnd_parsec'] = ('1.0', '1.0.2')
assert set(s['components']) == set(expect), s['components']
for comp, (line, version) in expect.items():
    c = s['components'][comp]
    assert c['line'] == line, (comp, c)
    assert c['version'] == version, (comp, c)
    assert c['installed'] is True, (comp, c)
    assert c['features'] == [], (comp, c)
    assert c['deps'] == {}, (comp, c)
    want_mode = '' if comp.startswith('mysqlnd_') or mode == 'shared' else 'static'
    assert c['mode'] == want_mode, (comp, c['mode'], want_mode)
assert bool(s.get('default_static')) == (mode == 'static'), s.get('default_static')

dep_expect = {'xz': ('xz', '5.8', [mode])}
if series_num >= (8, 1):
    dep_expect.update({
        'freetype': ('freetype', '2.13', [mode]),
        'libpng': ('libpng', '1.6', [mode]),
        'zlib': ('zlib-ng-compat', '2.3', [mode]),
    })
if series_num >= (8, 2):
    dep_expect.update({
        'libsodium': ('libsodium', '1.0', ['shared']),
        'openssl': ('openssl', '3.5', ['shared']),
    })
for name, (pkg, line, variants) in dep_expect.items():
    assert name in s['deps'], (name, s['deps'])
    d = s['deps'][name]
    assert d['package'] == pkg, (name, d)
    assert d['line'] == line, (name, d)
    assert d['variants'] == variants, (name, d)
PY

  # 通用：解释器能跑、无缺失共享库。
  ldd "$tree/bin/php" >"$LOG_DIR/$name-php-ldd.log"
  if grep -q 'not found' "$LOG_DIR/$name-php-ldd.log"; then
    note_fail "$name" "bin/php has unresolved shared library"
    cat "$LOG_DIR/$name-php-ldd.log"
    return 1
  fi

  # xz 烟测、--ri、产物检查（所有系列）。
  if [ "$mode" = shared ]; then
    [ -f "$tree/etc/conf.d/20-xz.ini" ] || { note_fail "$name" "missing 20-xz.ini"; return 1; }
    local so_xz
    so_xz="$(find "$tree" -path '*/lib/php/extensions/*/xz.so' | head -1)"
    [ -n "$so_xz" ] || { note_fail "$name" "missing xz.so"; return 1; }
    ldd "$so_xz" >"$LOG_DIR/$name-xz-ldd.log"
    grep -q 'not found' "$LOG_DIR/$name-xz-ldd.log" && { note_fail "$name" "xz.so unresolved"; cat "$LOG_DIR/$name-xz-ldd.log"; return 1; }
    grep -q 'phprt/liblzma\.so' "$LOG_DIR/$name-xz-ldd.log" || { note_fail "$name" "xz.so not linked to tree liblzma"; cat "$LOG_DIR/$name-xz-ldd.log"; return 1; }
    "$tree/bin/php" -m | grep -qx xz || { note_fail "$name" "php -m missing xz"; return 1; }
    "$tree/bin/php" --ri xz >"$LOG_DIR/$name-xz.ri" 2>&1
  else
    [ ! -f "$tree/etc/conf.d/20-xz.ini" ] || { note_fail "$name" "static has 20-xz.ini"; return 1; }
    [ -z "$(find "$tree" -path '*/lib/php/extensions/*/xz.so' | head -1)" ] || { note_fail "$name" "static has xz.so"; return 1; }
    if grep -q 'liblzma' "$LOG_DIR/$name-php-ldd.log"; then
      note_fail "$name" "static bin/php links liblzma"
      cat "$LOG_DIR/$name-php-ldd.log"
      return 1
    fi
    "$tree/bin/php" -n -m | grep -qx xz || { note_fail "$name" "php -n -m missing xz"; return 1; }
    "$tree/bin/php" -n --ri xz >"$LOG_DIR/$name-xz.ri" 2>&1
  fi
  grep -q '^xz support => enabled$' "$LOG_DIR/$name-xz.ri" || { note_fail "$name" "xz --ri not enabled"; cat "$LOG_DIR/$name-xz.ri"; return 1; }
  grep -q '^xz extension version  => 1\.2\.2$' "$LOG_DIR/$name-xz.ri" || { note_fail "$name" "xz --ri version"; cat "$LOG_DIR/$name-xz.ri"; return 1; }
  grep -Eq '^liblzma version => 5\.8' "$LOG_DIR/$name-xz.ri" || { note_fail "$name" "xz --ri liblzma"; cat "$LOG_DIR/$name-xz.ri"; return 1; }
  run_smoke "$name" "$tree" "smoke-xz.php" "" "$mode" || return 1
  grep -q '^xz smoke ok$' "$LOG_DIR/$name-smoke-$mode.log" || { note_fail "$name" "xz smoke marker"; return 1; }

  # fastchart（8.1～8.6）。
  if [ "$(combined_components "$series" | tr ' ' '\n' | grep -cx fastchart)" = 1 ]; then
    if [ "$mode" = shared ]; then
      [ -f "$tree/etc/conf.d/20-fastchart.ini" ] || { note_fail "$name" "missing 20-fastchart.ini"; return 1; }
      local so_fc
      so_fc="$(find "$tree" -path '*/lib/php/extensions/*/fastchart.so' | head -1)"
      [ -n "$so_fc" ] || { note_fail "$name" "missing fastchart.so"; return 1; }
      ldd "$so_fc" >"$LOG_DIR/$name-fastchart-ldd.log"
      grep -q 'not found' "$LOG_DIR/$name-fastchart-ldd.log" && { note_fail "$name" "fastchart.so unresolved"; cat "$LOG_DIR/$name-fastchart-ldd.log"; return 1; }
      grep -q 'phprt/libfreetype\.so' "$LOG_DIR/$name-fastchart-ldd.log" || { note_fail "$name" "fastchart.so not linked to tree freetype"; cat "$LOG_DIR/$name-fastchart-ldd.log"; return 1; }
      "$tree/bin/php" -m | grep -qx fastchart || { note_fail "$name" "php -m missing fastchart"; return 1; }
      "$tree/bin/php" --ri fastchart >"$LOG_DIR/$name-fastchart.ri" 2>&1
    else
      [ ! -f "$tree/etc/conf.d/20-fastchart.ini" ] || { note_fail "$name" "static has 20-fastchart.ini"; return 1; }
      [ -z "$(find "$tree" -path '*/lib/php/extensions/*/fastchart.so' | head -1)" ] || { note_fail "$name" "static has fastchart.so"; return 1; }
      if grep -Eq 'lib(freetype|png|jpeg|webp)' "$LOG_DIR/$name-php-ldd.log"; then
        note_fail "$name" "static bin/php links fastchart raster libs"
        cat "$LOG_DIR/$name-php-ldd.log"
        return 1
      fi
      "$tree/bin/php" -n -m | grep -qx fastchart || { note_fail "$name" "php -n -m missing fastchart"; return 1; }
      "$tree/bin/php" -n --ri fastchart >"$LOG_DIR/$name-fastchart.ri" 2>&1
    fi
    grep -q '^fastchart support => enabled$' "$LOG_DIR/$name-fastchart.ri" || { note_fail "$name" "fastchart --ri not enabled"; cat "$LOG_DIR/$name-fastchart.ri"; return 1; }
    grep -q '^fastchart version => 1\.9\.0$' "$LOG_DIR/$name-fastchart.ri" || { note_fail "$name" "fastchart --ri version"; cat "$LOG_DIR/$name-fastchart.ri"; return 1; }
    grep -Eq '^FreeType => 2\.13' "$LOG_DIR/$name-fastchart.ri" || { note_fail "$name" "fastchart --ri freetype"; cat "$LOG_DIR/$name-fastchart.ri"; return 1; }
    for lib in libpng libjpeg libwebp; do
      grep -q "^$lib => (not compiled in)$" "$LOG_DIR/$name-fastchart.ri" || { note_fail "$name" "fastchart default feature $lib not disabled"; cat "$LOG_DIR/$name-fastchart.ri"; return 1; }
    done
    run_smoke "$name" "$tree" "smoke-fastchart.php" "default" "$mode" || return 1
    grep -q '^fastchart smoke ok (svg only)$' "$LOG_DIR/$name-smoke-$mode.log" || { note_fail "$name" "fastchart default smoke marker"; return 1; }
  fi

  # mysqlnd 认证插件（8.2～8.6；随 PHP 静态构建时仍以 shared .so 加载）。
  if [ "$(combined_components "$series" | tr ' ' '\n' | grep -cx mysqlnd_ed25519)" = 1 ]; then
    [ -f "$tree/etc/conf.d/20-mysqlnd_ed25519.ini" ] || { note_fail "$name" "missing 20-mysqlnd_ed25519.ini"; return 1; }
    [ -f "$tree/etc/conf.d/20-mysqlnd_parsec.ini" ] || { note_fail "$name" "missing 20-mysqlnd_parsec.ini"; return 1; }
    local so_ed so_par
    so_ed="$(find "$tree" -path '*/lib/php/extensions/*/mysqlnd_ed25519.so' | head -1)"
    so_par="$(find "$tree" -path '*/lib/php/extensions/*/mysqlnd_parsec.so' | head -1)"
    [ -n "$so_ed" ] && [ -n "$so_par" ] || { note_fail "$name" "missing mysqlnd plugin .so"; return 1; }
    ldd "$so_ed" >"$LOG_DIR/$name-mysqlnd_ed-ldd.log"
    ldd "$so_par" >"$LOG_DIR/$name-mysqlnd_par-ldd.log"
    grep -q 'not found' "$LOG_DIR/$name-mysqlnd_ed-ldd.log" && { note_fail "$name" "mysqlnd_ed25519.so unresolved"; cat "$LOG_DIR/$name-mysqlnd_ed-ldd.log"; return 1; }
    grep -q 'not found' "$LOG_DIR/$name-mysqlnd_par-ldd.log" && { note_fail "$name" "mysqlnd_parsec.so unresolved"; cat "$LOG_DIR/$name-mysqlnd_par-ldd.log"; return 1; }
    grep -q 'phprt/libsodium\.so' "$LOG_DIR/$name-mysqlnd_ed-ldd.log" || { note_fail "$name" "mysqlnd_ed25519.so not linked to tree libsodium"; cat "$LOG_DIR/$name-mysqlnd_ed-ldd.log"; return 1; }
    grep -q 'phprt/libsodium\.so' "$LOG_DIR/$name-mysqlnd_par-ldd.log" || { note_fail "$name" "mysqlnd_parsec.so not linked to tree libsodium"; cat "$LOG_DIR/$name-mysqlnd_par-ldd.log"; return 1; }
    grep -Eq 'phprt/lib(ssl|crypto)\.so' "$LOG_DIR/$name-mysqlnd_par-ldd.log" || { note_fail "$name" "mysqlnd_parsec.so not linked to tree openssl"; cat "$LOG_DIR/$name-mysqlnd_par-ldd.log"; return 1; }
    "$tree/bin/php" -m | grep -qx mysqlnd_ed25519 || { note_fail "$name" "php -m missing mysqlnd_ed25519"; return 1; }
    "$tree/bin/php" -m | grep -qx mysqlnd_parsec || { note_fail "$name" "php -m missing mysqlnd_parsec"; return 1; }
    "$tree/bin/php" --ri mysqlnd_ed25519 >"$LOG_DIR/$name-mysqlnd_ed.ri" 2>&1
    "$tree/bin/php" --ri mysqlnd_parsec >"$LOG_DIR/$name-mysqlnd_par.ri" 2>&1
    grep -q '^mysqlnd_ed25519$' "$LOG_DIR/$name-mysqlnd_ed.ri" || { note_fail "$name" "mysqlnd_ed25519 --ri"; cat "$LOG_DIR/$name-mysqlnd_ed.ri"; return 1; }
    grep -q '^mysqlnd_parsec$' "$LOG_DIR/$name-mysqlnd_par.ri" || { note_fail "$name" "mysqlnd_parsec --ri"; cat "$LOG_DIR/$name-mysqlnd_par.ri"; return 1; }
    run_smoke "$name" "$tree" "smoke-mysqlnd.php" "" "$mode" || return 1
    grep -q '^mysqlnd smoke ok$' "$LOG_DIR/$name-smoke-$mode.log" || { note_fail "$name" "mysqlnd smoke marker"; return 1; }
  fi

  echo "PASS $name"
  PASSES=$((PASSES + 1))
}

run_fastchart_features() {
  local series="$1" mode="$2"
  local name="fastchart-features-$series-$mode"
  local root="$ROOT"
  local log="$LOG_DIR/$name.log"
  echo "== $name $(date -Is)"

  prepare_root
  local -a args=(--root "$root" install "php@$series" --disable-default-component all
    --component 'fastchart=feature:[png,jpeg,webp]'
    --sapi cli --thread-safety nts --no-lto --no-refresh --offline --parallel 12)
  [ "$mode" = static ] && args+=(--static)

  if ! timeout 1800 "$PH" "${args[@]}" >"$log" 2>&1; then
    note_fail "$name" "install failed (log: $log)"
    tail -50 "$log" | sed 's/^/    /'
    return 1
  fi

  local tree
  tree="$(php_tree "$series")"
  if [ -z "$tree" ] || [ ! -x "$tree/bin/php" ]; then
    note_fail "$name" "installed tree missing (tree=$tree)"
    return 1
  fi

  python3 - "$root/.phprt/php-$series/state.json" "$mode" <<'PY' || { note_fail "$name" "state assertion failed"; return 1; }
import json, sys
s = json.load(open(sys.argv[1]))
mode = sys.argv[2]
assert list(s['components']) == ['fastchart'], s['components']
c = s['components']['fastchart']
assert c['line'] == '1.9' and c['version'] == '1.9.0', c
assert c['mode'] == ('' if mode == 'shared' else 'static'), c
assert sorted(c['features']) == ['jpeg', 'png', 'webp'], c['features']
assert c['deps'] == {}, c
assert bool(s.get('default_static')) == (mode == 'static'), s.get('default_static')
deps = s['deps']
for name in ('freetype', 'libpng', 'jpeg', 'webp', 'zlib'):
    assert name in deps, (name, deps)
    assert deps[name]['variants'] == [mode], (name, deps[name])
pkgs = {deps[name]['package'] for name in ('freetype', 'libpng', 'jpeg', 'webp', 'zlib')}
assert pkgs == {'freetype', 'libpng', 'libjpeg-turbo', 'webp', 'zlib-ng-compat'}, pkgs
PY

  ldd "$tree/bin/php" >"$LOG_DIR/$name-php-ldd.log"
  if grep -q 'not found' "$LOG_DIR/$name-php-ldd.log"; then
    note_fail "$name" "bin/php has unresolved shared library"
    cat "$LOG_DIR/$name-php-ldd.log"
    return 1
  fi

  if [ "$mode" = shared ]; then
    [ -f "$tree/etc/conf.d/20-fastchart.ini" ] || { note_fail "$name" "missing 20-fastchart.ini"; return 1; }
    local so
    so="$(find "$tree" -path '*/lib/php/extensions/*/fastchart.so' | head -1)"
    [ -n "$so" ] || { note_fail "$name" "missing fastchart.so"; return 1; }
    ldd "$so" >"$LOG_DIR/$name-ldd.log"
    grep -q 'not found' "$LOG_DIR/$name-ldd.log" && { note_fail "$name" "fastchart.so unresolved"; cat "$LOG_DIR/$name-ldd.log"; return 1; }
    grep -q 'phprt/libfreetype\.so' "$LOG_DIR/$name-ldd.log" || { note_fail "$name" "fastchart.so missing tree libfreetype"; cat "$LOG_DIR/$name-ldd.log"; return 1; }
    grep -q 'phprt/libpng16\.so' "$LOG_DIR/$name-ldd.log" || { note_fail "$name" "fastchart.so missing tree libpng"; cat "$LOG_DIR/$name-ldd.log"; return 1; }
    grep -q 'phprt/libjpeg\.so' "$LOG_DIR/$name-ldd.log" || { note_fail "$name" "fastchart.so missing tree libjpeg"; cat "$LOG_DIR/$name-ldd.log"; return 1; }
    grep -q 'phprt/libwebp\.so' "$LOG_DIR/$name-ldd.log" || { note_fail "$name" "fastchart.so missing tree libwebp"; cat "$LOG_DIR/$name-ldd.log"; return 1; }
    "$tree/bin/php" -m | grep -qx fastchart || { note_fail "$name" "php -m missing fastchart"; return 1; }
    "$tree/bin/php" --ri fastchart >"$LOG_DIR/$name.ri" 2>&1
  else
    [ ! -f "$tree/etc/conf.d/20-fastchart.ini" ] || { note_fail "$name" "static has 20-fastchart.ini"; return 1; }
    [ -z "$(find "$tree" -path '*/lib/php/extensions/*/fastchart.so' | head -1)" ] || { note_fail "$name" "static has fastchart.so"; return 1; }
    if grep -Eq 'lib(freetype|png|jpeg|webp)' "$LOG_DIR/$name-php-ldd.log"; then
      note_fail "$name" "static bin/php links fastchart raster libs"
      cat "$LOG_DIR/$name-php-ldd.log"
      return 1
    fi
    "$tree/bin/php" -n -m | grep -qx fastchart || { note_fail "$name" "php -n -m missing fastchart"; return 1; }
    "$tree/bin/php" -n --ri fastchart >"$LOG_DIR/$name.ri" 2>&1
  fi

  grep -q '^fastchart support => enabled$' "$LOG_DIR/$name.ri" || { note_fail "$name" "fastchart --ri not enabled"; cat "$LOG_DIR/$name.ri"; return 1; }
  grep -q '^fastchart version => 1\.9\.0$' "$LOG_DIR/$name.ri" || { note_fail "$name" "fastchart --ri version"; cat "$LOG_DIR/$name.ri"; return 1; }
  grep -q '^FreeType => 2\.13' "$LOG_DIR/$name.ri" || { note_fail "$name" "fastchart --ri freetype"; cat "$LOG_DIR/$name.ri"; return 1; }
  grep -Eq '^libpng => [0-9]' "$LOG_DIR/$name.ri" || { note_fail "$name" "fastchart --ri libpng"; cat "$LOG_DIR/$name.ri"; return 1; }
  grep -Eq '^libjpeg => [0-9]' "$LOG_DIR/$name.ri" || { note_fail "$name" "fastchart --ri libjpeg"; cat "$LOG_DIR/$name.ri"; return 1; }
  grep -Eq '^libwebp => [0-9]' "$LOG_DIR/$name.ri" || { note_fail "$name" "fastchart --ri libwebp"; cat "$LOG_DIR/$name.ri"; return 1; }

  run_smoke "$name" "$tree" "smoke-fastchart.php" "features" "$mode" || return 1
  grep -q '^fastchart smoke ok (png jpeg webp)$' "$LOG_DIR/$name-smoke-$mode.log" || { note_fail "$name" "fastchart feature smoke marker"; return 1; }

  echo "PASS $name"
  PASSES=$((PASSES + 1))
}

run_audit() {
  local series="$1"
  local out="$LOG_DIR/audit-$series.json"
  local err="$LOG_DIR/audit-$series.err"
  echo "== audit php@$series $(date -Is)"
  "$PH" --root "$ROOT" audit "php@$series" --json >"$out" 2>"$err" || true
  if ! python3 - "$out" <<'PY'
import json, sys
d = json.load(open(sys.argv[1]))
rows = {c['id']: c for c in d['components']}
need = ['xz', 'fastchart', 'mysqlnd_ed25519', 'mysqlnd_parsec']
for name in need:
    cid = 'component:' + name
    assert cid in rows, f'missing {cid}'
    c = rows[cid]
    assert c['note'] == '', (cid, c['note'])
    assert c['stale'] == [], (cid, c['stale'])
    states = {o['option']: o['state'] for o in c['options']}
    assert states, (cid, 'empty options')
    assert all(v != 'missing' for v in states.values()), (cid, states)
    if name == 'xz':
        assert states == {'--with-xz': 'configure'}, states
    elif name == 'fastchart':
        assert states.get('--enable-fastchart') == 'configure', states
        assert states.get('--enable-fastchart-dev') == 'ignored', states
        assert states.get('--with-fastchart-static-codecs') == 'ignored', states
        assert states.get('--with-pdfio') == 'ignored', states
        for flag in ('--with-fastchart-libpng', '--with-fastchart-libjpeg', '--with-fastchart-libwebp'):
            assert states.get(flag) == 'feature', (flag, states)
        assert sorted(f['name'] for f in c['features']) == ['jpeg', 'png', 'webp'], c['features']
    elif name == 'mysqlnd_ed25519':
        assert states.get('--with-mysqlnd-ed25519') == 'configure', states
    elif name == 'mysqlnd_parsec':
        assert states.get('--enable-mysqlnd-parsec') == 'configure', states
PY
  then
    note_fail "audit-$series" "component audit check failed (log: $out / $err)"
    tail -20 "$err" | sed 's/^/    /'
    return 1
  fi
  echo "PASS audit-$series"
  PASSES=$((PASSES + 1))
}

echo "C2 combined matrix start $(date -Is)"
for series in 7.4 8.0 8.1 8.2 8.3 8.4 8.5 8.6; do
  for mode in shared static; do
    run_combined "$series" "$mode" || true
  done
done
for series in 8.1 8.2 8.3 8.4 8.5 8.6; do
  run_fastchart_features "$series" shared || true
done
for series in 8.5 8.6; do
  run_fastchart_features "$series" static || true
done
for series in 8.5 8.6; do
  run_audit "$series" || true
done
echo "C2 combined matrix done: pass=$PASSES fail=$FAILURES $(date -Is)"
[ "$FAILURES" -eq 0 ]
