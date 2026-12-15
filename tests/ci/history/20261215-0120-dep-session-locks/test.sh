#!/usr/bin/env bash
# 临时 root 离线构建 nginx@1.30，验证依赖工作区/session 恢复与 product / dep 锁等待提示。
set -euo pipefail
cd "$(dirname "$0")/../../../.."
ROOT=/tmp/opencode/newlayout-session-check
DOWNLOADS=${DOWNLOADS:-/home/z/testphp/downloads}
BIN=${PHPRT_BIN:-/home/z/.cargo/target/debug/phprt}
rm -rf "$ROOT"
mkdir -p "$ROOT"
cargo build -q
common=(--root "$ROOT" --recipes "$PWD/recipes" --download-dir "$DOWNLOADS"
  --build-dir "$ROOT/.phprt/build" --opt-dir "$ROOT/.phprt/opt")

"$BIN" "${common[@]}" install nginx@1.30 --offline --ui plain --parallel 8 \
  > /tmp/opencode/session-initial.log 2>&1
test -f "$ROOT/.phprt/build/.locks/product-nginx@1.30.lock"
ls "$ROOT/.phprt/opt" | grep -Eq '^pcre2-10\.49-[0-9a-f]{8}$'
ls "$ROOT/.phprt/build/deps/src/pcre2" | grep -Eq '^pcre2-10\.49-[0-9a-f]{8}$'
test -f "$ROOT"/.phprt/build/deps/src/pcre2/*/build-session
test ! -e "$ROOT/.phprt/build/.lock"
test ! -e "$ROOT/.phprt/opt/.lock"

# 删除 pcre2 opt 前缀，持有 dep 锁 4 秒，验证等待提示 + 保留工作区恢复。
PCRE_OPT=$(ls -d "$ROOT"/.phprt/opt/pcre2-10.49-* | head -1)
PCRE_LOCK="$ROOT/.phprt/build/.locks/dep-pcre2-10.49-${PCRE_OPT##*-}.lock"
rm -rf "$PCRE_OPT"
python3 - "$PCRE_LOCK" <<'PY' &
import fcntl, sys, time
f = open(sys.argv[1], "w")
fcntl.flock(f, fcntl.LOCK_EX)
time.sleep(4)
PY
holder=$!
sleep 0.5
"$BIN" "${common[@]}" install nginx@1.30 --offline --ui plain --parallel 8 --reinstall \
  > /tmp/opencode/session-lock.log 2>&1
wait "$holder"
grep -q "等待锁：$PCRE_LOCK" /tmp/opencode/session-lock.log
grep -q 'pcre2 10.49 (shared) build' /tmp/opencode/session-lock.log
! grep -q 'pcre2 10.49 (shared) configure' /tmp/opencode/session-lock.log
test -d "$PCRE_OPT"
test "$(grep -c '^===== ' "$ROOT"/.phprt/build/logs/dep-pcre2-10.49-shared-*.log)" = 2

# 持有 product 锁，验证等待提示。
PRODUCT_LOCK="$ROOT/.phprt/build/.locks/product-nginx@1.30.lock"
python3 - "$PRODUCT_LOCK" <<'PY' &
import fcntl, sys, time
f = open(sys.argv[1], "w")
fcntl.flock(f, fcntl.LOCK_EX)
time.sleep(3)
PY
holder=$!
sleep 0.4
"$BIN" "${common[@]}" install nginx@1.30 --offline --ui plain \
  > /tmp/opencode/session-product-lock.log 2>&1
wait "$holder"
grep -q "等待锁：$PRODUCT_LOCK" /tmp/opencode/session-product-lock.log
echo ok
