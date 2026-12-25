#!/usr/bin/env bash
# 场景 5：PHP 8.5 --static；安装成功，bin/php 不动态链接 opt 里的库。
set -uo pipefail
HERE="$(cd "$(dirname "${BASH_SOURCE[0]}")" && pwd)"
REPO="$(cd "$HERE/../../../.." && pwd)"
PHPRT="${PHPRT:-$HOME/.cargo/target/debug/phprt}"
BASE="${BASE:-/tmp/opencode/ldpath}"
ROOT="$BASE/s5"
OPT="${OPT:-/home/z/testphp/ldpath-opt}"
BUILD="${BUILD:-/home/z/testphp/ldpath-build/s5}"
LOG_DIR="${LOG_DIR:-$BASE/logs}"
LOG="$LOG_DIR/s5-install.log"
SAMPLE="$LOG_DIR/s5-env-samples.log"
DONE="$LOG_DIR/s5.sample.done"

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
dependency_layout = "product-local"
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

"$PHPRT" --root "$ROOT" install php@8.5 --static --sapi cli \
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

TREE="$ROOT/.phprt/php-8.5.14"
modules=$("$TREE/bin/php" -m 2>&1 || true)
echo "$modules" | grep -qix curl && ok "php -m 含 curl" || bad "php -m 缺 curl"
echo "$modules" | grep -qix openssl && ok "php -m 含 openssl" || bad "php -m 缺 openssl"
out=$(env -i "$TREE/bin/php" -r 'echo PHP_VERSION, " ", curl_version()["version"], "\n";' 2>&1 || true)
echo "$out" | grep -q '^8\.5\.' && ok "env -i 运行: $out" || bad "env -i 运行失败: $out"

readelf -d "$TREE/bin/php" >"$LOG_DIR/s5-php-dynamic.txt"
if grep -E 'RPATH|RUNPATH' "$LOG_DIR/s5-php-dynamic.txt" | grep -qF "$OPT"; then
    bad "bin/php 仍有指向 opt 的 rpath"
else
    ok "bin/php 无指向 opt 的 rpath"
fi
if env -u LD_LIBRARY_PATH ldd "$TREE/bin/php" 2>&1 | grep -qF "$OPT"; then
    bad "bin/php ldd 依赖 opt 里的库"
else
    ok "bin/php 不动态链接 opt 里的库"
fi
# static 依赖本身也不能带出指向 opt 的共享库依赖。
if env -u LD_LIBRARY_PATH ldd "$TREE/bin/php" 2>&1 | grep -q 'not found'; then
    bad "bin/php ldd 有 not found"
else
    ok "bin/php ldd 无 not found"
fi
if [ -s "$SAMPLE" ]; then bad "构建子进程出现 LD_LIBRARY_PATH，见 $SAMPLE"; else ok "构建子进程无 LD_LIBRARY_PATH"; fi

[ $fail -eq 0 ] && echo "PASS s5" || echo "FAIL s5"
exit $fail
