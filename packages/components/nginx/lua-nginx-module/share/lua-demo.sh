#!/usr/bin/env bash
# lua-nginx-module 最小自测：启动真实 nginx，检查 Lua 端点和产品树 share/lua/5.1。
# 用法：NGINX_TREE=/path/.phprt/nginx-1.31.11 bash lua-demo.sh
set -euo pipefail
HERE="$(cd "$(dirname "${BASH_SOURCE[0]}")" && pwd)"
NGINX_TREE="${NGINX_TREE:?需要 NGINX_TREE（已装 lua-nginx-module 的 nginx 安装树）}"
PORT="${PORT:-18231}"
WORK="${WORK:-/tmp/opencode/lua-nginx-share-demo}"

mod="$NGINX_TREE/modules/ngx_http_lua_module.so"
[ -x "$NGINX_TREE/sbin/nginx" ] || { echo "缺少 $NGINX_TREE/sbin/nginx" >&2; exit 1; }
[ -f "$mod" ] || { echo "缺少 $mod（dynamic 模式需要 --component lua-nginx-module）" >&2; exit 1; }
[ -f "$NGINX_TREE/share/lua/5.1/resty/core.lua" ] || { echo "缺少产品树 share/lua/5.1/resty/core.lua" >&2; exit 1; }
[ -f "$NGINX_TREE/.phprt-files.json" ] || { echo "缺少 .phprt-files.json" >&2; exit 1; }
grep -q 'share/lua/5.1' "$NGINX_TREE/.phprt-files.json" || { echo "清单缺少 share/lua/5.1" >&2; exit 1; }

rm -rf "$WORK"; mkdir -p "$WORK"
sed -e "s|@LOAD_MODULE@|load_module modules/ngx_http_lua_module.so;|" \
    -e "s|@ERROR_LOG@|$WORK/error.log|" \
    -e "s|@TMP_DIR@|$WORK|g" \
    -e "s|@PORT@|$PORT|" \
    "$HERE/nginx-lua.conf.example" > "$WORK/nginx.conf"
trap '[ -f "$WORK/nginx.pid" ] && "$NGINX_TREE/sbin/nginx" -p "$NGINX_TREE" -c "$WORK/nginx.conf" -s stop >/dev/null 2>&1 || true' EXIT

"$NGINX_TREE/sbin/nginx" -p "$NGINX_TREE" -c "$WORK/nginx.conf"
sleep 1
ping="$(curl -s -o /dev/null -w '%{http_code}' "http://127.0.0.1:$PORT/ping")"
body="$(curl -s "http://127.0.0.1:$PORT/lua")"
echo "ping=$ping"
echo "$body"
[ "$ping" = "200" ] || { echo "FAIL ping=$ping" >&2; exit 1; }
grep -q 'lua-ok-3-a+b+c' <<<"$body" || { echo "FAIL lua output" >&2; exit 1; }
grep -q 'match-table:' <<<"$body" || { echo "FAIL ngx.re.match output" >&2; exit 1; }
echo "PASS lua-nginx-module"
