#!/usr/bin/env bash
# 场景 4：PHP 8.6 ZTS + embed，shared-opt；入口 rpath 指向 opt。
set -uo pipefail
HERE="$(cd "$(dirname "${BASH_SOURCE[0]}")" && pwd)"
REPO="$(cd "$HERE/../../../.." && pwd)"
PHPRT="${PHPRT:-$HOME/.cargo/target/debug/phprt}"
BASE="${BASE:-/tmp/opencode/ldpath}"
ROOT="$BASE/s4"
OPT="${OPT:-/home/z/testphp/ldpath-opt}"
BUILD="${BUILD:-/home/z/testphp/ldpath-build/s4}"
LOG_DIR="${LOG_DIR:-$BASE/logs}"
LOG="$LOG_DIR/s4-install.log"
SAMPLE="$LOG_DIR/s4-env-samples.log"
DONE="$LOG_DIR/s4.sample.done"

fail=0
ok() { echo "PASS $*"; }
bad() { echo "FAIL $*"; fail=1; }

rm -rf "$ROOT"
[[ "${FRESH:-0}" == 1 ]] && rm -rf "$BUILD"
mkdir -p "$ROOT" "$OPT" "$BUILD" "$LOG_DIR"
cat >"$ROOT/phprt.toml" <<TOML
resources = "$REPO"
download_dir = "/home/z/testphp/downloads"
local_build_dir = "$BUILD"
opt_dir = "$OPT"
parallel = 8
enable_github_proxy_download = "enable"
dependency_layout = "shared-opt"
TOML

rm -f "$SAMPLE" "$DONE"
(
    while [ ! -f "$DONE" ]; do
        for name in make cmake gcc cc1 cc1plus sh phpize php-config; do
            for p in $(pgrep -x "$name" 2>/dev/null); do
                line=$( { tr '\0' '\n' <"/proc/$p/environ"; } 2>/dev/null | grep '^LD_LIBRARY_PATH=.' || true)
                case "$line" in
                    *"$OPT"*) printf '%s %s\n' "$name" "$line" >>"$SAMPLE" ;;
                esac
            done
        done
        sleep 0.2
    done
) &
sampler=$!

"$PHPRT" --root "$ROOT" install php@8.6 --sapi cli,embed --thread-safety zts \
    --disable-default-component all --component curl --component openssl \
    --no-refresh --offline --ui plain --parallel 8 >"$LOG" 2>&1
rc=$?
touch "$DONE"
wait "$sampler" 2>/dev/null || true
if [ $rc -ne 0 ]; then
    bad "install 失败（rc=$rc），见 $LOG"
    tail -40 "$LOG"
    exit 1
fi
ok "install 成功"

TREE=$(ls -d "$ROOT"/.phprt/php-8.6.* 2>/dev/null | grep -v backup | sort -V | tail -1)
[ -n "$TREE" ] && [ -x "$TREE/bin/php" ] || { bad "找不到 php 8.6 安装树"; exit 1; }
printf '%s\n' "$TREE" >"$LOG_DIR/s4-tree.txt"
ok "安装树 $TREE"

[ -f "$TREE/lib/libphp.so" ] && ok "存在 lib/libphp.so" || bad "缺少 lib/libphp.so"
php_info=$("$TREE/bin/php" -i 2>/dev/null || true)
if grep -q 'Thread Safety => enabled' <<<"$php_info"; then
    ok "ZTS enabled"
else
    bad "不是 ZTS"
fi
modules=$("$TREE/bin/php" -m 2>&1 || true)
echo "$modules" | grep -qix curl && ok "php -m 含 curl" || bad "php -m 缺 curl"
echo "$modules" | grep -qix openssl && ok "php -m 含 openssl" || bad "php -m 缺 openssl"

for elf in "$TREE/bin/php" "$TREE/lib/libphp.so"; do
    rp=$(readelf -d "$elf" 2>/dev/null | grep -E 'RPATH|RUNPATH' || true)
    printf '%s: %s\n' "$elf" "$rp" >>"$LOG_DIR/s4-entry-rpath.txt"
    case "$rp" in
        *"$OPT"*) ok "$(basename "$elf") rpath 指向 opt" ;;
        *) bad "$(basename "$elf") rpath 没指向 opt: $rp" ;;
    esac
done

[ ! -d "$TREE/lib/phprt" ] && ok "shared-opt 不复制 lib/phprt" || bad "shared-opt 仍存在 lib/phprt"
if [ -s "$SAMPLE" ]; then bad "构建子进程出现 LD_LIBRARY_PATH，见 $SAMPLE"; else ok "构建子进程无 LD_LIBRARY_PATH"; fi

[ $fail -eq 0 ] && echo "PASS s4" || echo "FAIL s4"
exit $fail
