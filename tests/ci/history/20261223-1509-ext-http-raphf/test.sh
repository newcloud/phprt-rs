#!/usr/bin/env bash
# PECL http / raphf 最小安装矩阵：PHP 7.4 只测 raphf；PHP 8.0～8.6 测 http（自动带入 raphf）。
# shared 与 --static 各跑一遍，并用 --disable-default-component all 清空默认组件。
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
LOG_DIR="${LOG_DIR:-/tmp/opencode/http-raphf-matrix-logs}"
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
  [ -x "$entry" ] || { echo "缺少入口 $entry" >&2; exit 1; }

  if [ "$comp" = http ]; then
    local php_cmd=("$entry")
    [ "$mode" = static ] && php_cmd+=(-n)
    "${php_cmd[@]}" -r '
      $ok = extension_loaded("raphf") && extension_loaded("http")
        && class_exists("http\\Client") && class_exists("http\\Url")
        && strlen(http\Encoding\Stream\Deflate::encode(str_repeat("abc", 100))) > 0;
      $c = new http\Client("curl");
      $u = (new http\Url("http://example.com/a?b=c"))->toString();
      if (!$ok || $u !== "http://example.com/a?b=c") { fwrite(STDERR, "http smoke failed\n"); exit(1); }
    ' >"$log-smoke.log" 2>&1
  else
    "$entry" -r '
      if (!extension_loaded("raphf")) { fwrite(STDERR, "raphf smoke failed\n"); exit(1); }
    ' >"$log-smoke.log" 2>&1
  fi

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

  python3 - "$root/.phprt/php-$series/state.json" "$comp" "$series" >>"$log-state.log" <<'PY'
import json, sys
state = json.load(open(sys.argv[1]))
comp, series = sys.argv[2], sys.argv[3]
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
}

SERIES_LIST="${SERIES:-7.4 8.0 8.1 8.2 8.3 8.4 8.5 8.6}"
for series in $SERIES_LIST; do
  comp=http
  [ "$series" = 7.4 ] && comp=raphf
  for mode in shared static; do
    root="$ROOT_BASE/http-raphf-$series-$mode"
    if [ "$series" = 8.5 ]; then
      [ "$mode" = shared ] && root="$ROOT_BASE/http-raphf-85"
      [ "$mode" = static ] && root="$ROOT_BASE/http-raphf-85-static"
    fi
    log="$LOG_DIR/$series-$mode"
    prepare_root "$root"
    static_args=()
    [ "$mode" = static ] && static_args+=(--static)
    echo "== php@$series $mode ($comp)"
    "$PHPRT" --root "$root" plan "php@$series" \
      --disable-default-component all --component "$comp" "${static_args[@]}" \
      >"$log-plan.log" 2>&1
    grep -q 'component:raphf' "$log-plan.log"
    if [ "$comp" = http ]; then
      grep -q 'component:http' "$log-plan.log"
    else
      ! grep -q 'component:http' "$log-plan.log"
    fi
    "$PHPRT" --root "$root" install "php@$series" \
      --disable-default-component all --component "$comp" "${static_args[@]}" \
      --no-refresh --offline >"$log-install.log" 2>&1
    check_install "$series" "$mode" "$root" "$comp"
    "$PHPRT" --root "$root" install "php@$series" \
      --disable-default-component all --component "$comp" "${static_args[@]}" \
      --no-refresh --offline >"$log-repeat.log" 2>&1
    grep -q '方案与本次一致' "$log-repeat.log"
  done
done

# 7.4 选择 http 必须在求解阶段拒绝。
if "$PHPRT" --root "$ROOT_BASE/http-raphf-7.4-shared" plan php@7.4 \
  --disable-default-component all --component http \
  >"$LOG_DIR/7.4-http-reject.log" 2>&1; then
  echo "php@7.4 应拒绝 http" >&2
  exit 1
fi

# 8.5 的 audit：只核对本批两个组件的选项没有未处理/过期项。
"$PHPRT" --root "$ROOT_BASE/http-raphf-85" audit php@8.5 \
  >"$LOG_DIR/audit-8.5.log" 2>&1 || true
if rg -n -A15 '^component:(http|raphf)$' "$LOG_DIR/audit-8.5.log" | grep -q '未处理'; then
  echo "audit 发现 http/raphf 未处理选项" >&2
  exit 1
fi
echo "ALL PASS"
