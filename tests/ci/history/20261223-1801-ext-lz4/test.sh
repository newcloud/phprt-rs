#!/usr/bin/env bash
# PECL lz4 最小安装矩阵：PHP 7.4～8.6，shared 与 --static 各跑一遍。
# 依赖 packages/dep/liblz4 1.10.0（原 dep lz4 改名）；--disable-default-component all。
set -euo pipefail

HERE="$(cd "$(dirname "${BASH_SOURCE[0]}")" && pwd)"
REPO="$(cd "$HERE/../../../.." && pwd)"
cd "$REPO"
PHPRT="${PHPRT:-$HOME/.cargo/target/release/phprt}"
[ -x "$PHPRT" ] || { echo "找不到 phprt：$PHPRT" >&2; exit 2; }
DOWNLOADS="${DOWNLOADS:-/home/z/testphp/downloads}"
BUILD_DIR="${BUILD_DIR:-/home/z/testphp/build}"
OPT_DIR="${OPT_DIR:-/tmp/opencode/lz4-opt}"
ROOT_BASE="${ROOT_BASE:-/tmp/opencode}"
LOG_DIR="${LOG_DIR:-/tmp/opencode/lz4-matrix-logs}"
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
$z = lz4_compress($s, 9);
if (lz4_uncompress($z, strlen($s)) !== $s) { fwrite(STDERR, "block roundtrip failed\n"); exit(1); }
$z = lz4_compress_raw($s, 9);
if (lz4_uncompress_raw($z, strlen($s)) !== $s) { fwrite(STDERR, "raw roundtrip failed\n"); exit(1); }
if (lz4_uncompress_frame(lz4_compress_frame($s, 9)) !== $s) { fwrite(STDERR, "frame roundtrip failed\n"); exit(1); }
if (LZ4_VERSION_TEXT !== '1.10.0') { fwrite(STDERR, "unexpected LZ4_VERSION_TEXT: " . LZ4_VERSION_TEXT . "\n"); exit(1); }
echo "lz4 smoke ok\n";
PHP
}

check_install() {
  local series="$1" mode="$2" root="$3"
  local entry="$root/myphp-$series"
  local log="$LOG_DIR/$series-$mode"
  [ -x "$entry" ] || { echo "缺少入口 $entry" >&2; exit 1; }
  smoke_php
  if [ "$mode" = shared ]; then
    "$entry" "$LOG_DIR/smoke.php" >"$log-smoke.log" 2>&1
  else
    "$entry" -n "$LOG_DIR/smoke.php" >"$log-smoke.log" 2>&1
  fi
  grep -q 'lz4 smoke ok' "$log-smoke.log"

  local tree conf
  tree="$(cd "$root"/.phprt/php-"$series".* && pwd)"
  conf="$tree/etc/conf.d"
  if [ "$mode" = shared ]; then
    [ -f "$conf/20-lz4.ini" ] || { echo "缺少 20-lz4.ini" >&2; exit 1; }
    local so
    so="$(ls "$tree"/lib/php/extensions/*/lz4.so)"
    ldd "$so" | grep -q 'phprt/liblz4.so' || {
      echo "shared lz4.so 未解析到树内 liblz4: $so" >&2
      ldd "$so" >&2 || true
      exit 1
    }
  else
    [ ! -f "$conf/20-lz4.ini" ] || { echo "static 不应写 20-lz4.ini" >&2; exit 1; }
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
components = state["components"]
assert list(components) == ["lz4"], components
assert all(item.get("installed") for item in components.values()), components
PY

  local scheme
  scheme="$("$PHPRT" --root "$root" scheme "php@$series")"
  case "$scheme" in
    *lz4*) ;;
    *) echo "scheme 缺少 lz4：$scheme" >&2; exit 1 ;;
  esac
}

SERIES_LIST="${SERIES:-7.4 8.0 8.1 8.2 8.3 8.4 8.5 8.6}"
for series in $SERIES_LIST; do
  short="${series/./}"
  for mode in shared static; do
    root="$ROOT_BASE/lz4-$short-$mode"
    log="$LOG_DIR/$series-$mode"
    prepare_root "$root"
    static_args=()
    [ "$mode" = static ] && static_args+=(--static)
    echo "== php@$series $mode"
    "$PHPRT" --root "$root" plan "php@$series" \
      --disable-default-component all --component lz4 "${static_args[@]}" \
      >"$log-plan.log" 2>&1
    grep -q 'component:lz4' "$log-plan.log"
    grep -q 'dep:liblz4' "$log-plan.log"
    if [ "$mode" = static ]; then
      grep -q 'external static, line 0.8' "$log-plan.log"
    else
      grep -q 'external shared, line 0.8' "$log-plan.log"
    fi
    "$PHPRT" --root "$root" install "php@$series" \
      --disable-default-component all --component lz4 "${static_args[@]}" \
      --no-refresh --offline >"$log-install.log" 2>&1
    check_install "$series" "$mode" "$root"
    "$PHPRT" --root "$root" install "php@$series" \
      --disable-default-component all --component lz4 "${static_args[@]}" \
      --no-refresh --offline >"$log-repeat.log" 2>&1
    grep -q '方案与本次一致' "$log-repeat.log"
  done
done

# 8.5 / 8.6 audit：lz4 上游选项全部处置为 configure 或 ignored，无未处理 / 过期项。
for series in 8.5 8.6; do
  short="${series/./}"
  "$PHPRT" --root "$ROOT_BASE/lz4-$short-shared" audit "php@$series" \
    >"$LOG_DIR/audit-$series.log" 2>&1 || true
  if rg -n -A20 '^component:lz4$' "$LOG_DIR/audit-$series.log" | grep -q '未处理\|过期'; then
    echo "audit 发现 lz4 未处理或过期选项（$series）" >&2
    exit 1
  fi
done
echo "ALL PASS"
