#!/usr/bin/env bash
# intl 多版本矩阵：PHP 7.4 ~ 8.6。
#
# 用法：
#   tests/ci/history/20261129-1830-intl/test.sh
#   OFFLINE=1 ...       # 只用下载缓存
#   DOWNLOAD_DIR=/path ...
#
# 只在仓库自己的 .phprt 下跑，不 install、不新建安装根：
#   - 先给 8 个系列各跑 plan（秒级）：默认 / shared / static / 非法依赖线；
#   - 已有 PHP 树的系列：add intl=mode:shared → 跑扩展自带的 ext/intl/tests
#     → remove；能 shared 就不重编 PHP；
#   - 没有树的系列：只过 plan，记到待测清单，不 install、不编译。
#
# 每一步写 target/ci-intl-matrix/<系列>.<步骤> 标记；中途挂了直接重跑，
# 已完成的步骤跳过。
#
# static 的 add/remove 不在这里跑：记到同目录 static-todo.md，
# 等一次开发多个 static 扩展时合并成一次 PHP 构建再测。

set -uo pipefail

REPO="$(cd "$(dirname "${BASH_SOURCE[0]}")/../../../.." && pwd)"
STATUS="$REPO/target/ci-intl-matrix"
PHPRT="${PHPRT:-/home/z/.cargo/target/release/phprt}"
JOBS="${JOBS:-$(nproc)}"

SERIES=(7.4 8.0 8.1 8.2 8.3 8.4 8.5 8.6)
# 优先用仓库自己的 .phprt；没有的系列再用早先编好的树，避免重新 install PHP。
EXTRA_ROOTS=("$REPO" /home/z/phprt-mv-ci)

icu_line() {
  case "$1" in
    7.4|8.0) echo 73.2 ;;
    8.1|8.2|8.3|8.4|8.5) echo 77.1 ;;
    8.6) echo 79.1 ;;
    *) return 1 ;;
  esac
}

other_line() {
  case "$1" in
    8.6) echo 73.2 ;;
    *) echo 79.1 ;;
  esac
}

mkdir -p "$STATUS"

# 源码解压 / 编译目录，和 phprt.toml 的 local_build_dir 保持一致。
BUILD_BASE="$(sed -n 's/^[[:space:]]*local_build_dir[[:space:]]*=[[:space:]]*"\(.*\)"/\1/p' "$REPO/phprt.toml")"
[ -n "$BUILD_BASE" ] || BUILD_BASE="$REPO/.phprt/build"

step() { printf '\n== %s\n' "$*"; }
ok() { echo "   ok  $*"; }
bad() { echo "FAIL: $*" >&2; FAILED=1; }
fail() { echo "FAIL: $*" >&2; exit 1; }

assert_has() {
  local what="$1" text="$2" needle="$3"
  case "$text" in
    *"$needle"*) ok "$what 含 $needle" ;;
    *) bad "$what 不含 $needle" ;;
  esac
}

assert_match() {
  local what="$1" text="$2" re="$3"
  if grep -Eq -- "$re" <<<"$text"; then ok "$what 匹配 /$re/"; else bad "$what 不匹配 /$re/"; fi
}

assert_lacks() {
  local what="$1" text="$2" needle="$3"
  case "$text" in
    *"$needle"*) bad "$what 不该含 $needle" ;;
    *) ok "$what 不含 $needle" ;;
  esac
}

DOWNLOAD_DIR="$(cd "$REPO/.." && pwd)/downloads"
phprt() {
  local root="${PHPRT_ROOT:-$REPO}"
  ( cd "$REPO" && "$PHPRT" --config "$REPO/phprt.toml" \
      --download-dir "$DOWNLOAD_DIR" --root "$root" \
      --recipes "$REPO/recipes" "$@" )
}

# 已装的 PHP 树，输出 "<phprt 根>|<树目录>"。
find_tree() {
  local v="$1" base d
  for base in "${EXTRA_ROOTS[@]}"; do
    for d in "$base/.phprt/php-$v".*; do
      [ -d "$d" ] || continue
      [[ "$(basename "$d")" =~ ^php-$v\.[0-9]+ ]] && [[ "$d" != *backup* ]] \
        && { echo "$base|$d"; return 0; }
    done
  done
  return 1
}

state_get() {
  local file="$1"; shift
  python3 - "$file" "$@" <<'PY'
import json, sys
data = json.load(open(sys.argv[1]))
value = data
try:
    for key in sys.argv[2:]:
        value = value[key]
except (KeyError, IndexError, TypeError):
    value = None
print("" if value is None else value)
PY
}

# ---- 阶段 1：plan 全系列 ----
step "plan：8 个系列 × 默认 / shared / static / 非法依赖线"

for v in "${SERIES[@]}"; do
  mark="$STATUS/$v.plan"
  [ -f "$mark" ] && { echo "   skip $v plan（已完成）"; continue; }

  line="$(icu_line "$v")"
  dt="$(phprt plan "php@$v" 2>&1)" || fail "$v 默认 plan 失败"
  # 已经装了 intl 的树，“默认”就是带着 intl 的现场；只有干净树才断言不存在。
  if [ -z "$(state_get "$REPO/.phprt/php-$v/state.json" components intl mode 2>/dev/null)" ]; then
    assert_lacks "$v 默认" "$dt" "dep:icu"
    assert_lacks "$v 默认" "$dt" "intl.so"
  else
    echo "   skip $v 默认断言（已装 intl）"
  fi

  sh="$(phprt plan "php@$v" --component 'intl=mode:shared' --dep "icu=$line" 2>&1)" \
    || fail "$v shared plan 失败"
  assert_match "$v shared 的 ICU 线" "$sh" "dep:icu[[:space:]]+${line//./\\.}"
  assert_has "$v shared" "$sh" "extension=intl.so"
  if [ "$v" = "8.6" ]; then
    assert_has "$v shared" "$sh" "--disable-intl"
  else
    # 7.4 ~ 8.5 故意不加 --disable-intl，避免改产品签名重编已有树。
    assert_lacks "$v shared" "$sh" "--disable-intl"
  fi

  st="$(phprt plan "php@$v" --component 'intl=mode:static' --dep "icu=$line" 2>&1)" \
    || fail "$v static plan 失败"
  assert_has "$v static" "$st" "--enable-intl"
  assert_lacks "$v static" "$st" "--disable-intl"
  assert_lacks "$v static" "$st" "extension=intl.so"

  if phprt plan "php@$v" --component 'intl=mode:shared' --dep "icu=$(other_line "$v")" >/dev/null 2>&1; then
    bad "$v 用了未声明的 ICU 线却没报错"
  else
    ok "$v 未声明的 ICU 线被拒"
  fi

  touch "$mark"
done

# ---- 阶段 2：已有树的系列，shared add → 扩展自带测试 → remove ----
for v in "${SERIES[@]}"; do
  if ! pair="$(find_tree "$v")"; then
    echo "   skip $v：没有已编好的 PHP 树（不 install，记入待测）"
    continue
  fi
  PHPRT_ROOT="${pair%%|*}"
  tree="${pair#*|}"
  full="$(basename "$tree")"
  full="${full#php-}"
  state="$PHPRT_ROOT/.phprt/php-$v/state.json"
  line="$(icu_line "$v")"

  if [ ! -f "$STATUS/$v.remove" ]; then
    step "shared：php@$v（$full，ICU $line）"

    if [ "$(state_get "$state" components intl mode 2>/dev/null)" != "shared" ]; then
      phprt add "php@$v" 'intl=mode:shared' --dep "icu=$line" || fail "$v add shared 失败"
    else
      echo "   skip add（已是 shared）"
    fi
    touch "$STATUS/$v.add"

    ext_dir="$(compgen -G "$tree/lib/php/extensions/*" | head -1)"
    [ -n "$ext_dir" ] && [ -f "$ext_dir/intl.so" ] || fail "$v 缺少 intl.so"
    ok "$v 有 intl.so"

    ini="$tree/etc/conf.d/20-intl.ini"
    [ -f "$ini" ] || fail "$v 缺少 20-intl.ini"
    ok "$v 有 20-intl.ini"

    out="$(EXPECT_ICU="$line" "$tree/bin/php" -r '
      if (INTL_ICU_VERSION !== getenv("EXPECT_ICU")) { exit(1); }
      $c = new Collator("zh_CN");
      $n = Normalizer::normalize("e\u{0301}", Normalizer::FORM_C);
      echo "ok ", INTL_ICU_VERSION, "\n";
    ' 2>&1 || true)"
    assert_has "$v 运行时" "$out" "ok $line"

    # 扩展自带测试：用安装树自己的 php.ini / conf.d（20-intl.ini）。
    # 不要改 extension_dir：树上还有 ffi.so、ssh2.so 等 shared，改了会全部报
    # "Unable to load dynamic library"，每个用例都被警告打成失败。
    src=""
    for base in "$BUILD_BASE" "$BUILD_BASE-$v" "$REPO/.phprt/build"; do
      if [ -f "$base/php/php-$full/run-tests.php" ]; then
        src="$base/php/php-$full"
        break
      fi
    done
    [ -n "$src" ] || fail "$v 找不到 php-$full 的 run-tests.php"

    log="$STATUS/$v.phpt.log"
    run_opts=(-q -j"$JOBS" -p "$tree/bin/php")
    max_fail=0
    if [ "$v" = "7.4" ]; then
      # 7.4 的 .phpt 没有 --EXTENSIONS--，要手动加载；树里的 xdebug ini 会刷
      # 一条配置警告，所以测试 php 用 -n。
      ext_root="$(compgen -G "$tree/lib/php/extensions/*" | head -1)"
      run_opts+=(-n -d "extension_dir=$ext_root" -d extension=intl.so)
      max_fail=10
    fi
    # 其他系列不加 run-tests 的 -n：树里的 20-intl.ini 负责加载 intl。
    # 8.3 / 8.4 的 gh17469.phpt 没有 --EXTENSIONS--，用 -n 会找不到 UConverter。
    # 7.4 的 10 个、8.0 的 9 个失败都是 CLDR 42 之后的格式变化
    # （AM/PM 前的窄空格、日期 pattern 的 "at"），不是构建错误。
    [ "$v" = "8.0" ] && max_fail=9
    ( cd "$STATUS" && NO_INTERACTION=1 TEST_PHP_EXECUTABLE="$tree/bin/php" \
        "$tree/bin/php" -n "$src/run-tests.php" "${run_opts[@]}" \
        "$src/ext/intl/tests" ) >"$log" 2>&1
    summary="$(grep -E '^Tests (passed|failed|skipped)' "$log" | tr '\n' ' ')"
    echo "   $summary"
    failed_n="$(sed -n 's/^Tests failed *: *\([0-9]*\).*/\1/p' "$log" | head -1)"
    passed_n="$(sed -n 's/^Tests passed *: *\([0-9]*\).*/\1/p' "$log" | head -1)"
    if [ "${failed_n:-999}" -le "$max_fail" ] && [ "${passed_n:-0}" -gt 0 ]; then
      ok "$v ext/intl/tests：$summary"
    else
      bad "$v ext/intl/tests 失败数超过 $max_fail，见 $log"
    fi
    touch "$STATUS/$v.tests"

    phprt remove "php@$v" intl --force || fail "$v remove 失败"
    [ "$(state_get "$state" components intl mode 2>/dev/null)" = "" ] || fail "$v remove 后 state 里还有 intl"
    [ -f "$ext_dir/intl.so" ] && fail "$v remove 后 intl.so 还在"
    ok "$v remove：模块和 state 都清掉"
    touch "$STATUS/$v.remove"
  else
    echo "   skip $v remove（已完成）"
  fi
done

# ---- 汇总 ----
step "结果"
for v in "${SERIES[@]}"; do
  if [ -f "$STATUS/$v.remove" ]; then
    echo "   $v  shared 实测完成"
  elif find_tree "$v" >/dev/null; then
    echo "   $v  有树，未跑完"
  else
    echo "   $v  无树，只过 plan"
  fi
done

[ "${FAILED:-0}" = "0" ] || fail "有断言失败"
echo
echo "PASS: intl 的 plan（8 系列）和已有树的 shared 实测"
