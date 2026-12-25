#!/usr/bin/env bash
# 场景 6：nginx 1.29 默认 bundle（含 xcrypt）；nginx -V 和 env -i nginx -t。
set -uo pipefail
HERE="$(cd "$(dirname "${BASH_SOURCE[0]}")" && pwd)"
REPO="$(cd "$HERE/../../../.." && pwd)"
PHPRT="${PHPRT:-$HOME/.cargo/target/debug/phprt}"
BASE="${BASE:-/tmp/opencode/ldpath}"
ROOT="$BASE/s6"
OPT="${OPT:-/home/z/testphp/ldpath-opt}"
BUILD="${BUILD:-/home/z/testphp/ldpath-build/s6}"
LOG_DIR="${LOG_DIR:-$BASE/logs}"
LOG="$LOG_DIR/s6-install.log"
SAMPLE="$LOG_DIR/s6-env-samples.log"
DONE="$LOG_DIR/s6.sample.done"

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
        for name in make cmake gcc cc1 cc1plus sh; do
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

"$PHPRT" --root "$ROOT" install nginx@1.29 \
    --no-refresh --ui plain --parallel 8 >"$LOG" 2>&1
rc=$?
touch "$DONE"
wait "$sampler" 2>/dev/null || true
if [ $rc -ne 0 ]; then
    bad "install 失败（rc=$rc），见 $LOG"
    tail -40 "$LOG"
    exit 1
fi
ok "install 成功"

TREE=$(ls -d "$ROOT"/.phprt/nginx-1.29.* 2>/dev/null | grep -v backup | sort -V | tail -1)
[ -n "$TREE" ] && [ -x "$TREE/sbin/nginx" ] || { bad "找不到 nginx 安装树"; exit 1; }
printf '%s\n' "$TREE" >"$LOG_DIR/s6-tree.txt"
"$TREE/sbin/nginx" -V >"$LOG_DIR/s6-nginx-V.txt" 2>&1 && ok "nginx -V 正常" || bad "nginx -V 失败"
mkdir -p "$BASE/s6-nginx-t/body"
cat >"$BASE/s6-nginx-t/nginx.conf" <<CONF
error_log $BASE/s6-nginx-t/error.log;
pid $BASE/s6-nginx-t/nginx.pid;
events { worker_connections 16; }
http {
    access_log off;
    client_body_temp_path $BASE/s6-nginx-t/body;
    proxy_temp_path $BASE/s6-nginx-t/proxy;
    fastcgi_temp_path $BASE/s6-nginx-t/fastcgi;
    uwsgi_temp_path $BASE/s6-nginx-t/uwsgi;
    scgi_temp_path $BASE/s6-nginx-t/scgi;
    server { listen 127.0.0.1:18080; }
}
CONF
if env -i "$TREE/sbin/nginx" -t -c "$BASE/s6-nginx-t/nginx.conf" >"$LOG_DIR/s6-nginx-t.txt" 2>&1; then
    ok "env -i nginx -t 正常（高端口测试配置，避开非 root 不能绑 80）"
else
    bad "env -i nginx -t 失败"
    cat "$LOG_DIR/s6-nginx-t.txt"
fi
# 验证 xcrypt feature 生效（-lcrypt 静态链进 libcrypt.a，不依赖宿主 libcrypt.so）
if grep -q 'libxcrypt' "$LOG_DIR/s6-nginx-V.txt"; then
    ok "nginx -V 含 libxcrypt ld-opt"
else
    bad "nginx -V 未包含 libxcrypt ld-opt（xcrypt feature 未生效？）"
fi
if env -u LD_LIBRARY_PATH ldd "$TREE/sbin/nginx" 2>&1 | grep -q 'libcrypt\.so'; then
    bad "nginx 动态依赖宿主 libcrypt.so"
else
    ok "nginx 未动态依赖 libcrypt.so（xcrypt 静态链入）"
fi
if env -u LD_LIBRARY_PATH ldd "$TREE/sbin/nginx" 2>&1 | grep -q 'not found'; then
    bad "nginx ldd 有 not found"
else
    ok "nginx ldd 无 not found"
fi
if [ -s "$SAMPLE" ]; then bad "构建子进程出现 LD_LIBRARY_PATH，见 $SAMPLE"; else ok "构建子进程无 LD_LIBRARY_PATH"; fi

[ $fail -eq 0 ] && echo "PASS s6" || echo "FAIL s6"
exit $fail
