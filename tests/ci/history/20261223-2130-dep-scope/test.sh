#!/usr/bin/env bash
# 依赖/组件命名作用域修正验证：
# 1) lz4 最小安装矩阵（7.4～8.6 shared / --static），组件与依赖槽都叫 lz4；
# 2) PHP 8.5 一次安装 zstd / brotli / protobuf / lz4 四个同名外部组件；
# 3) Bundle / state / scheme / GreatSQL plan 的同名作用域检查。
set -euo pipefail

HERE="$(cd "$(dirname "${BASH_SOURCE[0]}")" && pwd)"
REPO="$(cd "$HERE/../../../.." && pwd)"
cd "$REPO"
PHPRT="${PHPRT:-$HOME/.cargo/target/release/phprt}"
[ -x "$PHPRT" ] || { echo "找不到 phprt：$PHPRT" >&2; exit 2; }
DOWNLOADS="${DOWNLOADS:-/home/z/testphp/downloads}"
BUILD_DIR="${BUILD_DIR:-/home/z/testphp/build}"
OPT_DIR="${OPT_DIR:-/tmp/opencode/scope-opt}"
ROOT_BASE="${ROOT_BASE:-/tmp/opencode}"
LOG_DIR="${LOG_DIR:-/tmp/opencode/dep-scope-logs}"
mkdir -p "$LOG_DIR"

prepare_root() {
  local root="$1"
  mkdir -p "$root"
  ln -sfn "$REPO/packages" "$root/packages"
  ln -sfn "$REPO/bundles" "$root/bundles"
  cat >"$root/phprt.toml" <<CONF
download_dir = "$DOWNLOADS"
local_build_dir = "$BUILD_DIR"
opt_dir = "$OPT_DIR"
parallel = 16
enable_github_proxy_download = "enable"
CONF
}

smoke_php() {
  cat >"$LOG_DIR/smoke.php" <<'PHP'
<?php
if (!extension_loaded('lz4')) { fwrite(STDERR, "lz4 not loaded\n"); exit(1); }
$s = str_repeat("hello world ", 1000);
if (lz4_uncompress(lz4_compress($s, 9), strlen($s)) !== $s) { fwrite(STDERR, "lz4 block failed\n"); exit(1); }
if (lz4_uncompress_raw(lz4_compress_raw($s, 9), strlen($s)) !== $s) { fwrite(STDERR, "lz4 raw failed\n"); exit(1); }
if (lz4_uncompress_frame(lz4_compress_frame($s, 9)) !== $s) { fwrite(STDERR, "lz4 frame failed\n"); exit(1); }
if (LZ4_VERSION_TEXT !== '1.10.0') { fwrite(STDERR, "unexpected lz4 version\n"); exit(1); }
echo "lz4 smoke ok\n";
PHP
}

check_lz4_install() {
  local series="$1" mode="$2" root="$3"
  local entry="$root/myphp-$series"
  local log="$LOG_DIR/$series-$mode"
  prepare_root "$root"
  local static_args=()
  [ "$mode" = static ] && static_args+=(--static)
  "$PHPRT" --root "$root" plan "php@$series" \
    --disable-default-component all --component lz4 "${static_args[@]}" \
    >"$log-plan.log" 2>&1
  grep -q 'component:lz4' "$log-plan.log"
  grep -q 'dep:lz4' "$log-plan.log"
  ! grep -q 'dep:liblz4' "$log-plan.log"
  "$PHPRT" --root "$root" install "php@$series" \
    --disable-default-component all --component lz4 "${static_args[@]}" \
    --no-refresh --offline >"$log-install.log" 2>&1
  smoke_php
  if [ "$mode" = shared ]; then
    "$entry" "$LOG_DIR/smoke.php" >"$log-smoke.log" 2>&1
  else
    "$entry" -n "$LOG_DIR/smoke.php" >"$log-smoke.log" 2>&1
  fi
  grep -q 'lz4 smoke ok' "$log-smoke.log"
  local tree
  tree="$(cd "$root"/.phprt/php-"$series".* && pwd)"
  if [ "$mode" = shared ]; then
    [ -f "$tree/etc/conf.d/20-lz4.ini" ] || { echo "缺少 20-lz4.ini" >&2; exit 1; }
    local so
    so="$(ls "$tree"/lib/php/extensions/*/lz4.so)"
    ldd "$so" | grep -q 'phprt/liblz4.so' || { echo "shared lz4.so 未解析到树内 liblz4" >&2; ldd "$so" >&2; exit 1; }
  else
    [ ! -f "$tree/etc/conf.d/20-lz4.ini" ] || { echo "static 不应写 20-lz4.ini" >&2; exit 1; }
    local bin
    bin="$(sed -n 's/^PHP=//p' <("$entry" --env))"
    if ldd "$bin" 2>/dev/null | grep -Eq 'liblz4|libcurl|libz\.so|libssl|libcrypto'; then
      echo "static 仍动态链接树内库：$bin" >&2
      ldd "$bin" >&2 || true
      exit 1
    fi
  fi
  python3 - "$root/.phprt/php-$series/state.json" <<'PY'
import json, sys
state = json.load(open(sys.argv[1]))
assert list(state["components"]) == ["lz4"], state["components"]
assert state["deps"]["lz4"]["package"] == "lz4", state["deps"]
assert state["deps"]["lz4"]["line"] == "1.10", state["deps"]
PY
  "$PHPRT" --root "$root" scheme "php@$series" >"$log-scheme.log" 2>&1
  grep -q 'lz4' "$log-scheme.log"
  ! grep -q 'liblz4' "$log-scheme.log"
}

SERIES_LIST="${SERIES:-7.4 8.0 8.1 8.2 8.3 8.4 8.5 8.6}"
for series in $SERIES_LIST; do
  short="${series/./}"
  for mode in shared static; do
    root="$ROOT_BASE/dep-scope-lz4-$short-$mode"
    echo "== lz4 php@$series $mode"
    LOG_DIR="$LOG_DIR" check_lz4_install "$series" "$mode" "$root"
    "$PHPRT" --root "$root" install "php@$series" \
      --disable-default-component all --component lz4 \
      $( [ "$mode" = static ] && printf -- '--static' ) \
      --no-refresh --offline >"$LOG_DIR/$series-$mode-repeat.log" 2>&1
    grep -q '方案与本次一致' "$LOG_DIR/$series-$mode-repeat.log"
  done
done

# 同名作用域：Bundle / state / scheme / GreatSQL。
echo "== scope checks"
ROOT="$ROOT_BASE/dep-scope-add"
rm -rf "$ROOT"; prepare_root "$ROOT"
"$PHPRT" --root "$ROOT" add php@8.5 'lz4=version:0.8' --dep 'lz4=1.10' \
  >"$LOG_DIR/scope-add.log" 2>&1
"$PHPRT" --root "$ROOT" scheme php@8.5 >"$LOG_DIR/scope-scheme.log" 2>&1
grep -q 'lz4=version:0.8' "$LOG_DIR/scope-scheme.log"
grep -q -- '--dep lz4=1.10' "$LOG_DIR/scope-scheme.log"
python3 - "$ROOT/.phprt/php-8.5/state.json" <<'PY'
import json, sys
state = json.load(open(sys.argv[1]))
assert state["component_bindings"]["lz4"]["line"] == "0.8", state
assert state["bindings"]["lz4"]["line"] == "1.10", state
PY

ROOT="$ROOT_BASE/dep-scope-full85"
rm -rf "$ROOT"; prepare_root "$ROOT"
"$PHPRT" --root "$ROOT" plan php-full-ext@8.5 --json >"$LOG_DIR/full85.json" 2>"$LOG_DIR/full85.err"
! grep -q '自动使用唯一可用线' "$LOG_DIR/full85.err"
python3 - "$LOG_DIR/full85.json" <<'PY'
import json, sys
plan = json.load(open(sys.argv[1]))
ids = {n["id"] for n in plan["order"]}
for name in ["lz4", "zstd", "brotli", "protobuf"]:
    assert f"component:{name}" in ids, (name, sorted(ids))
for name in ["lz4", "zstd", "brotli"]:
    assert f"dep:{name}" in ids, (name, sorted(ids))
PY

ROOT="$ROOT_BASE/dep-scope-greatsql"
rm -rf "$ROOT"; prepare_root "$ROOT"
"$PHPRT" --root "$ROOT" plan greatsql@8.4 \
  --dep 'lz4=source:managed' --dep 'zstd=source:managed' --dep 'protobuf=source:managed' \
  >"$LOG_DIR/greatsql-managed.log" 2>&1
grep -q 'dep:lz4' "$LOG_DIR/greatsql-managed.log"
grep -q 'dep:zstd' "$LOG_DIR/greatsql-managed.log"
grep -q 'dep:protobuf' "$LOG_DIR/greatsql-managed.log"
! grep -q 'dep:liblz4\|dep:libzstd\|dep:libprotobuf' "$LOG_DIR/greatsql-managed.log"
grep -q 'opt/lz4-' "$LOG_DIR/greatsql-managed.log"
grep -q 'opt/zstd-' "$LOG_DIR/greatsql-managed.log"
grep -q 'opt/protobuf-' "$LOG_DIR/greatsql-managed.log"

# PHP 8.5 一次安装四个同名组件（shared）：确认真实编译、加载、依赖链接。
ROOT="$ROOT_BASE/dep-scope-combined-85"
rm -rf "$ROOT"; prepare_root "$ROOT"
"$PHPRT" --root "$ROOT" plan php@8.5 \
  --disable-default-component all \
  --component zstd --component brotli --component protobuf --component lz4 \
  >"$LOG_DIR/combined-85-plan.log" 2>&1
"$PHPRT" --root "$ROOT" install php@8.5 \
  --disable-default-component all \
  --component zstd --component brotli --component protobuf --component lz4 \
  --no-refresh --offline >"$LOG_DIR/combined-85-install.log" 2>&1
"$ROOT/myphp-8.5" -r '
  foreach (["zstd","brotli","protobuf","lz4"] as $e) {
    if (!extension_loaded($e)) { fwrite(STDERR, "missing $e\n"); exit(1); }
  }
  $s = str_repeat("scope test ", 1000);
  if (zstd_uncompress(zstd_compress($s)) !== $s) exit(2);
  if (brotli_uncompress(brotli_compress($s)) !== $s) exit(3);
  if (lz4_uncompress(lz4_compress($s, 9), strlen($s)) !== $s) exit(4);
  echo "combined smoke ok\n";
' >"$LOG_DIR/combined-85-smoke.log" 2>&1
grep -q 'combined smoke ok' "$LOG_DIR/combined-85-smoke.log"
python3 - "$ROOT/.phprt/php-8.5/state.json" <<'PY'
import json, sys
state = json.load(open(sys.argv[1]))
assert sorted(state["components"]) == ["brotli", "lz4", "protobuf", "zstd"], state["components"]
for name in ["brotli", "lz4", "zstd"]:
    assert name in state["deps"], (name, state["deps"])
# PHP protobuf 0.5 扩展不链接独立 protobuf 库，因此没有 dep:protobuf。
assert "protobuf" not in state["deps"], state["deps"]
PY
echo "ALL PASS"
