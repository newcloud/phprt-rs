#!/usr/bin/env bash
# 在 phprtv3 项目根用 --reset 重装 PHP 7.4～8.6，并对所有测试系列跑 --static。
#
# 默认直接使用仓库根（复用 .phprt、phprt.local.toml 里的构建/下载目录），
# 也支持 ROOT 指到独立项目根。
#
# 用法：
#   tests/ci/php-reset-install.sh                       # 7.4 8.0 8.1 8.2 8.3 8.4 8.5 8.6 + 全部 static
#   JOBS=4 tests/ci/php-reset-install.sh
#   SERIES="8.4 8.5 8.6" tests/ci/php-reset-install.sh
#   STATIC_SERIES="" tests/ci/php-reset-install.sh      # 不跑 --static
#   STATIC_SERIES=8.6 tests/ci/php-reset-install.sh      # 只跑部分系列 static
#   STATIC_SERIES="8.5 8.6" tests/ci/php-reset-install.sh
#   ROOT=/tmp/phprt-reset-test tests/ci/php-reset-install.sh
#   tests/ci/php-reset-install.sh 8.5 8.6               # 位置参数覆盖 SERIES
#
# 环境变量：
#   SERIES         默认 "7.4 8.0 8.1 8.2 8.3 8.4 8.5 8.6"
#   STATIC_SERIES  默认同 SERIES；空字符串表示不测 --static
#   JOBS           并发安装的系列数，默认 4
#   PARALLEL       每次 phprt install 的编译并发数，默认按 JOBS 均分 CPU
#   OFFLINE=1      传 --offline
#   NO_REFRESH=0   默认传 --no-refresh；设为 1 不传
#   PHPRT          指定现成 phprt 二进制；默认先 cargo build --release
#   ROOT           项目根；默认仓库根
#   DOWNLOAD_DIR   下载缓存目录；默认自动找仓库旁边的 downloads
#   LOG_DIR        日志目录；默认 /tmp/opencode/php-reset-install-<时间戳>
#
# 同一 build-dir 下的不同产品系列由 phprt 的产品锁 / dep 锁保护，可以并发。
# 同一系列（例如普通 --reset 后紧接 --static）在本脚本里顺序执行，避免抢同一把锁。

set -euo pipefail

REPO="$(cd "$(dirname "${BASH_SOURCE[0]}")/../.." && pwd)"
ROOT="${ROOT:-$REPO}"
ROOT="${ROOT%/}"
if [ "$ROOT" != "$REPO" ]; then
  mkdir -p "$ROOT"
  [ -e "$ROOT/packages" ] || ln -s "$REPO/packages" "$ROOT/packages"
  [ -e "$ROOT/bundles" ] || ln -s "$REPO/bundles" "$ROOT/bundles"
fi

SERIES_LIST=("$@")
if [ "${#SERIES_LIST[@]}" -eq 0 ]; then
  read -r -a SERIES_LIST <<<"${SERIES:-7.4 8.0 8.1 8.2 8.3 8.4 8.5 8.6}"
fi
if [ "${#SERIES_LIST[@]}" -eq 0 ]; then
  echo "SERIES 为空" >&2
  exit 2
fi

if [ "${STATIC_SERIES+x}" = x ]; then
  read -r -a STATIC_LIST <<<"$STATIC_SERIES"
else
  STATIC_LIST=("${SERIES_LIST[@]}")
fi
JOBS="${JOBS:-4}"
if ! [[ "$JOBS" =~ ^[1-9][0-9]*$ ]]; then
  echo "JOBS 必须是正整数：$JOBS" >&2
  exit 2
fi
NPROC="$(nproc)"
if [ -z "${PARALLEL:-}" ]; then
  PARALLEL=$(( (NPROC + JOBS - 1) / JOBS ))
  [ "$PARALLEL" -ge 1 ] || PARALLEL=1
fi
if ! [[ "$PARALLEL" =~ ^[1-9][0-9]*$ ]]; then
  echo "PARALLEL 必须是正整数：$PARALLEL" >&2
  exit 2
fi

OFFLINE="${OFFLINE:-0}"
NO_REFRESH="${NO_REFRESH:-0}"

if [ -n "${DOWNLOAD_DIR:-}" ]; then
  DOWNLOAD_DIR="$(cd "$DOWNLOAD_DIR" && pwd)"
elif [ -d "$REPO/../downloads" ]; then
  DOWNLOAD_DIR="$(cd "$REPO/../downloads" && pwd)"
fi

if [ -n "${PHPRT:-}" ]; then
  [ -x "$PHPRT" ] || { echo "PHPRT 不可执行：$PHPRT" >&2; exit 2; }
else
  ( cd "$REPO" && cargo build --release -q )
  TARGET_DIR="$(cd "$REPO" && cargo metadata --format-version 1 --no-deps |
    python3 -c 'import json, sys; print(json.load(sys.stdin)["target_directory"])')"
  PHPRT="$TARGET_DIR/release/phprt"
  [ -x "$PHPRT" ] || { echo "找不到 phprt 二进制：$PHPRT" >&2; exit 2; }
fi

LOG_DIR="${LOG_DIR:-/tmp/opencode/php-reset-install-$(date +%Y%m%d-%H%M%S)}"
mkdir -p "$LOG_DIR"

GLOBAL_ARGS=(--root "$ROOT")
[ -n "${DOWNLOAD_DIR:-}" ] && GLOBAL_ARGS+=(--download-dir "$DOWNLOAD_DIR")

step() { printf '\n== %s\n' "$*"; }
fail() { echo "FAIL[$1]: $2" >&2; exit 1; }

has_module() {
  local out
  out="$("$1" -m 2>/dev/null)" || return 1
  grep -qi "^${3:-$2}\$" <<<"$out"
}

verify_install() {
  local series="$1" mode="$2"
  local entry="$ROOT/myphp-$series"
  [ -x "$entry" ] || fail "$series" "入口不存在：$entry"

  local env_out php_bin phprc tree version mods mods_n
  env_out="$("$entry" --env)"
  php_bin="$(sed -n 's/^PHP=//p' <<<"$env_out")"
  phprc="$(sed -n 's/^PHPRC=//p' <<<"$env_out")"
  [ -n "$php_bin" ] && [ -n "$phprc" ] || fail "$series" "入口 --env 解析失败"
  [ -x "$php_bin" ] || fail "$series" "PHP 二进制不存在：$php_bin"
  tree="$(cd "$(dirname "$phprc")/.." && pwd)"

  version="$("$entry" -v 2>/dev/null)" || fail "$series" "php -v 失败"
  grep -q "^PHP $series\\." <<<"$version" || fail "$series" "版本不符：$(sed -n '1p' <<<"$version")"

  mods="$("$entry" -m 2>/dev/null)" || fail "$series" "php -m 失败"
  local default_modules=(
    openssl curl libxml mbstring mysqli pdo_mysql pdo_sqlite
    sodium sqlite3 zip zlib FFI "Zend OPcache"
    bcmath calendar ctype exif fileinfo iconv Phar posix tokenizer pdo session
  )
  local name
  for name in "${default_modules[@]}"; do
    grep -qi "^${name}\$" <<<"$mods" || fail "$series" "php -m 缺少 $name"
  done

  # 这些默认 Recipe 组件会 static 编入 PHP，应出现在 php -n -m 中。
  mods_n="$("$entry" -n -m 2>/dev/null)" || fail "$series" "php -n -m 失败"
  for name in bcmath calendar ctype exif fileinfo iconv Phar posix tokenizer pdo session; do
    grep -qi "^${name}\$" <<<"$mods_n" || fail "$series" "php -n -m 缺少静态模块 $name"
  done

  "$entry" -r '
    exit(
      function_exists("bcadd") &&
      function_exists("ctype_digit") &&
      function_exists("iconv") &&
      function_exists("token_get_all") &&
      function_exists("posix_getpid") &&
      class_exists("Phar") &&
      class_exists("finfo") &&
      class_exists("PDO") &&
      function_exists("session_start") &&
      function_exists("exif_imagetype")
        ? 0 : 1
    );
  ' || fail "$series" "扩展函数检查失败"

  # 8.5 起 opcache 由上游强制静态编入，不再需要独立的 10-opcache.ini。
  case "$series" in
    7.4|8.0|8.1|8.2|8.3|8.4)
      [ -f "$tree/etc/conf.d/10-opcache.ini" ] || fail "$series" "缺少 10-opcache.ini"
      ;;
  esac

  python3 - "$ROOT/.phprt/php-$series/state.json" "$ROOT/bundles/product/php/php@$series.toml" \
    "$series" "$mode" <<'PY'
import json, sys, tomllib

state = json.load(open(sys.argv[1]))
bundle = tomllib.load(open(sys.argv[2], "rb"))
series, mode = sys.argv[3], sys.argv[4]
default = set(bundle.get("default_components", {}))
components = state.get("components", {})
keys = set(components)
if keys != default:
    missing = sorted(default - keys)
    extra = sorted(keys - default)
    raise SystemExit(f"reset 后组件集合不等于默认集合: missing={missing} extra={extra}")
if not str(state.get("installed_version", "")).startswith(series + "."):
    raise SystemExit(f"state 版本不符: {state.get('installed_version')}")
for name in [
    "bcmath", "calendar", "ctype", "exif", "fileinfo",
    "iconv", "phar", "posix", "tokenizer", "pdo", "session",
]:
    item = components.get(name, {})
    if item.get("mode") != "static" or not item.get("installed"):
        raise SystemExit(f"{name} state 不是已安装 static: {item}")
if mode == "shared":
    if state.get("default_static"):
        raise SystemExit(f"--reset 后不应保留 default_static: {state.get('default_static')}")
else:
    if state.get("default_static") is not True:
        raise SystemExit(f"--static 后 default_static 不是 true: {state.get('default_static')}")
PY

  if [ "$mode" = "static" ]; then
    local ldd_out
    ldd_out="$(ldd "$php_bin" 2>/dev/null || true)"
    local pat
    for pat in 'libssl\.so' 'libcrypto\.so' 'libcurl\.so' 'libxml2\.so' \
      'libsqlite3\.so' 'libsodium\.so' 'libz\.so' 'libzip\.so'; do
      if grep -Eq "$pat" <<<"$ldd_out"; then
        fail "$series" "--static 后仍动态链接 $pat"
      fi
    done
  fi
}

install_one() {
  local series="$1" mode="$2"
  local args=("php@$series" --reset --ui plain --parallel "$PARALLEL")
  [ "$NO_REFRESH" != "1" ] && args+=(--no-refresh)
  [ "$OFFLINE" = "1" ] && args+=(--offline)
  [ "$mode" = "static" ] && args+=(--static)
  step "install $mode: php@$series"
  "$PHPRT" "${GLOBAL_ARGS[@]}" install "${args[@]}"
  step "verify $mode: php@$series"
  verify_install "$series" "$mode"
}

start_job() {
  local tag="$1"; shift
  local rc
  if ( set -euo pipefail; "$@" ) >"$LOG_DIR/$tag.log" 2>&1; then
    rc=0
  else
    rc=$?
  fi
  printf '%s\n' "$rc" >"$LOG_DIR/$tag.rc"
  if [ "$rc" -eq 0 ]; then
    echo "PASS $tag ($LOG_DIR/$tag.log)"
  else
    echo "FAIL $tag rc=$rc ($LOG_DIR/$tag.log)"
  fi
}

wait_for_slot() {
  while [ "$(jobs -rp | wc -l)" -ge "$JOBS" ]; do
    wait -n || true
  done
}

run_batch() {
  local mode="$1"; shift
  local series tag
  local -a pending=("$@")
  for series in "${pending[@]}"; do
    tag="$mode-$series"
    wait_for_slot
    start_job "$tag" install_one "$series" "$mode" &
  done
  wait || true
}

FAILED=()
check_results() {
  local mode="$1"; shift
  local series tag rc
  for series in "$@"; do
    tag="$mode-$series"
    rc="$(cat "$LOG_DIR/$tag.rc" 2>/dev/null || echo 1)"
    if [ "$rc" != "0" ]; then
      FAILED+=("$tag")
    fi
  done
}

echo "phprt: $PHPRT"
echo "root:  $ROOT"
echo "logs:  $LOG_DIR"
echo "jobs:  $JOBS (parallel=$PARALLEL)"
echo "series: ${SERIES_LIST[*]}"
[ "${#STATIC_LIST[@]}" -gt 0 ] && echo "static: ${STATIC_LIST[*]}" || echo "static: (disabled)"

run_batch reset "${SERIES_LIST[@]}"
check_results reset "${SERIES_LIST[@]}"

if [ "${#STATIC_LIST[@]}" -gt 0 ]; then
  run_batch static "${STATIC_LIST[@]}"
  check_results static "${STATIC_LIST[@]}"
fi

if [ "${#FAILED[@]}" -gt 0 ]; then
  echo >&2
  echo "FAILED: ${FAILED[*]}" >&2
  for tag in "${FAILED[@]}"; do
    echo "---- $tag ($LOG_DIR/$tag.log) ----" >&2
    tail -n 60 "$LOG_DIR/$tag.log" >&2 || true
  done
  exit 1
fi

echo
echo "ALL PASS: reset ${SERIES_LIST[*]}"
[ "${#STATIC_LIST[@]}" -gt 0 ] && echo "ALL PASS: static ${STATIC_LIST[*]}"
