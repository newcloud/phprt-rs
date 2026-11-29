#!/usr/bin/env bash
# 多版本 PHP 回归：本次 domain 改动（--sapi / --thread-safety）在
# install → add → remove → add → install 全流程里的表现。
#
# 每个系列跑同一套流程，参数和扩展按系列取值（都从 recipe 现查过）：
#
#   install   指定 --sapi（含 fpm 的 user/group 配置、8.6 的 embed）、
#             指定 --thread-safety（zts 在 7.4 是 --enable-maintainer-zts）、
#             指定 --dep 依赖线
#   add       指定扩展版本线（version:），shared 方式
#   remove    移出并确认产物、ini、state 都清掉
#   add       同一扩展再装一次（remove 之后重建）
#   add       gd=feature:[jpeg,webp]：扩展自己的 feature + 依赖库
#   install   方案与本次一致时应报“没有改动”，不重编
#
# 用法：
#   tests/ci/history/20261129-1739-multiversion-domain/test.sh
#   SERIES="8.6 8.1" ...    # 只跑指定系列
#   KEEP=1 ...              # 保留安装树，便于排查
#   ROOT=/tmp/xxx ...       # 指定空目录；多个系列共用，依赖只编一次
#   REUSE=1 ROOT=/tmp/xxx ...  # 在已有 ROOT 上续跑（调脚本时用，不重编已完成的节点）
#   OFFLINE=1 ...           # 只用下载缓存（本脚本用到的源码都在缓存里）
#   DOWNLOAD_DIR=/path ...
#
# 下载缓存默认取仓库旁边的 downloads（存在时）。

set -euo pipefail

REPO="$(cd "$(dirname "${BASH_SOURCE[0]}")/../../../.." && pwd)"
SERIES_LIST="${SERIES:-8.6 8.5 8.1 8.0 7.4}"
KEEP="${KEEP:-0}"
GD_SPEC="gd=feature:[jpeg,webp],mode:shared"

if [ -n "${ROOT:-}" ]; then
  mkdir -p "$ROOT"
  if [ -n "$(ls -A "$ROOT")" ] && [ "${REUSE:-0}" != "1" ]; then
    echo "ROOT 不是空目录：$ROOT（续跑请加 REUSE=1）" >&2
    exit 2
  fi
  CREATED=0
else
  ROOT="$(mktemp -d "${TMPDIR:-/tmp}/phprt-multiversion-XXXXXX")"
  CREATED=1
fi

DOWNLOAD_DIR="${DOWNLOAD_DIR:-}"
if [ -z "$DOWNLOAD_DIR" ] && [ -d "$REPO/../downloads" ]; then
  DOWNLOAD_DIR="$(cd "$REPO/../downloads" && pwd)"
fi

GLOBAL_ARGS=(--root "$ROOT" --recipes "$REPO/recipes")
[ -n "$DOWNLOAD_DIR" ] && GLOBAL_ARGS+=(--download-dir "$DOWNLOAD_DIR")
DOWNLOAD_ARGS=(--no-refresh)
[ "${OFFLINE:-0}" = "1" ] && DOWNLOAD_ARGS+=(--offline)

phprt() {
  ( cd "$REPO" && cargo run --release -q -- "${GLOBAL_ARGS[@]}" "$@" )
}

cleanup() {
  local rc=$?
  if [ "$rc" -eq 0 ] && [ "$CREATED" = "1" ] && [ "$KEEP" != "1" ]; then
    rm -rf "$ROOT"
  else
    echo "安装树：$ROOT" >&2
  fi
}
trap cleanup EXIT

step() { printf '\n== %s\n' "$*"; }
fail() { echo "FAIL: $*" >&2; exit 1; }
ok() { printf '   ok  %s\n' "$*"; }

# 读 state.json 的点路径；不存在时打印 null。
state_get() {
  python3 - "$1" "$2" <<'PY'
import json, sys
with open(sys.argv[1]) as f:
    cur = json.load(f)
for part in sys.argv[2].split("."):
    if part == "":
        continue
    try:
        cur = cur[int(part)] if isinstance(cur, list) else cur[part]
    except (KeyError, IndexError, TypeError):
        print("null")
        sys.exit(0)
print(cur if isinstance(cur, str) else json.dumps(cur, ensure_ascii=False, sort_keys=True))
PY
}

# 先收完整输出再 grep：php -i / -m 输出较大，grep -q 提前退出会让 php 收到
# SIGPIPE，配合 pipefail 把成功的检查判成失败。
php_r() {
  local out
  out="$("$ENTRY" -r "$1")" || fail "php -r 失败：$1"
  printf '%s' "$out"
}

assert_eq() { # 描述 期望 实际
  [ "$2" = "$3" ] || fail "$1：期望 [$2]，实际 [$3]"
  ok "$1 = $3"
}

assert_has() { # 描述 文本 子串
  grep -qF -- "$3" <<<"$2" || fail "$1：输出里没有 [$3]"
  ok "$1 含 $3"
}

assert_lacks() { # 描述 文本 子串
  if grep -qF -- "$3" <<<"$2"; then
    fail "$1：输出里不应该有 [$3]"
  fi
  ok "$1 不含 $3"
}

# 进入某个系列的安装树
enter() {
  local S=$1
  ENTRY="$ROOT/myphp-$S"
  [ -x "$ENTRY" ] || fail "入口不存在：$ENTRY"
  local env_out php_bin phprc
  env_out="$("$ENTRY" --env)" || fail "入口 --env 失败：$ENTRY"
  php_bin="$(sed -n 's/^PHP=//p' <<<"$env_out")"
  phprc="$(sed -n 's/^PHPRC=//p' <<<"$env_out")"
  ext_dir="$(sed -n 's/^EXT_DIR=//p' <<<"$env_out")"
  [ -n "$php_bin" ] && [ -n "$phprc" ] || fail "解析入口 --env 失败"
  PHP_BIN="$php_bin"
  EXT_DIR="$ext_dir"
  TREE="$(cd "$(dirname "$phprc")/.." && pwd)"
  STATE="$ROOT/.phprt/php-$S/state.json"
  [ -f "$STATE" ] || fail "state 不存在：$STATE"
}

sapi_state_keys() {
  state_get "$STATE" sections.sapi |
    python3 -c 'import json,sys; print(",".join(sorted(json.load(sys.stdin))))'
}

comp_versions() {
  state_get "$STATE" components |
    python3 -c 'import json,sys; d=json.load(sys.stdin); print(",".join(sorted(d)))'
}

# install / add / remove 的实际参数与断言
run_series() {
  local S=$1
  local SAPI SAPI_EXPECT TS DEP_NAME DEP_LINE
  local EXT EXT_LINE EXT_PATCH EXT_FN
  local FPM_USER="" HAS_FPM=0 ZTS_FLAG="" ZTS_EXPECT=0 EMBED=0

  case "$S" in
    8.6)
      SAPI="cli,fpm,embed"; SAPI_EXPECT="cli,embed,fpm"; TS=nts
      DEP_NAME=openssl; DEP_LINE=3.5
      EXT=ssh2; EXT_LINE=1.6; EXT_PATCH=1.6.1
      EXT_FN='ssh2_connect'; EMBED=1; HAS_FPM=1
      ;;
    8.5)
      SAPI="cli,fpm=user:www-data,group:www-data"; SAPI_EXPECT="cli,fpm"; TS=nts
      DEP_NAME=libcurl; DEP_LINE=8.23
      EXT=swoole; EXT_LINE=6.2; EXT_PATCH=6.2.6
      EXT_FN='Swoole\\Coroutine'; FPM_USER=www-data; HAS_FPM=1
      ;;
    8.1)
      SAPI="cli"; SAPI_EXPECT="cli"; TS=zts
      DEP_NAME=openssl; DEP_LINE=3.0
      EXT=xdebug; EXT_LINE=3.5; EXT_PATCH=3.5.3
      EXT_FN='xdebug_info'
      ;;
    8.0)
      SAPI="cli,fpm"; SAPI_EXPECT="cli,fpm"; TS=nts
      DEP_NAME=libcurl; DEP_LINE=7.88; HAS_FPM=1
      EXT=swoole; EXT_LINE=5.1; EXT_PATCH=5.1.8
      EXT_FN='Swoole\\Coroutine'
      ;;
    7.4)
      SAPI="cli"; SAPI_EXPECT="cli"; TS=zts
      DEP_NAME=libcurl; DEP_LINE=7.88
      EXT=xdebug; EXT_LINE=3.1; EXT_PATCH=3.1.6
      EXT_FN='xdebug_info'
      ;;
    *)
      fail "没有为 php@$S 配置参数"
      ;;
  esac

  if [ "$TS" = "zts" ]; then
    ZTS_EXPECT=1
    if [ "$S" = "7.4" ]; then
      ZTS_FLAG="--enable-maintainer-zts"
    else
      ZTS_FLAG="--enable-zts"
    fi
  fi

  # ---- 1. install：指定参数 ----
  step "[$S] install：--sapi $SAPI --thread-safety $TS --dep $DEP_NAME=$DEP_LINE"
  phprt install "php@$S" \
    --sapi "$SAPI" --thread-safety "$TS" --dep "$DEP_NAME=$DEP_LINE" \
    "${DOWNLOAD_ARGS[@]}"
  enter "$S"

  local ver info
  ver="$("$ENTRY" -v 2>&1 | head -1)"
  assert_has "[$S] 版本" "$ver" "PHP $S."
  if [ "$ZTS_EXPECT" = "1" ]; then
    assert_eq "[$S] PHP_ZTS" 1 "$(php_r 'echo PHP_ZTS ? 1 : 0;')"
    case "$EXT_DIR" in
      *-zts-*) ok "[$S] 扩展目录带 zts：$(basename "$EXT_DIR")" ;;
      *) fail "[$S] 扩展目录不是 zts：$EXT_DIR" ;;
    esac
  else
    assert_eq "[$S] PHP_ZTS" 0 "$(php_r 'echo PHP_ZTS ? 1 : 0;')"
    case "$EXT_DIR" in
      *-non-zts-*) ok "[$S] 扩展目录带 non-zts：$(basename "$EXT_DIR")" ;;
      *) fail "[$S] 扩展目录不是 non-zts：$EXT_DIR" ;;
    esac
  fi

  info="$("$PHP_BIN" -i 2>/dev/null)"
  assert_has "[$S] configure" "$info" "'--enable-cli'"
  if [ "$ZTS_FLAG" = "" ]; then
    assert_lacks "[$S] configure" "$info" "--enable-zts"
    assert_lacks "[$S] configure" "$info" "--enable-maintainer-zts"
  else
    assert_has "[$S] configure" "$info" "'$ZTS_FLAG'"
  fi
  if [ "$HAS_FPM" = "0" ]; then
    assert_lacks "[$S] configure" "$info" "'--enable-fpm'"
  else
    assert_has "[$S] configure" "$info" "'--enable-fpm'"
    if [ "$FPM_USER" != "" ]; then
      assert_has "[$S] configure" "$info" "'--with-fpm-user=$FPM_USER'"
      assert_has "[$S] configure" "$info" "'--with-fpm-group=$FPM_USER'"
    fi
    "$TREE/sbin/php-fpm" -v >/dev/null || fail "[$S] php-fpm -v 失败"
    ok "[$S] php-fpm 可执行"
  fi
  if [ "$EMBED" = "1" ]; then
    [ -f "$TREE/lib/libphp.so" ] || fail "[$S] 缺少 lib/libphp.so"
    readelf -d "$TREE/lib/libphp.so" | grep -q 'ORIGIN/phprt' ||
      fail "[$S] lib/libphp.so 的 RPATH 不是 \$ORIGIN/phprt"
    [ "$(ldd "$TREE/lib/libphp.so" 2>&1 | grep -c 'not found' || true)" = "0" ] ||
      fail "[$S] lib/libphp.so 有缺失的库"
    assert_has "[$S] configure" "$info" "'--enable-embed'"
    ok "[$S] libphp.so RPATH / ldd 正常"
  fi

  assert_eq "[$S] state sapi" "$SAPI_EXPECT" "$(sapi_state_keys)"
  assert_eq "[$S] state thread_safety" "$TS" "$(state_get "$STATE" thread_safety)"
  assert_eq "[$S] state 依赖线 $DEP_NAME" "$DEP_LINE" \
    "$(state_get "$STATE" deps.$DEP_NAME.line)"
  assert_eq "[$S] state 命令行绑定 $DEP_NAME" "$DEP_LINE" \
    "$(state_get "$STATE" bindings.$DEP_NAME)"
  if [ "$FPM_USER" != "" ]; then
    assert_eq "[$S] state fpm 配置" "$FPM_USER" \
      "$(state_get "$STATE" sections.sapi.fpm.user)"
  fi
  for m in curl openssl mbstring sockets; do
    php_r "exit(extension_loaded('$m') ? 0 : 1);" >/dev/null ||
      fail "[$S] 默认模块 $m 没加载"
  done
  ok "[$S] 默认模块 curl/openssl/mbstring/sockets 都在"

  # ---- 2. add：指定扩展版本 ----
  step "[$S] add $EXT=version:$EXT_LINE,mode:shared"
  phprt add "php@$S" "$EXT=version:$EXT_LINE,mode:shared" "${DOWNLOAD_ARGS[@]}"

  local check_added
  check_added() {
    local tag=$1
    compgen -G "$TREE/lib/php/extensions/*/$EXT.so" >/dev/null ||
      fail "[$S] $tag：缺少 $EXT.so"
    php_r "exit(extension_loaded('$EXT') ? 0 : 1);" >/dev/null ||
      fail "[$S] $tag：php 里没有 $EXT"
    "$PHP_BIN" -n -r "exit(extension_loaded('$EXT') ? 1 : 0);" ||
      fail "[$S] $tag：$EXT 在 php -n 里也加载，不是动态库"
    php_r "exit(function_exists('$EXT_FN') || class_exists('$EXT_FN') ? 0 : 1);" \
      >/dev/null || fail "[$S] $tag：$EXT 的 $EXT_FN 不可用"
    assert_eq "[$S] $tag state 版本 $EXT" "$EXT_PATCH" \
      "$(state_get "$STATE" components.$EXT.version)"
    assert_eq "[$S] $tag state 方式 $EXT" "shared" \
      "$(state_get "$STATE" components.$EXT.mode)"
    ok "[$S] $tag：$EXT.so + 动态加载 + state 版本 $EXT_PATCH"
  }

  check_added "add"
  case "$EXT" in
    swoole) assert_eq "[$S] swoole 版本" "$EXT_PATCH" "$(php_r 'echo SWOOLE_VERSION;')" ;;
    xdebug) assert_eq "[$S] xdebug 版本" "$EXT_PATCH" "$(php_r 'echo phpversion("xdebug");')" ;;
    ssh2) assert_eq "[$S] ssh2 版本" "$EXT_PATCH" "$(php_r 'echo phpversion("ssh2");')" ;;
  esac

  # ---- 3. remove ----
  step "[$S] remove $EXT"
  phprt remove "php@$S" "$EXT" "${DOWNLOAD_ARGS[@]}"
  if compgen -G "$TREE/lib/php/extensions/*/$EXT.so" >/dev/null; then
    fail "[$S] remove 后还留着 $EXT.so"
  fi
  php_r "exit(extension_loaded('$EXT') ? 1 : 0);" >/dev/null ||
    fail "[$S] remove 后 php 里还有 $EXT"
  assert_eq "[$S] remove 后 state" "null" "$(state_get "$STATE" components.$EXT)"
  ok "[$S] remove：.so、php 模块、state 都已清掉"

  # ---- 4. add：再装一次 ----
  step "[$S] add $EXT 再装一次"
  phprt add "php@$S" "$EXT=version:$EXT_LINE,mode:shared" "${DOWNLOAD_ARGS[@]}"
  check_added "add-again"

  # ---- 5. add：扩展自己的 feature ----
  step "[$S] add $GD_SPEC"
  phprt add "php@$S" "$GD_SPEC" "${DOWNLOAD_ARGS[@]}"
  compgen -G "$TREE/lib/php/extensions/*/gd.so" >/dev/null || fail "[$S] 缺少 gd.so"
  php_r "exit(extension_loaded('gd') ? 0 : 1);" >/dev/null || fail "[$S] gd 没加载"
  assert_eq "[$S] gd JPEG Support" "yes" \
    "$(php_r 'echo gd_info()["JPEG Support"] ? "yes" : "no";')"
  assert_eq "[$S] gd WebP Support" "yes" \
    "$(php_r 'echo gd_info()["WebP Support"] ? "yes" : "no";')"
  assert_eq "[$S] state gd features" '["jpeg", "webp"]' \
    "$(state_get "$STATE" components.gd.features)"

  # ---- 6. install：方案一致，不重编 ----
  step "[$S] install 再来一次（方案应一致）"
  local out
  out="$(phprt install "php@$S" \
    --sapi "$SAPI" --thread-safety "$TS" --dep "$DEP_NAME=$DEP_LINE" \
    "${DOWNLOAD_ARGS[@]}" 2>&1)"
  assert_has "[$S] 重复 install" "$out" "方案与本次一致"
  case ",$(comp_versions)," in
    *",$EXT,"*) ok "[$S] state 仍保留 $EXT" ;;
    *) fail "[$S] 重复 install 后 state 少了 $EXT：$(comp_versions)" ;;
  esac
  case ",$(comp_versions)," in
    *",gd,"*) ok "[$S] state 仍保留 gd" ;;
    *) fail "[$S] 重复 install 后 state 少了 gd：$(comp_versions)" ;;
  esac
  "$ENTRY" -v >/dev/null || fail "[$S] 重复 install 后入口不可用"
  ok "[$S] 入口仍可用"
}

# ---- 负例：段名/条目/配置项错误，plan 不构建 ----
run_negative() {
  step "负例：domain 报错"
  local out rc

  expect_error() { # 描述 期望子串 参数...
    local desc=$1 want=$2
    shift 2
    set +e
    out="$(phprt plan php@8.6 "$@" --json 2>&1)"
    rc=$?
    set -e
    [ "$rc" -ne 0 ] || fail "$desc：应该报错，实际退出 0"
    assert_has "$desc" "$out" "$want"
  }

  expect_error "embed 不带 cli" "不满足依赖：embed 需要 cli" --sapi=embed
  expect_error "未知 sapi" "不受 product:php@8.6.0 支持" --sapi=nope
  expect_error "php 没有 modules 段" "没有声明 modules 段" --modules=http_ssl
  expect_error "未知线程模型" "--thread-safety=ats 不受支持" --thread-safety=ats
  expect_error "未知 sapi 配置项" "没有配置项 x" --sapi=cli,fpm=x:y
}

for S in $SERIES_LIST; do
  run_series "$S"
done
run_negative

echo
echo "PASS: php $SERIES_LIST 的 install/add/remove/add/install 全流程"
