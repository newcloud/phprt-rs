#!/usr/bin/env bash
# 组件与依赖命名作用域修正（自然名 / 无手写 id）回归验收。
# 对应方案 §5：静态检查、5.1 plan/state/bundle、5.2 lz4 安装矩阵、旧 state 迁移。
#
# 用法：
#   test.sh                 # 全部（矩阵很慢）
#   FAST=1 test.sh          # 只跑静态检查 + 5.1 + v13 迁移（不编译）
#   MATRIX=1 test.sh        # 只跑 5.2 lz4 安装矩阵
#   SERIES="8.5 8.6" test.sh
set -uo pipefail

HERE="$(cd "$(dirname "${BASH_SOURCE[0]}")" && pwd)"
REPO="$(cd "$HERE/../../../.." && pwd)"
cd "$REPO"
PHPRT="${PHPRT:-$HOME/.cargo/target/release/phprt}"
[ -x "$PHPRT" ] || { echo "找不到 phprt：$PHPRT" >&2; exit 2; }
DOWNLOADS="${DOWNLOADS:-/home/z/testphp/downloads}"
BUILD_DIR="${BUILD_DIR:-/home/z/testphp/build}"
OPT_DIR="${OPT_DIR:-/tmp/opencode/scope-opt}"
ROOT_BASE="${ROOT_BASE:-/tmp/opencode}"
LOG_DIR="${LOG_DIR:-$HERE}"
mkdir -p "$LOG_DIR"
SERIES_LIST="${SERIES:-7.4 8.0 8.1 8.2 8.3 8.4 8.5 8.6}"

PASS=0; FAIL=0
declare -a FAILED
ok()   { PASS=$((PASS+1)); echo "PASS  $*"; }
bad()  { FAIL=$((FAIL+1)); FAILED+=("$*"); echo "FAIL  $*"; }
check(){ local label="$1"; shift; if "$@"; then ok "$label"; else bad "$label"; fi; }

prepare_root() {
  local root="$1"
  rm -rf "$root"; mkdir -p "$root"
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

# 判断日志中的 plan 是否同时含组件与依赖线，且不含 lib* 槽。
assert_scope_ids() {
  local log="$1"
  grep -q 'component:lz4' "$log" && grep -q 'dep:lz4' "$log" \
    && ! grep -qE 'dep:lib(lz4|zstd|brotli|protobuf)' "$log"
}

# ---------------------------------------------------------------- 静态检查
run_static() {
  echo "===== 静态检查 ====="
  local out
  out="$(grep -rn '^id *=' "$REPO/packages" --include=package.toml || true)"
  if [ -z "$out" ]; then ok "无手写 id（grep '^id *=' packages --include=package.toml）"
  else bad "仍存在手写 id"; echo "$out"; fi

  # lib* 作为槽名：只查真正的槽引用，不查库文件名（liblz4.so）、
  # configure 参数（--with-libbrotli）和注释里的库名。
  local hits
  hits="$(
    {
      grep -rnE 'dep:lib(lz4|zstd|brotli|protobuf)\b' --include='*.star' --include='*.toml' --include='*.rs' "$REPO"
      grep -rnE -- '--dep +["'\'']?lib(lz4|zstd|brotli|protobuf)\b' --include='*.rs' --include='*.star' --include='*.toml' "$REPO"
      grep -rnE 'need\( *"lib(lz4|zstd|brotli|protobuf)"' --include='*.star' "$REPO"
      grep -rnE '^[[:space:]]*lib(lz4|zstd|brotli|protobuf)[[:space:]]*=' --include='*.toml' "$REPO"
      grep -rnE '^\['"'"'?"?lib(lz4|zstd|brotli|protobuf)' --include='*.toml' "$REPO"
    } 2>/dev/null | grep -vE '/(docs/history|tests/ci/history)/' || true
  )"
  if [ -z "$hits" ]; then ok "无 lib* 槽名/目录名（只剩库文件名与 configure 参数）"
  else bad "发现 lib* 槽名/目录名引用"; echo "$hits"; fi

  # 依赖目录名
  for d in liblz4 libzstd libbrotli libprotobuf; do
    if [ -e "$REPO/packages/dep/$d" ]; then bad "目录 packages/dep/$d 仍存在"; else ok "packages/dep/$d 不存在"; fi
  done
}

# ---------------------------------------------------------------- 5.1 Plan
run_plan() {
  echo "===== 5.1 Plan / State / Bundle ====="
  local root log
  # 8.5 / 8.6 isolate lz4：component:lz4 + dep:lz4（shared）
  for series in 8.5 8.6; do
    root="$ROOT_BASE/nat-plan-$series"; prepare_root "$root"
    for mode in shared static; do
      log="$LOG_DIR/plan-$series-$mode.log"
      local sargs=(); [ "$mode" = static ] && sargs+=(--static)
      if "$PHPRT" --root "$root" plan "php@$series" \
           --disable-default-component all --component lz4 "${sargs[@]}" >"$log" 2>&1; then
        if assert_scope_ids "$log"; then ok "plan php@$series $mode 有 component:lz4 + dep:lz4"; else bad "plan php@$series $mode 缺少作用域 id"; fi
      else bad "plan php@$series $mode 失败"; fi
    done
  done

  # zstd / brotli / protobuf 与同名依赖并存（plan 层）
  root="$ROOT_BASE/nat-plan-combined"; prepare_root "$root"
  log="$LOG_DIR/plan-combined-85.log"
  if "$PHPRT" --root "$root" plan php@8.5 --disable-default-component all \
       --component zstd --component brotli --component protobuf --component lz4 >"$log" 2>&1; then
    local miss=""
    for n in zstd brotli protobuf lz4; do
      grep -q "component:$n" "$log" || miss="$miss component:$n"
    done
    for n in zstd brotli lz4; do
      grep -q "dep:$n" "$log" || miss="$miss dep:$n"
    done
    grep -qE 'dep:lib(lz4|zstd|brotli|protobuf)' "$log" && miss="$miss lib*-slot"
    # bundle 默认线按恢复后的名字解析（zstd 0.19 / brotli 0.21 / protobuf 5.36 / lz4 0.8）
    grep -q 'line 0.19' "$log" || miss="$miss zstd-0.19"
    grep -q 'line 0.21' "$log" || miss="$miss brotli-0.21"
    grep -q 'line 5.36' "$log" || miss="$miss protobuf-5.36"
    grep -q 'line 0.8' "$log" || miss="$miss lz4-0.8"
    if [ -z "$miss" ]; then ok "plan 8.5 四组件与同名依赖并存（bundle 默认线按新名解析）"; else bad "plan 四组件缺失：$miss"; fi
  else bad "plan 8.5 四组件失败"; fi

  # 平台 / 产品 bundle 的默认 dep 线按恢复后的名字解析：
  # php@8.5 默认闭包经 libcurl 拉到 dep:zstd（bundle [deps] zstd="1.6"），不能再是 dep:libzstd。
  log="$LOG_DIR/plan-php85-default.log"
  root="$ROOT_BASE/nat-plan-default85"; prepare_root "$root"
  if "$PHPRT" --root "$root" plan php@8.5 >"$log" 2>&1; then
    if grep -q 'dep:zstd' "$log" && ! grep -qE 'dep:lib(zstd|lz4|brotli|protobuf)' "$log"; then
      ok "php@8.5 默认 bundle 的 dep:zstd 按新名解析"
    else bad "php@8.5 默认 bundle dep 线未按新名解析"; fi
  else bad "php@8.5 默认 plan 失败"; fi

  # GreatSQL managed：dep 新名 + opt 路径，无 lib* 槽
  root="$ROOT_BASE/nat-plan-greatsql"; prepare_root "$root"
  log="$LOG_DIR/plan-greatsql-managed.log"
  if "$PHPRT" --root "$root" plan greatsql@8.4 \
       --dep 'lz4=source:managed' --dep 'zstd=source:managed' --dep 'protobuf=source:managed' >"$log" 2>&1; then
    local miss=""
    for n in lz4 zstd protobuf; do
      grep -q "dep:$n" "$log" || miss="$miss dep:$n"
      grep -q "opt/$n-" "$log" || miss="$miss opt/$n-"
    done
    grep -qE 'dep:lib(lz4|zstd|protobuf)' "$log" && miss="$miss lib*-slot"
    if [ -z "$miss" ]; then ok "greatsql managed lz4/zstd/protobuf 新名+opt 路径"; else bad "greatsql managed 缺失：$miss"; fi
  else bad "greatsql managed plan 失败"; fi

  # 同名 component/dep 同时进 plan/state/scheme，scheme 回放不丢。
  root="$ROOT_BASE/nat-same-name"; prepare_root "$root"
  log="$LOG_DIR/same-name-add.log"
  if "$PHPRT" --root "$root" add php@8.5 'lz4=version:0.8' --dep 'lz4=1.10' >"$log" 2>&1; then
    "$PHPRT" --root "$root" scheme php@8.5 >"$LOG_DIR/same-name-scheme.log" 2>&1
    if grep -q 'lz4=version:0.8' "$LOG_DIR/same-name-scheme.log" \
       && grep -q -- '--dep lz4=1.10' "$LOG_DIR/same-name-scheme.log"; then
      ok "scheme 同时导出 component lz4=0.8 与 --dep lz4=1.10"
    else bad "scheme 未同时导出两条 lz4"; fi
    if python3 - "$root/.phprt/php-8.5/state.json" <<'PY'
import json,sys
s=json.load(open(sys.argv[1]))
assert s["component_bindings"]["lz4"]["line"]=="0.8", s.get("component_bindings")
assert s["bindings"]["lz4"]["line"]=="1.10", s.get("bindings")
PY
    then ok "state component_bindings.lz4=0.8 与 bindings.lz4=1.10 并存"; else bad "state 同名绑定不符"; fi
    # 回放：把 scheme 的 install 命令改写为 install ... --downloads --offline，在全新根解析
    local r3="$ROOT_BASE/nat-replay"; prepare_root "$r3"
    local body; body="$("$PHPRT" --root "$root" scheme php@8.5 2>/dev/null)"
    body="${body#phprt install }"
    cat >"$LOG_DIR/replay.sh" <<SCRIPT
#!/usr/bin/env bash
set -e
"$PHPRT" --root "$r3" install $body --downloads --offline
SCRIPT
    chmod +x "$LOG_DIR/replay.sh"
    if "$LOG_DIR/replay.sh" >"$LOG_DIR/replay.log" 2>&1; then
      if grep -q 'dep:lz4' "$LOG_DIR/replay.log" && grep -q 'line       0.8' "$LOG_DIR/replay.log"; then
        ok "scheme 回放后 component 0.8 与 dep 1.10 都不丢"
      else bad "scheme 回放后丢失 lz4"; fi
    else bad "scheme 回放失败"; fi
  else bad "同名 add 失败"; fi
}

# ---------------------------------------------------------------- 5.1 Php small
run_php_small() {
  echo "===== 5.1 php-small 自然名 / (name,series) 唯一 ====="
  local CP="$ROOT_BASE/nat-copy"
  rm -rf "$CP"; mkdir -p "$CP"
  cp -a "$REPO/packages" "$CP/packages"
  cp -a "$REPO/bundles" "$CP/bundles"
  cat >"$CP/phprt.toml" <<CONF
download_dir = "$DOWNLOADS"
local_build_dir = "$BUILD_DIR"
opt_dir = "$OPT_DIR"
parallel = 16
enable_github_proxy_download = "enable"
CONF
  # php-small：name=php-small，product=php，series=8.6（复用 php-8.6 的源码线与 ext/*）
  cp -a "$CP/packages/product/php-8.6" "$CP/packages/product/php-small"
  python3 - "$CP/packages/product/php-small/package.toml" <<'PY'
import sys
p=sys.argv[1]; t=open(p).read()
t=t.replace('kind = "product"\nname = "php"\nseries = "8.6"',
            'kind = "product"\nname = "php-small"\nproduct = "php"\nseries = "8.6"')
open(p,"w").write(t)
PY
  rm -f "$CP/packages/product/php-small/source.toml"   # 源码线 8.6 由 php-8.6 提供

  # 1) php-small 与 php 同时覆盖 8.6：php@8.6 仍可 plan
  if "$PHPRT" --root "$CP" plan php@8.6 --disable-default-component all --component lz4 >"$LOG_DIR/php-small-coexist.log" 2>&1; then
    ok "php-small(product=php,8.6) 与 php@8.6 并存"
  else bad "php-small 并存失败"; fi
  # 2) php-small 自身可解析（bundle tag=small -> 目标 php-small）
  sed -e 's/^package_name = "php"/package_name = "php-small"/' \
      -e 's/^tag = "default"/tag = "small"/' \
      "$REPO/bundles/product/php/php@8.6.toml" >"$CP/bundles/product/php/php-small@8.6.toml"
  if "$PHPRT" --root "$CP" plan php-small@8.6 --disable-default-component all --component lz4 >"$LOG_DIR/php-small-plan.log" 2>&1; then
    grep -q 'product:php@8.6' "$LOG_DIR/php-small-plan.log" && ok "php-small@8.6 解析到逻辑产品 php@8.6"
  else bad "php-small@8.6 plan 失败"; fi
  # 3) 同名同系列重复报错
  cp -a "$CP/packages/product/php-8.6" "$CP/packages/product/php-86-dup"
  rm -f "$CP/packages/product/php-86-dup/source.toml"
  if "$PHPRT" --root "$CP" plan php@8.6 --disable-default-component all >"$LOG_DIR/php-dup.log" 2>&1; then
    bad "重复 php@8.6 未报错"
  else
    grep -q '重复' "$LOG_DIR/php-dup.log" && ok "同名同系列 php@8.6 报重复错误"
  fi
  rm -rf "$CP/packages/product/php-86-dup"
}

# ---------------------------------------------------------------- 旧 state 迁移
run_v13() {
  echo "===== 旧 state v13 -> 当前版本迁移 ====="
  local root="$ROOT_BASE/nat-v13"; prepare_root "$root"
  mkdir -p "$root/.phprt/php-8.6"
  cat >"$root/.phprt/php-8.6/state.json" <<'JSON'
{
  "version": 13, "active": true, "product": "php", "series": "8.6",
  "target": "php", "tag": "default", "package_name": "php-8.6",
  "components": {
    "lz4": { "line": "0.8", "version": "0.8.2", "installed": true }
  },
  "deps": {
    "openssl": { "package": "openssl", "line": "3.5", "version": "3.5.9" }
  },
  "bindings": {
    "lz4": { "line": "0.8" },
    "openssl": { "line": "3.5" }
  }
}
JSON
  # 读入（show）：不报错
  if "$PHPRT" --root "$root" show php@8.6 --installed >"$LOG_DIR/v13-show.log" 2>&1; then
    ok "v13 state 能读入"
  else bad "v13 state 读入失败"; fi
  # 内存迁移：scheme 把 lz4 当组件、openssl 当依赖导出
  "$PHPRT" --root "$root" scheme php@8.6 >"$LOG_DIR/v13-scheme.log" 2>&1
  if grep -q 'lz4=version:0.8' "$LOG_DIR/v13-scheme.log" && grep -q -- '--dep openssl=3.5' "$LOG_DIR/v13-scheme.log"; then
    ok "v13 内存迁移：component lz4 / dep openssl 分开"
  else bad "v13 内存迁移不符"; fi
  # 落盘迁移：add zstd 触发保存，检查版本升到 17、package_name 归一、component_bindings 拆分
  "$PHPRT" --root "$root" add php@8.6 zstd --offline >"$LOG_DIR/v13-add.log" 2>&1
  if python3 - "$root/.phprt/php-8.6/state.json" <<'PY'
import json,sys
s=json.load(open(sys.argv[1]))
assert s["version"]==17, s["version"]
assert s["package_name"]=="php", s["package_name"]
assert s["component_bindings"]["lz4"]["line"]=="0.8", s.get("component_bindings")
assert s["bindings"]["openssl"]["line"]=="3.5", s.get("bindings")
assert "lz4" not in s["bindings"], s["bindings"]
PY
  then ok "v13 落盘迁移：v17 / package_name=php / component_bindings 拆分"; else bad "v13 落盘迁移不符"; fi
}

# ---------------------------------------------------------------- 5.2 lz4 矩阵
smoke_php() {
  cat >"$LOG_DIR/smoke.php" <<'PHP'
<?php
if (!extension_loaded('lz4')) { fwrite(STDERR, "lz4 not loaded\n"); exit(1); }
$s = str_repeat("hello world ", 1000);
if (lz4_uncompress(lz4_compress($s, 9), strlen($s)) !== $s) { fwrite(STDERR, "block failed\n"); exit(1); }
if (lz4_uncompress_raw(lz4_compress_raw($s, 9), strlen($s)) !== $s) { fwrite(STDERR, "raw failed\n"); exit(1); }
if (lz4_uncompress_frame(lz4_compress_frame($s, 9)) !== $s) { fwrite(STDERR, "frame failed\n"); exit(1); }
if (LZ4_VERSION_TEXT !== '1.10.0') { fwrite(STDERR, "unexpected lz4 version\n"); exit(1); }
echo "lz4 smoke ok\n";
PHP
}

check_lz4_install() {
  local series="$1" mode="$2" root="$3"
  local entry="$root/myphp-$series"
  local log="$LOG_DIR/matrix-$series-$mode"
  prepare_root "$root"
  local sargs=(); [ "$mode" = static ] && sargs+=(--static)
  "$PHPRT" --root "$root" plan "php@$series" \
    --disable-default-component all --component lz4 "${sargs[@]}" >"$log-plan.log" 2>&1 \
    || { bad "matrix $series $mode plan 失败"; return 1; }
  assert_scope_ids "$log-plan.log" || { bad "matrix $series $mode plan 缺作用域 id"; return 1; }
  "$PHPRT" --root "$root" install "php@$series" \
    --disable-default-component all --component lz4 "${sargs[@]}" \
    --no-refresh --offline >"$log-install.log" 2>&1 \
    || { bad "matrix $series $mode install 失败（$log-install.log）"; return 1; }
  smoke_php
  if [ "$mode" = shared ]; then
    "$entry" "$LOG_DIR/smoke.php" >"$log-smoke.log" 2>&1
  else
    "$entry" -n "$LOG_DIR/smoke.php" >"$log-smoke.log" 2>&1
  fi
  grep -q 'lz4 smoke ok' "$log-smoke.log" || { bad "matrix $series $mode 烟测失败"; return 1; }
  local tree
  tree="$(cd "$root"/.phprt/php-"$series".* && pwd)"
  if [ "$mode" = shared ]; then
    [ -f "$tree/etc/conf.d/20-lz4.ini" ] || { bad "matrix $series shared 缺 20-lz4.ini"; return 1; }
    local so
    so="$(ls "$tree"/lib/php/extensions/*/lz4.so)"
    ldd "$so" | grep -q 'phprt/liblz4.so' || { bad "matrix $series shared lz4.so 未解析到树内 liblz4"; ldd "$so" >>"$log-smoke.log" 2>&1; return 1; }
  else
    [ ! -f "$tree/etc/conf.d/20-lz4.ini" ] || { bad "matrix $series static 不应写 20-lz4.ini"; return 1; }
    local bin
    bin="$(sed -n 's/^PHP=//p' <("$entry" --env))"
    if ldd "$bin" 2>/dev/null | grep -Eq 'liblz4|libcurl|libz\.so|libssl|libcrypto'; then
      bad "matrix $series static 仍动态链接树内库"; ldd "$bin" >>"$log-smoke.log" 2>&1 || true; return 1
    fi
  fi
  python3 - "$root/.phprt/php-$series/state.json" <<'PY' || { bad "matrix $series $mode state 不符"; return 1; }
import json, sys
state = json.load(open(sys.argv[1]))
assert list(state["components"]) == ["lz4"], state["components"]
assert state["deps"]["lz4"]["package"] == "lz4", state["deps"]
assert state["deps"]["lz4"]["line"] == "1.10", state["deps"]
PY
  "$PHPRT" --root "$root" scheme "php@$series" >"$log-scheme.log" 2>&1
  grep -q 'lz4' "$log-scheme.log" || { bad "matrix $series $mode scheme 无 lz4"; return 1; }
  ! grep -q 'liblz4' "$log-scheme.log" || { bad "matrix $series $mode scheme 出现 liblz4"; return 1; }
  # scheme --lock 精确版本回放
  "$PHPRT" --root "$root" scheme --lock "php@$series" >"$log-scheme-lock.log" 2>&1 \
    || { bad "matrix $series $mode scheme --lock 失败"; return 1; }
  grep -qE 'lz4=[^ ]*version:0\.8' "$log-scheme-lock.log" || { bad "matrix $series $mode scheme --lock 缺组件版本"; return 1; }
  grep -q -- '--dep lz4=1.10' "$log-scheme-lock.log" || { bad "matrix $series $mode scheme --lock 缺依赖版本"; return 1; }
  ok "matrix $series $mode 通过（plan/install/smoke/ldd/state/scheme/lock）"
}

run_matrix() {
  echo "===== 5.2 lz4 安装矩阵（shared / static） ====="
  local series mode short root
  for series in $SERIES_LIST; do
    short="${series/./}"
    for mode in shared static; do
      root="$ROOT_BASE/nat-lz4-$short-$mode"
      echo "---- lz4 php@$series $mode"
      check_lz4_install "$series" "$mode" "$root"
      # 幂等复跑
      "$PHPRT" --root "$root" install "php@$series" \
        --disable-default-component all --component lz4 \
        $( [ "$mode" = static ] && printf -- '--static' ) \
        --no-refresh --offline >"$LOG_DIR/matrix-$series-$mode-repeat.log" 2>&1
      grep -q '方案与本次一致' "$LOG_DIR/matrix-$series-$mode-repeat.log" \
        && ok "matrix $series $mode 幂等复跑一致" \
        || bad "matrix $series $mode 复跑不一致"
    done
  done
}

# ---------------------------------------------------------------- 5.2 audit
run_audit() {
  echo "===== 5.2 audit lz4 选项处置 ====="
  local root="$ROOT_BASE/nat-audit"; prepare_root "$root"
  local series
  for series in 8.5 8.6; do
    "$PHPRT" --root "$root" audit "php@$series" --json >"$LOG_DIR/audit-$series.json" 2>"$LOG_DIR/audit-$series.err" || true
    if python3 - "$LOG_DIR/audit-$series.json" <<'PY'
import json,sys
r=json.load(open(sys.argv[1]))
comps = r.get("components") or []
lz4=[c for c in comps if c.get("id")=="component:lz4"]
assert lz4, "no component:lz4 in audit"
c=lz4[0]
states={o["option"]:o["state"] for o in c["options"]}
assert states, "lz4 has no options"
bad=[o for o,s in states.items() if s not in ("configure","features","ignored")]
assert not bad, bad
assert not c.get("stale"), c.get("stale")
print("lz4 options:", states)
PY
    then ok "audit php@$series lz4 选项全部处置"
    else bad "audit php@$series lz4 有未处置项"; fi
  done
}

# ---------------------------------------------------------------- 入口
MODE="${1:-all}"
if [ "${FAST:-0}" = 1 ]; then
  run_static; run_plan; run_php_small; run_v13
elif [ "${MATRIX:-0}" = 1 ]; then
  run_matrix; run_audit
else
  run_static; run_plan; run_php_small; run_v13; run_matrix; run_audit
fi

echo ""
echo "==== 汇总 ===="
echo "PASS=$PASS FAIL=$FAIL"
if [ "$FAIL" -gt 0 ]; then
  printf 'FAILED: %s\n' "${FAILED[@]}"
  exit 1
fi
echo "ALL PASS"
