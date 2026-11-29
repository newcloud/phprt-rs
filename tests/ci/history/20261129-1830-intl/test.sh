#!/usr/bin/env bash
# intl 扩展的一次性验收：PHP 8.6 + ICU 79.1 / 78.3。
#
# 用法：
#   tests/ci/history/20261129-1830-intl/test.sh
#   KEEP=1 ...          # 保留安装树，便于排查
#   ROOT=/path ...      # 指定安装根；默认 <仓库>/target/ci-intl
#                       根下只建一棵 icu 树
#   OFFLINE=1 ...       # 只用下载缓存
#   DOWNLOAD_DIR=/path ...
#
# 解压和编译的源码目录跟随仓库的 phprt.toml（local_build_dir），重复跑不再解压。
#
# 覆盖（最小化：只重编 PHP 2 次）：
#   - 先 plan 所有组合，配置 / 选线 / flag 错误在编译前暴露
#   - shared + ICU 79.1：intl.so + 20-intl.ini，php -n -m 看不到
#   - remove 后模块、state 都清掉，产品 configure 回到 --disable-intl
#   - shared + ICU 78.3：换依赖线只重编 ICU + intl.so
#   - static + ICU 78.3：编进 bin/php，php -n -m 也能看到

set -euo pipefail

REPO="$(cd "$(dirname "${BASH_SOURCE[0]}")/../../../.." && pwd)"
KEEP="${KEEP:-0}"
SERIES=8.6

if [ -n "${ROOT:-}" ]; then
  CREATED=0
else
  ROOT="$REPO/target/ci-intl"
  CREATED=1
fi
mkdir -p "$ROOT"
if [ -n "$(ls -A "$ROOT")" ] && [ "${REUSE:-0}" != "1" ]; then
  echo "ROOT 不是空目录：$ROOT（续跑请加 REUSE=1）" >&2
  exit 2
fi

DOWNLOAD_DIR="${DOWNLOAD_DIR:-}"
if [ -z "$DOWNLOAD_DIR" ] && [ -d "$REPO/../downloads" ]; then
  DOWNLOAD_DIR="$(cd "$REPO/../downloads" && pwd)"
fi

DOWNLOAD_ARGS=(--no-refresh)
[ "${OFFLINE:-0}" = "1" ] && DOWNLOAD_ARGS+=(--offline)

ACTIVE_ROOT=""
phprt() {
  # 解压目录移到公共目录后，phprt 不会顺带创建安装根，这里先建好。
  mkdir -p "$ACTIVE_ROOT"
  local args=(--root "$ACTIVE_ROOT" --recipes "$REPO/recipes")
  # 解压 / 编译缓存用仓库配置里的 local_build_dir，避免每次换测试根都重新解压。
  [ -f "$REPO/phprt.toml" ] && args=(--config "$REPO/phprt.toml" "${args[@]}")
  [ -n "$DOWNLOAD_DIR" ] && args+=(--download-dir "$DOWNLOAD_DIR")
  ( cd "$REPO" && cargo run --release -q -- "${args[@]}" "$@" )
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
ok() { echo "   ok  $*"; }
fail() { echo "FAIL: $*" >&2; exit 1; }

assert_has() {
  local what="$1" text="$2" needle="$3"
  case "$text" in
    *"$needle"*) ok "$what 含 $needle" ;;
    *) fail "$what 不含 $needle" ;;
  esac
}

assert_eq() {
  local what="$1" want="$2" got="$3"
  if [ "$want" = "$got" ]; then ok "$what = $got"; else fail "$what 期望 $want，实际 $got"; fi
}

assert_lacks() {
  local what="$1" text="$2" needle="$3"
  case "$text" in
    *"$needle"*) fail "$what 不该含 $needle" ;;
    *) ok "$what 不含 $needle" ;;
  esac
}

assert_match() {
  local what="$1" text="$2" re="$3"
  if grep -Eq -- "$re" <<<"$text"; then ok "$what 匹配 /$re/"; else fail "$what 不匹配 /$re/"; fi
}

# 先收完整输出再判断：php -m / -i 的输出较大，grep -q 提前退出会触发 SIGPIPE。
modules() { "$1" -m 2>/dev/null || true; }
modules_without_ini() { "$1" -n -m 2>/dev/null || true; }
has_module() { grep -qx "intl" <<<"$1"; }

state() {
  python3 - "$ROOT_STATE" "$@" <<'PY'
import json, sys
path = sys.argv[1]
keys = sys.argv[2:]
data = json.load(open(path))
value = data
try:
    for key in keys:
        if isinstance(value, list):
            value = value[key]
        else:
            value = value[key]
except (KeyError, IndexError, TypeError):
    value = None
if isinstance(value, (dict, list)):
    print(json.dumps(value, ensure_ascii=False, sort_keys=True))
else:
    print("" if value is None else value)
PY
}

enter_root() {
  ACTIVE_ROOT="$ROOT/$1"
  ROOT_STATE="$ACTIVE_ROOT/.phprt/php-$SERIES/state.json"
  ENTRY="$ACTIVE_ROOT/myphp-$SERIES"
  local env_out php_bin phprc
  env_out="$("$ENTRY" --env)"
  php_bin="$(sed -n 's/^PHP=//p' <<<"$env_out")"
  phprc="$(sed -n 's/^PHPRC=//p' <<<"$env_out")"
  [ -n "$php_bin" ] && [ -n "$phprc" ] || fail "解析入口 --env 失败"
  PHP_BIN="$php_bin"
  TREE="$(cd "$(dirname "$phprc")/.." && pwd)"
  EXT_DIR="$(compgen -G "$TREE/lib/php/extensions/*" | head -1)"
}

runtime_checks() {
  local icu="$1" out
  out="$(EXPECT_ICU="$icu" "$ENTRY" -r '
    if (INTL_ICU_VERSION !== getenv("EXPECT_ICU")) {
        fwrite(STDERR, "INTL_ICU_VERSION=" . INTL_ICU_VERSION . "\n");
        exit(1);
    }
    $f = new IntlDateFormatter("zh_CN", IntlDateFormatter::FULL, IntlDateFormatter::NONE);
    $date = $f->format(new DateTimeImmutable("2026-11-29"));
    if ($date === "" || $date === false) { exit(2); }
    $c = new Collator("zh_CN");
    $items = ["张", "李", "王"];
    if (!$c->sort($items)) { exit(3); }
    $n = Normalizer::normalize("e\u{0301}", Normalizer::FORM_C);
    if ($n !== "\u{00e9}") { exit(4); }
    echo "ok ", $date, " ", implode(",", $items), "\n";
  ')" || fail "运行时检查失败（ICU $icu）：$out"
  assert_has "运行时（ICU $icu）" "$out" "ok "
}

# ---- plan：配置问题在编译前暴露 ----
# plan 不编译、不写 state，几秒内能暴露 recipe 解析、选线、flag 组合的问题。
step "plan：先解一遍所有组合"
ACTIVE_ROOT="$ROOT"

plan_ok() {
  local what="$1"; shift
  if ! PLAN_OUT="$(phprt plan "php@$SERIES" "$@" 2>&1)"; then
    printf '%s\n' "$PLAN_OUT" >&2
    fail "plan 失败：$what"
  fi
  ok "plan：$what"
}

plan_ok "默认（不选 intl）"
assert_lacks "默认 plan" "$PLAN_OUT" "dep:icu"
assert_has "默认 plan" "$PLAN_OUT" "--disable-intl"

plan_ok "intl static + ICU 79.1" --component 'intl=mode:static' --dep icu=79.1
assert_has "static plan" "$PLAN_OUT" "component:intl"
assert_has "static plan" "$PLAN_OUT" "(bundled static)"
assert_match "static plan" "$PLAN_OUT" 'dep:icu[[:space:]]+79\.1'
assert_has "static plan" "$PLAN_OUT" "--enable-intl"
assert_lacks "static plan" "$PLAN_OUT" "--disable-intl"

plan_ok "intl shared + ICU 79.1" --component 'intl=mode:shared' --dep icu=79.1
assert_has "shared plan" "$PLAN_OUT" "(bundled shared)"
assert_has "shared plan" "$PLAN_OUT" "--disable-intl"
assert_has "shared plan" "$PLAN_OUT" "extension=intl.so"
assert_match "shared plan" "$PLAN_OUT" 'dep:icu[[:space:]]+79\.1'

plan_ok "intl static + ICU 78.3" --component 'intl=mode:static' --dep icu=78.3
assert_match "78.3 static plan" "$PLAN_OUT" 'dep:icu[[:space:]]+78\.3'
assert_has "78.3 static plan" "$PLAN_OUT" "--enable-intl"

plan_ok "intl shared + ICU 78.3" --component 'intl=mode:shared' --dep icu=78.3
assert_match "78.3 shared plan" "$PLAN_OUT" 'dep:icu[[:space:]]+78\.3'
assert_has "78.3 shared plan" "$PLAN_OUT" "extension=intl.so"

# ---- 主流程：一棵树，只在 static 切换时重编 PHP ----
# 共享模式不把 intl 编进 PHP，remove / add 只动 intl.so 和 ini；
# 这样 2 次 PHP 构建就能覆盖 shared（79.1 / 78.3）和 static（78.3）。

step "shared + ICU 79.1：install php@$SERIES 'intl=mode:shared' --dep icu=79.1"
ACTIVE_ROOT="$ROOT/icu"
phprt install "php@$SERIES" 'intl=mode:shared' --dep icu=79.1 "${DOWNLOAD_ARGS[@]}"
enter_root icu

compgen -G "$EXT_DIR/intl.so" >/dev/null || fail "shared：缺少 intl.so"
ok "shared：有 intl.so"
[ -f "$TREE/etc/conf.d/20-intl.ini" ] || fail "shared：缺少 20-intl.ini"
ok "shared：有 20-intl.ini"
has_module "$(modules "$ENTRY")" || fail "shared：php -m 里没有 intl"
ok "shared：php -m 有 intl"
has_module "$(modules_without_ini "$PHP_BIN")" && fail "shared：php -n -m 里也有 intl，不是动态加载"
ok "shared：php -n -m 没有 intl"
assert_eq "shared 的 state 方式" "shared" "$(state components intl mode)"
assert_eq "shared 的 ICU 线" "79.1" "$(state deps icu line)"
LDD_SO="$(ldd "$EXT_DIR/intl.so" 2>&1)"
assert_has "shared 的 intl.so 链接" "$LDD_SO" "libicuuc"
case "$LDD_SO" in
  *"not found"*) fail "shared 的 intl.so 有缺失库：$LDD_SO" ;;
  *) ok "shared：ldd 无缺失" ;;
esac
EXPECT_ICU=79.1 runtime_checks 79.1

step "remove intl（shared，不重编 PHP）"
phprt remove "php@$SERIES" intl --force "${DOWNLOAD_ARGS[@]}"
enter_root icu

has_module "$(modules "$ENTRY")" && fail "remove 后 php -m 里还有 intl"
has_module "$(modules_without_ini "$PHP_BIN")" && fail "remove 后 php -n -m 里还有 intl"
ok "remove：php -m / php -n -m 都没有 intl"
assert_eq "remove 后的 state 组件" "" "$(state components intl)"
INFO="$("$PHP_BIN" -i 2>/dev/null)"
assert_has "remove 后的 configure" "$INFO" "--disable-intl"

step "shared + ICU 78.3：add intl=mode:shared --dep icu=78.3"
# remove 会清掉 icu 绑定，重新 add 时要再 --dep 一次。
phprt add "php@$SERIES" 'intl=mode:shared' --dep icu=78.3 "${DOWNLOAD_ARGS[@]}"
enter_root icu

compgen -G "$EXT_DIR/intl.so" >/dev/null || fail "78.3 shared：缺少 intl.so"
[ -f "$TREE/etc/conf.d/20-intl.ini" ] || fail "78.3 shared：缺少 20-intl.ini"
has_module "$(modules "$ENTRY")" || fail "78.3 shared：php -m 里没有 intl"
has_module "$(modules_without_ini "$PHP_BIN")" && fail "78.3 shared：php -n -m 里也有 intl"
ok "78.3 shared：intl.so + ini，且只有 php -m 能看到"
assert_eq "78.3 的 state 绑定" "78.3" "$(state bindings icu)"
assert_eq "78.3 的 ICU 线" "78.3" "$(state deps icu line)"
EXPECT_ICU=78.3 runtime_checks 78.3

step "remove intl，准备切 static"
phprt remove "php@$SERIES" intl --force "${DOWNLOAD_ARGS[@]}"

step "static + ICU 78.3：add intl=mode:static --dep icu=78.3（重编 PHP）"
phprt add "php@$SERIES" 'intl=mode:static' --dep icu=78.3 --force "${DOWNLOAD_ARGS[@]}"
enter_root icu

compgen -G "$EXT_DIR/intl.so" >/dev/null && fail "78.3 static：不应该生成 intl.so"
[ -f "$TREE/etc/conf.d/20-intl.ini" ] && fail "78.3 static：不应该写 20-intl.ini"
has_module "$(modules "$ENTRY")" || fail "78.3 static：php -m 里没有 intl"
has_module "$(modules_without_ini "$PHP_BIN")" || fail "78.3 static：php -n -m 里没有 intl"
ok "78.3 static：编进 bin/php，php -n -m 也能看到"
INFO="$("$PHP_BIN" -i 2>/dev/null)"
assert_has "78.3 static 的 configure" "$INFO" "--enable-intl"
assert_eq "78.3 static 的 state 版本" "$SERIES.0" "$(state components intl version)"
assert_eq "78.3 static 的 state 方式" "static" "$(state components intl mode)"
assert_eq "78.3 static 的 ICU 线" "78.3" "$(state deps icu line)"
LDD="$(ldd "$TREE/bin/php" 2>&1)"
assert_has "static 的 bin/php 链接" "$LDD" "libicuuc"
assert_has "static 的 bin/php 链接" "$LDD" "libicui18n"
case "$LDD" in
  *"not found"*) fail "static 的 bin/php 有缺失库：$LDD" ;;
  *) ok "static：ldd 无缺失" ;;
esac
compgen -G "$TREE/lib/phprt/libicudata.so*" >/dev/null || fail "缺少运行时 libicudata.so"
ok "static：lib/phprt 里有 libicudata.so"
EXPECT_ICU=78.3 runtime_checks 78.3

echo
echo "PASS: intl 在 php@$SERIES 上的 shared(79.1/78.3) / remove / static(78.3)"
