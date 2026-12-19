#!/usr/bin/env bash
# 多版本 PHP 安装回归：逐个系列做离线安装、默认模块/opcache 检查、添加/移除可选组件。
#
# 用法：
#   tests/php-series-smoke.sh 8.0 8.1       # 测试指定系列
#   SERIES="8.0 8.1" tests/php-series-smoke.sh
#   PHPRT=/path/to/phprt tests/php-series-smoke.sh 8.1   # 用现成二进制，避免 cargo 锁
#   OFFLINE=1 OPT_DIR=../phprtv3/.phprt/opt DOWNLOAD_DIR=../downloads \
#     tests/php-series-smoke.sh 8.0 8.1
#   COMPONENTS="yaml ssh2" tests/php-series-smoke.sh 8.0 8.1
#   KEEP=1 tests/php-series-smoke.sh 8.0     # 保留安装树，便于排查
#
# 不传系列时默认 SERIES="8.0 8.1"。

set -euo pipefail

REPO="$(cd "$(dirname "${BASH_SOURCE[0]}")/.." && pwd)"
SERIES_LIST=("$@")
if [ "${#SERIES_LIST[@]}" -eq 0 ]; then
  read -r -a SERIES_LIST <<<"${SERIES:-8.0 8.1}"
fi
COMPONENTS="${COMPONENTS:-yaml}"
OFFLINE="${OFFLINE:-0}"
KEEP="${KEEP:-0}"
ROOT_BASE="${ROOT_BASE:-${TMPDIR:-/tmp}/phprt-php-series-smoke-$$}"

if [ -n "${DOWNLOAD_DIR:-}" ]; then
  DOWNLOAD_DIR="$(cd "$DOWNLOAD_DIR" && pwd)"
elif [ -d "$REPO/../downloads" ]; then
  DOWNLOAD_DIR="$(cd "$REPO/../downloads" && pwd)"
fi

if [ -n "${PHPRT:-}" ]; then
  [ -x "$PHPRT" ] || { echo "PHPRT 不可执行：$PHPRT" >&2; exit 2; }
else
  PHPRT=""
fi

phprt() {
  if [ -n "$PHPRT" ]; then
    "$PHPRT" "$@"
  else
    ( cd "$REPO" && cargo run --release -q -- "$@" )
  fi
}

step() { printf '\n== %s\n' "$*"; }
fail() { echo "FAIL[$1]: $2" >&2; exit 1; }
# 先收完整输出再判断，避免 php -i 被 grep -q 提前关闭管道触发 SIGPIPE。
has_module() {
  local out
  out="$("$1" -m 2>/dev/null)" || return 1
  grep -qi "^$2\$" <<<"$out"
}

mkdir -p "$ROOT_BASE"
FAILED=()

for SERIES in "${SERIES_LIST[@]}"; do
  ROOT="$ROOT_BASE/$SERIES"
  rm -rf "$ROOT"
  mkdir -p "$ROOT"
  ln -s "$REPO/packages" "$ROOT/packages"
  ln -s "$REPO/bundles" "$ROOT/bundles"
  GLOBAL_ARGS=(--root "$ROOT")
  [ -n "$DOWNLOAD_DIR" ] && GLOBAL_ARGS+=(--download-dir "$DOWNLOAD_DIR")
  [ -n "${OPT_DIR:-}" ] && GLOBAL_ARGS+=(--opt-dir "$OPT_DIR")
  DOWNLOAD_ARGS=(--no-refresh)
  [ "$OFFLINE" = "1" ] && DOWNLOAD_ARGS+=(--offline)

  (
    set -e
    step "php@$SERIES：离线安装"
    phprt "${GLOBAL_ARGS[@]}" install "php@$SERIES" "${DOWNLOAD_ARGS[@]}"

    ENTRY="$ROOT/myphp-$SERIES"
    [ -x "$ENTRY" ] || fail "$SERIES" "入口不存在：$ENTRY"
    ENV_OUT="$("$ENTRY" --env)"
    PHP_BIN="$(sed -n 's/^PHP=//p' <<<"$ENV_OUT")"
    PHPRC="$(sed -n 's/^PHPRC=//p' <<<"$ENV_OUT")"
    [ -n "$PHP_BIN" ] && [ -n "$PHPRC" ] || fail "$SERIES" "解析入口 --env 失败"
    TREE="$(cd "$(dirname "$PHPRC")/.." && pwd)"

    "$ENTRY" -v | head -1 | grep -q "PHP $SERIES\." ||
      fail "$SERIES" "php -v 版本不符"

    for name in openssl curl libxml mbstring mysqli pdo_mysql pdo_sqlite \
      sodium sqlite3 zip zlib FFI "Zend OPcache"; do
      has_module "$ENTRY" "$name" || fail "$SERIES" "php -m 缺少 $name"
    done
    [ -f "$TREE/etc/conf.d/10-opcache.ini" ] ||
      fail "$SERIES" "缺少 10-opcache.ini"
    if ldd "$PHP_BIN" | grep -q 'libcrypt\.so'; then
      fail "$SERIES" "php 仍动态链接 libcrypt.so"
    fi

    for name in $COMPONENTS; do
      step "php@$SERIES：add $name"
      phprt "${GLOBAL_ARGS[@]}" add "php@$SERIES" "$name" --force "${DOWNLOAD_ARGS[@]}"
      has_module "$ENTRY" "$name" || fail "$SERIES" "add 后 php -m 缺少 $name"
      step "php@$SERIES：remove $name"
      phprt "${GLOBAL_ARGS[@]}" remove "php@$SERIES" "$name" --force "${DOWNLOAD_ARGS[@]}"
      if has_module "$ENTRY" "$name"; then
        fail "$SERIES" "remove 后 php -m 仍有 $name"
      fi
    done

    echo "PASS: php@$SERIES"
  ) || FAILED+=("$SERIES")

  if [ "$KEEP" != "1" ] && [[ " ${FAILED[*]:-} " != *" $SERIES "* ]]; then
    rm -rf "$ROOT"
  else
    echo "安装树：$ROOT" >&2
  fi
done

if [ "${#FAILED[@]}" -gt 0 ]; then
  echo "FAILED: ${FAILED[*]}" >&2
  exit 1
fi
echo "ALL PASS: ${SERIES_LIST[*]}"
