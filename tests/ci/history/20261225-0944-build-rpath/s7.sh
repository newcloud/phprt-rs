#!/usr/bin/env bash
# 场景 7：FrankenPHP 1.14 + PHP 8.6 ZTS（复用场景 4 的 PHP 树）。
set -uo pipefail
HERE="$(cd "$(dirname "${BASH_SOURCE[0]}")" && pwd)"
REPO="$(cd "$HERE/../../../.." && pwd)"
PHPRT="${PHPRT:-$HOME/.cargo/target/debug/phprt}"
BASE="${BASE:-/tmp/opencode/ldpath}"
ROOT="$BASE/s7"
OPT="${OPT:-/home/z/testphp/ldpath-opt}"
BUILD="${BUILD:-/home/z/testphp/ldpath-build/s7}"
LOG_DIR="${LOG_DIR:-$BASE/logs}"
LOG="$LOG_DIR/s7-install.log"
SAMPLE="$LOG_DIR/s7-env-samples.log"
DONE="$LOG_DIR/s7.sample.done"

fail=0
ok() { echo "PASS $*"; }
bad() { echo "FAIL $*"; fail=1; }

PHP_TREE="${PHP_TREE:-$(cat "$LOG_DIR/s4-tree.txt" 2>/dev/null || true)}"
if [ -z "$PHP_TREE" ] || [ ! -x "$PHP_TREE/bin/php-config" ]; then
    PHP_TREE=$(ls -d "$BASE"/s4/.phprt/php-8.6.* 2>/dev/null | grep -v backup | sort -V | tail -1 || true)
fi
if [ -z "$PHP_TREE" ] || [ ! -x "$PHP_TREE/bin/php-config" ]; then
    bad "需要场景 4 的 PHP 8.6 ZTS embed 树（PHP_TREE）"
    exit 1
fi

rm -rf "$ROOT"
if [[ "${FRESH:-0}" == 1 ]]; then chmod -R u+w "$BUILD" 2>/dev/null || true; rm -rf "$BUILD"; fi
mkdir -p "$ROOT" "$OPT" "$BUILD" "$LOG_DIR"
cat >"$ROOT/phprt.toml" <<TOML
resources = "$REPO"
download_dir = "/home/z/testphp/downloads"
local_build_dir = "$BUILD"
opt_dir = "$OPT"
parallel = 8
enable_github_proxy_download = "enable"
goproxy_enable = "enable"
goproxy = "https://goproxy.cn,direct"
dependency_layout = "product-local"
TOML

rm -f "$SAMPLE" "$DONE"
(
    while [ ! -f "$DONE" ]; do
        for name in make cmake gcc g++ go xcaddy sh; do
            for p in $(pgrep -x "$name" 2>/dev/null); do
                line=$( { tr '\0' '\n' < "/proc/$p/environ"; } 2>/dev/null | grep '^LD_LIBRARY_PATH=.' || true)
                case "$line" in
                    *"$OPT"*) printf '%s %s\n' "$name" "$line" >>"$SAMPLE" ;;
                esac
            done
        done
        sleep 0.2
    done
) &
sampler=$!

# Go 工具源码自带 riscv ELF 测试夹具；当前宿主 GNU strip 不识别它，工具节点的
# Build Environment Strip 会因此失败（与本方案无关，已知环境问题），这里关闭它。
"$PHPRT" --root "$ROOT" install frankenphp@1.14 --php-path="$PHP_TREE" \
    --no-strip-build-environment --no-refresh --ui plain --parallel 8 >"$LOG" 2>&1
rc=$?
touch "$DONE"
wait "$sampler" 2>/dev/null || true
if [ $rc -ne 0 ]; then
    bad "install 失败（rc=$rc），见 $LOG"
    tail -50 "$LOG"
    exit 1
fi
ok "install 成功"

TREE=$(ls -d "$ROOT"/.phprt/frankenphp-1.14.* 2>/dev/null | grep -v backup | sort -V | tail -1)
[ -n "$TREE" ] && [ -x "$TREE/bin/frankenphp" ] || { bad "找不到 frankenphp 安装树"; exit 1; }
printf '%s\n' "$TREE" >"$LOG_DIR/s7-tree.txt"
"$TREE/bin/frankenphp" version >"$LOG_DIR/s7-version.txt" 2>&1
rc=$?
if [ $rc -eq 0 ]; then
    ok "frankenphp version: $(tr '\n' ' ' <"$LOG_DIR/s7-version.txt")"
else
    bad "frankenphp version 失败"
    cat "$LOG_DIR/s7-version.txt"
fi
phpver=$(env -i "$TREE/bin/frankenphp" php-cli -r 'echo PHP_VERSION, " ", PHP_ZTS ? "ZTS" : "NTS", "\n";' 2>&1 || true)
printf '%s\n' "$phpver" >"$LOG_DIR/s7-phpver.txt"
echo "$phpver" | grep -q 'ZTS' && ok "frankenphp php-cli: $phpver" || bad "frankenphp php-cli 失败: $phpver"
if env -u LD_LIBRARY_PATH ldd "$TREE/bin/frankenphp" 2>&1 | grep -q 'not found'; then
    bad "frankenphp ldd 有 not found"
else
    ok "frankenphp ldd 无 not found"
fi
if [ -s "$SAMPLE" ]; then bad "构建子进程出现 LD_LIBRARY_PATH，见 $SAMPLE"; else ok "构建子进程无 LD_LIBRARY_PATH"; fi

[ $fail -eq 0 ] && echo "PASS s7" || echo "FAIL s7"
exit $fail
