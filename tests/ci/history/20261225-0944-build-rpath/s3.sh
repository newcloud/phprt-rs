#!/usr/bin/env bash
# 场景 3：PHP 8.5 CLI，product-local，含 shared 依赖 curl / openssl；
# 安装、env -i 运行、整树移动后运行、phpize 组件增量构建、php-config --ldflags 记录。
set -uo pipefail

HERE="$(cd "$(dirname "${BASH_SOURCE[0]}")" && pwd)"
REPO="$(cd "$HERE/../../../.." && pwd)"
PHPRT="${PHPRT:-$HOME/.cargo/target/debug/phprt}"
BASE="${BASE:-/tmp/opencode/ldpath}"
ROOT="$BASE/s3"
OPT="${OPT:-/home/z/testphp/ldpath-opt}"
BUILD="${BUILD:-/home/z/testphp/ldpath-build/s3}"
LOG_DIR="${LOG_DIR:-$BASE/logs}"
LOG="$LOG_DIR/s3-install.log"
ADD_LOG="$LOG_DIR/s3-add-ffi.log"
SAMPLE="$LOG_DIR/s3-env-samples.log"
DONE="$LOG_DIR/s3.sample.done"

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

echo "== install php@8.5 (minimal components curl + openssl) =="
"$PHPRT" --root "$ROOT" install php@8.5 --sapi cli \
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
[ -x "$TREE/bin/php" ] || bad "缺少 $TREE/bin/php"

modules=$("$TREE/bin/php" -m 2>&1 || true)
echo "$modules" | grep -qix 'curl' && ok "php -m 含 curl" || bad "php -m 缺 curl"
echo "$modules" | grep -qix 'openssl' && ok "php -m 含 openssl" || bad "php -m 缺 openssl"
if echo "$modules" | grep -qix 'FFI'; then
    echo "note: FFI 已在初始安装中启用"
fi

curl_out=$(env -i "$TREE/bin/php" -r 'echo curl_version()["version"], "\n";' 2>&1 || true)
printf '%s\n' "$curl_out" >"$LOG_DIR/s3-curl-version.txt"
echo "$curl_out" | grep -Eq '^[0-9]+\.[0-9]+' && ok "env -i php 输出 curl 版本: $curl_out" || bad "env -i curl 版本失败: $curl_out"

# 安装树里所有非软链 ELF 都不允许带 opt 绝对 rpath。
abs_rpath="$LOG_DIR/s3-opt-rpath.txt"
: >"$abs_rpath"
while IFS= read -r -d '' file; do
    [ -L "$file" ] && continue
    magic=$(head -c 4 "$file" 2>/dev/null | od -An -tx1 | tr -d ' \n')
    [ "$magic" = "7f454c46" ] || continue
    line=$(readelf -d "$file" 2>/dev/null | grep -E 'RPATH|RUNPATH' || true)
    case "$line" in
        *"$OPT"*) printf '%s: %s\n' "$file" "$line" >>"$abs_rpath" ;;
    esac
done < <(find "$TREE" -type f -print0)
if [ -s "$abs_rpath" ]; then
    bad "安装树残留指向 opt 的 rpath，见 $abs_rpath"
else
    ok "安装树无 opt 绝对 rpath"
fi

# 入口 rpath 是 $ORIGIN 相对路径。
entry_rpath=$(readelf -d "$TREE/bin/php" | sed -n 's/.*(RPATH).*\[\(.*\)\]/\1/p')
printf '%s\n' "$entry_rpath" >"$LOG_DIR/s3-entry-rpath.txt"
case "$entry_rpath" in
    *'$ORIGIN'*) ok "bin/php RPATH=$entry_rpath" ;;
    *) bad "bin/php RPATH 不是 \$ORIGIN: $entry_rpath" ;;
esac

# dep 产物 rpath：libcurl / openssl 的共享库自身带依赖闭包目录，清空 LD_LIBRARY_PATH 的 ldd 无 not found。
dep_check="$LOG_DIR/s3-dep-rpath.txt"
dep_summary="$LOG_DIR/s3-dep-rpath-summary.txt"
: >"$dep_check"
: >"$dep_summary"
for dep in libcurl; do
    prefix=$(ls -d "$OPT/$dep"-*/ 2>/dev/null | tail -1)
    if [ -z "$prefix" ]; then
        bad "找不到 opt/$dep 前缀"
        continue
    fi
    for so in "$prefix"lib/*.so.*; do
        [ -f "$so" ] && [ ! -L "$so" ] || continue
        {
            echo "== $so"
            readelf -d "$so" | grep -E 'NEEDED|RPATH|RUNPATH' || true
            env -u LD_LIBRARY_PATH ldd "$so" 2>&1 | grep -E 'not found|=>' | head -20 || true
        } >>"$dep_check"
        missing=$(env -u LD_LIBRARY_PATH ldd "$so" 2>&1 | grep 'not found' || true)
        if [ -n "$missing" ]; then
            bad "$(basename "$so") ldd not found: $missing"
        fi
        if readelf -d "$so" | grep -q 'RPATH'; then
            rp=$(readelf -d "$so" | sed -n 's/.*(RPATH).*\[\(.*\)\]/\1/p')
            echo "$so RPATH=$rp" >>"$dep_summary"
            for need in nghttp2 libidn2 libunistring openssl zlib; do
                case "$rp" in
                    *"$need"*) ;;
                    *) bad "libcurl RPATH 缺依赖闭包 $need" ;;
                esac
            done
        else
            bad "$(basename "$so") 没有 RPATH"
        fi
        break
    done
done
ok "dep 共享库 rpath 记录见 $dep_check"

# 整树移动后仍可运行。
mv "$TREE" "$BASE/s3-moved-tree"
moved_out=$(env -i "$BASE/s3-moved-tree/bin/php" -r 'echo PHP_VERSION, " ", curl_version()["version"], "\n";' 2>&1 || true)
printf '%s\n' "$moved_out" >"$LOG_DIR/s3-moved.txt"
mv "$BASE/s3-moved-tree" "$TREE"
echo "$moved_out" | grep -q '^8\.5\.' && ok "整树移动后运行: $moved_out" || bad "整树移动后运行失败: $moved_out"

# phpize 链路：用安装树的 phpize 通过 phprt 组件流程构建 shared 扩展 ffi。
"$PHPRT" --root "$ROOT" add php@8.5 'ffi=mode:shared' --offline --no-refresh --ui plain --parallel 8 >"$ADD_LOG" 2>&1
rc=$?
if [ $rc -ne 0 ]; then
    bad "phprt add ffi 失败（rc=$rc），见 $ADD_LOG"
    tail -40 "$ADD_LOG"
else
    modules=$("$TREE/bin/php" -m 2>&1 || true)
    echo "$modules" | grep -qix 'FFI' && ok "shared 组件 ffi 构建并加载" || bad "FFI 未出现在 php -m"
    ext=$(find "$TREE/lib/php/extensions" -name 'ffi.so' 2>/dev/null | head -1)
    [ -n "$ext" ] && ok "ffi.so: $ext" || bad "未生成 ffi.so"
fi

# 构建期子进程环境采样：宿主本身没有 LD_LIBRARY_PATH，因此任何记录都是 phprt 注入。
if [ -s "$SAMPLE" ]; then
    bad "构建子进程环境出现 LD_LIBRARY_PATH，见 $SAMPLE"
else
    ok "构建子进程环境未出现 LD_LIBRARY_PATH"
fi

# 记录 php-config --ldflags（第 7 节第 3 条：允许带出 opt 绝对 rpath，只记录）。
"$TREE/bin/php-config" --ldflags >"$LOG_DIR/s3-php-config-ldflags.txt" 2>&1 || true
echo "php-config --ldflags: $(cat "$LOG_DIR/s3-php-config-ldflags.txt")"

if [ $fail -eq 0 ]; then
    echo "PASS s3"
else
    echo "FAIL s3"
fi
exit $fail
