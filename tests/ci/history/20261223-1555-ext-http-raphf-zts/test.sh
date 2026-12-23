#!/usr/bin/env bash
# PECL http / raphf 的 ZTS 最小安装矩阵：PHP 7.4 只测 raphf；8.0～8.6 测 http（自动带入 raphf）。
# shared 与 --static 各跑一遍，并用 PHP 代码跑扩展功能烟测。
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
LOG_DIR="${LOG_DIR:-/tmp/opencode/http-raphf-zts-logs}"
mkdir -p "$LOG_DIR"

prepare_root() {
  local root="$1"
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
}

check_install() {
  local series="$1" mode="$2" root="$3" comp="$4"
  local entry="$root/myphp-$series"
  local log="$LOG_DIR/$series-$mode"
  local smoke="$HERE/smoke.php"
  [ -x "$entry" ] || { echo "缺少入口 $entry" >&2; exit 1; }
  local version_info ini_info
  version_info="$("$entry" -v 2>&1)"
  grep -q 'ZTS' <<<"$version_info" || { echo "php@$series $mode 不是 ZTS" >&2; printf '%s\n' "$version_info" >&2; exit 1; }
  ini_info="$("$entry" -i 2>/dev/null)"
  grep -q '^Thread Safety => enabled' <<<"$ini_info" || { echo "Thread Safety 未开启" >&2; exit 1; }

  local php_cmd=("$entry")
  [ "$mode" = static ] && php_cmd+=(-n)
  local base_url=""
  local server_pid=""
  if [ "$comp" = http ]; then
    local docroot="$root/http-docroot"
    mkdir -p "$docroot"
    printf '<?php echo "hello-from-local-server";' >"$docroot/index.php"
    local port=$((20000 + (RANDOM % 20000)))
    base_url="http://127.0.0.1:$port"
    "$entry" -n -S "127.0.0.1:$port" -t "$docroot" >"$log-server.log" 2>&1 &
    server_pid=$!
    local i
    for i in $(seq 1 50); do
      if (exec 3<>/dev/tcp/127.0.0.1/$port) 2>/dev/null; then
        exec 3>&-
        break
      fi
      sleep 0.1
    done
  fi
  local rc=0
  SMOKE_HTTP=$([ "$comp" = http ] && echo 1 || echo 0) \
  SMOKE_URL="$base_url" \
    "${php_cmd[@]}" "$smoke" >"$log-smoke.log" 2>&1 || rc=$?
  if [ -n "$server_pid" ]; then
    kill "$server_pid" 2>/dev/null || true
    wait "$server_pid" 2>/dev/null || true
  fi
  [ "$rc" -eq 0 ] || { echo "PHP 烟测失败：$log-smoke.log" >&2; cat "$log-smoke.log" >&2; exit 1; }

  local tree conf bin
  tree="$(cd "$root"/.phprt/php-"$series".* && pwd)"
  conf="$tree/etc/conf.d"
  if [ "$mode" = shared ]; then
    [ -f "$conf/20-raphf.ini" ] || { echo "缺少 20-raphf.ini" >&2; exit 1; }
    if [ "$comp" = http ]; then
      [ -f "$conf/21-http.ini" ] || { echo "缺少 21-http.ini" >&2; exit 1; }
    fi
  else
    [ ! -f "$conf/20-raphf.ini" ] || { echo "static 不应写 20-raphf.ini" >&2; exit 1; }
    [ ! -f "$conf/21-http.ini" ] || { echo "static 不应写 21-http.ini" >&2; exit 1; }
    bin="$(sed -n 's/^PHP=//p' <("$entry" --env))"
    if ldd "$bin" 2>/dev/null | grep -Eq 'libcurl|libz\.so|libbrotli|libssl|libcrypto'; then
      echo "static 仍动态链接树内库：$bin" >&2
      ldd "$bin" >&2 || true
      exit 1
    fi
  fi

  python3 - "$root/.phprt/php-$series/state.json" "$comp" "$series" <<'PY'
import json, sys
state = json.load(open(sys.argv[1]))
comp, series = sys.argv[2], sys.argv[3]
assert state.get("thread_safety") == "zts", state.get("thread_safety")
components = state["components"]
assert list(components) == [comp], (comp, components)
assert "raphf" not in components or comp == "raphf", components
assert all(item.get("installed") for item in components.values()), components
PY

  local scheme
  scheme="$("$PHPRT" --root "$root" scheme "php@$series")"
  case "$scheme" in
    *"'$comp"*) ;;
    *) echo "scheme 缺少显式组件 $comp：$scheme" >&2; exit 1 ;;
  esac
  if [ "$comp" = http ] && [[ "$scheme" == *"raphf"* ]]; then
    echo "scheme 不应把隐式 raphf 写成显式组件：$scheme" >&2
    exit 1
  fi
  case "$scheme" in
    *"--thread-safety zts"*) ;;
    *) echo "scheme 缺少 --thread-safety zts：$scheme" >&2; exit 1 ;;
  esac
}

SERIES_LIST="${SERIES:-7.4 8.0 8.1 8.2 8.3 8.4 8.5 8.6}"
for series in $SERIES_LIST; do
  comp=http
  [ "$series" = 7.4 ] && comp=raphf
  for mode in shared static; do
    root="$ROOT_BASE/http-raphf-zts-$series-$mode"
    log="$LOG_DIR/$series-$mode"
    prepare_root "$root"
    static_args=()
    [ "$mode" = static ] && static_args+=(--static)
    echo "== php@$series zts $mode ($comp)"
    "$PHPRT" --root "$root" plan "php@$series" --thread-safety zts \
      --disable-default-component all --component "$comp" "${static_args[@]}" \
      >"$log-plan.log" 2>&1
    grep -q 'component:raphf' "$log-plan.log"
    if [ "$comp" = http ]; then
      grep -q 'component:http' "$log-plan.log"
    else
      ! grep -q 'component:http' "$log-plan.log"
    fi
    "$PHPRT" --root "$root" install "php@$series" --thread-safety zts \
      --disable-default-component all --component "$comp" "${static_args[@]}" \
      --no-refresh --offline >"$log-install.log" 2>&1
    check_install "$series" "$mode" "$root" "$comp"
  done
done
echo "ZTS ALL PASS"
