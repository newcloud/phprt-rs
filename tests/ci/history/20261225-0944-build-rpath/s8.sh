#!/usr/bin/env bash
# 场景 8：全局安装（--global --prefix /tmp/opencode/ldpath/g），同场景 3 的配置。
set -uo pipefail
HERE="$(cd "$(dirname "${BASH_SOURCE[0]}")" && pwd)"
REPO="$(cd "$HERE/../../../.." && pwd)"
PHPRT="${PHPRT:-$HOME/.cargo/target/debug/phprt}"
BASE="${BASE:-/tmp/opencode/ldpath}"
ROOT="$BASE/s8"
PREFIX="$BASE/g"
OPT="${OPT:-/home/z/testphp/ldpath-opt}"
BUILD="${BUILD:-/home/z/testphp/ldpath-build/s8}"
LOG_DIR="${LOG_DIR:-$BASE/logs}"
LOG="$LOG_DIR/s8-install.log"
ADD_LOG="$LOG_DIR/s8-add-ffi.log"
SAMPLE="$LOG_DIR/s8-env-samples.log"
DONE="$LOG_DIR/s8.sample.done"

fail=0
ok() { echo "PASS $*"; }
bad() { echo "FAIL $*"; fail=1; }

rm -rf "$ROOT" "$PREFIX"
[[ "${FRESH:-0}" == 1 ]] && rm -rf "$BUILD"
mkdir -p "$ROOT" "$OPT" "$BUILD" "$LOG_DIR"
cat >"$ROOT/phprt.toml" <<TOML
resources = "$REPO"
download_dir = "/home/z/testphp/downloads"
global_build_dir = "$BUILD"
global_opt_dir = "$OPT"
global_backup_dir = "$BUILD-backup"
parallel = 8
enable_github_proxy_download = "enable"
goproxy_enable = "enable"
goproxy = "https://goproxy.cn,direct"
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

"$PHPRT" --root "$ROOT" --global --prefix "$PREFIX" install php@8.5 --sapi cli \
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

[ -x "$PREFIX/bin/php" ] || { bad "缺少 $PREFIX/bin/php"; exit 1; }
modules=$("$PREFIX/bin/php" -m 2>&1 || true)
echo "$modules" | grep -qix curl && ok "php -m 含 curl" || bad "php -m 缺 curl"
echo "$modules" | grep -qix openssl && ok "php -m 含 openssl" || bad "php -m 缺 openssl"
curl_out=$(env -i "$PREFIX/bin/php" -r 'echo curl_version()["version"], "\n";' 2>&1 || true)
echo "$curl_out" | grep -Eq '^[0-9]+\.[0-9]+' && ok "env -i curl: $curl_out" || bad "env -i curl 失败: $curl_out"

entry_rpath=$(readelf -d "$PREFIX/bin/php" | sed -n 's/.*(RPATH).*\[\(.*\)\]/\1/p')
case "$entry_rpath" in
    *'$ORIGIN'*) ok "bin/php RPATH=$entry_rpath" ;;
    *) bad "bin/php RPATH 不是 \$ORIGIN: $entry_rpath" ;;
esac

mv "$PREFIX" "$BASE/g-moved"
moved_out=$(env -i "$BASE/g-moved/bin/php" -r 'echo PHP_VERSION, " ", curl_version()["version"], "\n";' 2>&1 || true)
mv "$BASE/g-moved" "$PREFIX"
echo "$moved_out" | grep -q '^8\.5\.' && ok "整树移动后运行: $moved_out" || bad "整树移动后运行失败: $moved_out"

"$PHPRT" --root "$ROOT" --global --prefix "$PREFIX" add php@8.5 'ffi=mode:shared' \
    --offline --no-refresh --ui plain --parallel 8 >"$ADD_LOG" 2>&1
rc=$?
if [ $rc -ne 0 ]; then
    bad "global add ffi 失败（rc=$rc），见 $ADD_LOG"
    tail -40 "$ADD_LOG"
else
    "$PREFIX/bin/php" -m 2>&1 | grep -qix FFI && ok "shared 组件 ffi 加载" || bad "FFI 未加载"
fi
if [ -s "$SAMPLE" ]; then bad "构建子进程出现 LD_LIBRARY_PATH，见 $SAMPLE"; else ok "构建子进程无 LD_LIBRARY_PATH"; fi
"$PREFIX/bin/php-config" --ldflags >"$LOG_DIR/s8-php-config-ldflags.txt" 2>&1 || true
echo "php-config --ldflags: $(cat "$LOG_DIR/s8-php-config-ldflags.txt")"

[ $fail -eq 0 ] && echo "PASS s8" || echo "FAIL s8"
exit $fail
