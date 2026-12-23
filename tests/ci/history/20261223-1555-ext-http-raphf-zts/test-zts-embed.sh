#!/usr/bin/env bash
# php-zts-embed@8.6 最小安装：http 自动带入 raphf，shared 与 --static 及 PHP 烟测。
set -euo pipefail

HERE="$(cd "$(dirname "${BASH_SOURCE[0]}")" && pwd)"
REPO="$(cd "$HERE/../../../.." && pwd)"
cd "$REPO"
PHPRT="${PHPRT:-$HOME/.cargo/target/release/phprt}"
[ -x "$PHPRT" ] || { echo "找不到 phprt：$PHPRT" >&2; exit 2; }
DOWNLOADS="${DOWNLOADS:-/home/z/testphp/downloads}"
BUILD_DIR="${BUILD_DIR:-/home/z/testphp/build}"
OPT_DIR="${OPT_DIR:-/tmp/opencode/http-opt}"
ROOT_BASE="${ROOT_BASE:-/tmp/opencode}"
LOG_DIR="${LOG_DIR:-/tmp/opencode/http-raphf-zts-embed-logs}"
mkdir -p "$LOG_DIR"

for mode in shared static; do
  root="$ROOT_BASE/http-raphf-zts-embed-8.6-$mode"
  log="$LOG_DIR/$mode"
  mkdir -p "$root"
  rm -rf "$root/.phprt"
  ln -sfn "$REPO/packages" "$root/packages"
  ln -sfn "$REPO/bundles" "$root/bundles"
  cat >"$root/phprt.toml" <<EOF
download_dir = "$DOWNLOADS"
local_build_dir = "$BUILD_DIR"
opt_dir = "$OPT_DIR"
parallel = 16
enable_github_proxy_download = "enable"
EOF
  static_args=()
  [ "$mode" = static ] && static_args+=(--static)
  echo "== php-zts-embed@8.6 $mode"
  "$PHPRT" --root "$root" plan php-zts-embed@8.6 \
    --disable-default-component all --component http "${static_args[@]}" \
    >"$log-plan.log" 2>&1
  grep -q 'component:raphf' "$log-plan.log"
  grep -q 'component:http' "$log-plan.log"
  "$PHPRT" --root "$root" install php-zts-embed@8.6 \
    --disable-default-component all --component http "${static_args[@]}" \
    --no-refresh --offline >"$log-install.log" 2>&1

  entry="$root/myphp-zts-8.6"
  [ -x "$entry" ] || { echo "缺少入口 $entry" >&2; exit 1; }
  version_info="$("$entry" -v 2>&1)"
  grep -q 'ZTS' <<<"$version_info" || { echo "不是 ZTS" >&2; printf '%s\n' "$version_info" >&2; exit 1; }
  tree="$(cd "$root"/.phprt/php-zts-embed-8.6.* && pwd)"
  [ -f "$tree/lib/libphp.so" ] || { echo "缺少 libphp.so" >&2; exit 1; }
  conf="$tree/etc/conf.d"
  if [ "$mode" = shared ]; then
    [ -f "$conf/20-raphf.ini" ] || { echo "缺少 20-raphf.ini" >&2; exit 1; }
    [ -f "$conf/21-http.ini" ] || { echo "缺少 21-http.ini" >&2; exit 1; }
  else
    [ ! -f "$conf/20-raphf.ini" ] || { echo "static 不应写 20-raphf.ini" >&2; exit 1; }
    [ ! -f "$conf/21-http.ini" ] || { echo "static 不应写 21-http.ini" >&2; exit 1; }
  fi

  python3 - "$root/.phprt/php-zts-embed-8.6/state.json" <<'PY'
import json, sys
state = json.load(open(sys.argv[1]))
assert state.get("thread_safety") == "zts", state.get("thread_safety")
components = state["components"]
assert list(components) == ["http"], components
assert all(item.get("installed") for item in components.values()), components
PY

  docroot="$root/http-docroot"
  mkdir -p "$docroot"
  printf '<?php echo "hello-from-local-server";' >"$docroot/index.php"
  port=$([ "$mode" = shared ] && echo 25201 || echo 25202)
  "$entry" -n -S "127.0.0.1:$port" -t "$docroot" >"$log-server.log" 2>&1 &
  server_pid=$!
  for _ in $(seq 1 50); do
    if (exec 3<>/dev/tcp/127.0.0.1/$port) 2>/dev/null; then
      exec 3>&-
      break
    fi
    sleep 0.1
  done
  php_cmd=("$entry")
  [ "$mode" = static ] && php_cmd+=(-n)
  rc=0
  SMOKE_HTTP=1 SMOKE_URL="http://127.0.0.1:$port" \
    "${php_cmd[@]}" "$HERE/smoke.php" >"$log-smoke.log" 2>&1 || rc=$?
  kill "$server_pid" 2>/dev/null || true
  wait "$server_pid" 2>/dev/null || true
  [ "$rc" -eq 0 ] || { echo "PHP 烟测失败：$log-smoke.log" >&2; cat "$log-smoke.log" >&2; exit 1; }
done
echo "ZTS EMBED ALL PASS"
