#!/usr/bin/env bash
# ModSecurity lua feature + lua-nginx-module 联合自测：
# 要求 NGINX_TREE 同时装了 modsecurity（libmodsecurity 开 lua feature）和 lua-nginx-module。
# 用法：NGINX_TREE=/path/.phprt/nginx-1.31.11 bash lua-demo.sh
set -euo pipefail
HERE="$(cd "$(dirname "${BASH_SOURCE[0]}")" && pwd)"
NGINX_TREE="${NGINX_TREE:?需要 NGINX_TREE（装了 modsecurity lua feature 和 lua-nginx-module 的树）}"
PORT="${PORT:-18232}"
WORK="${WORK:-/tmp/opencode/modsecurity-lua-share-demo}"

for f in "$NGINX_TREE/sbin/nginx" \
         "$NGINX_TREE/modules/ngx_http_modsecurity_module.so" \
         "$NGINX_TREE/modules/ngx_http_lua_module.so" \
         "$NGINX_TREE/lib/phprt/libmodsecurity.so.3" \
         "$NGINX_TREE/lib/phprt/libluajit-5.1.so.2"; do
    [ -e "$f" ] || { echo "缺少 $f（需要 modsecurity 的 lua feature 和 lua-nginx-module）" >&2; exit 1; }
done
ldd "$NGINX_TREE/lib/phprt/libmodsecurity.so.3" | grep -q 'libluajit' \
    || { echo "FAIL libmodsecurity 未链接 libluajit（lua feature 未开）" >&2; exit 1; }

rm -rf "$WORK"; mkdir -p "$WORK"
cat > "$WORK/nginx.conf" <<CONF
load_module modules/ngx_http_lua_module.so;
load_module modules/ngx_http_modsecurity_module.so;
worker_processes 1;
pid $WORK/nginx.pid;
error_log $WORK/error.log info;
events { worker_connections 64; }
http {
    access_log off;
    client_body_temp_path $WORK/body;
    proxy_temp_path $WORK/proxy;
    fastcgi_temp_path $WORK/fastcgi;
    uwsgi_temp_path $WORK/uwsgi;
    scgi_temp_path $WORK/scgi;
    server {
        listen 127.0.0.1:$PORT;
        modsecurity on;
        modsecurity_rules '
            SecRuleEngine On
            SecRule ARGS "@rx attack" "id:1001,phase:2,deny,status:403,log"
            SecRuleScript $HERE/lua-rule.lua "id:1002,phase:1,deny,status:403,log"
        ';
        location = /ping { return 200 "pong\n"; }
        location = /lua {
            content_by_lua_block {
                local re = require("ngx.re")
                local parts = re.split("a,b,c", ",")
                ngx.say("lua-ok-" .. #parts .. "-" .. table.concat(parts, "+"))
            }
        }
    }
}
CONF
trap '[ -f "$WORK/nginx.pid" ] && "$NGINX_TREE/sbin/nginx" -p "$NGINX_TREE" -c "$WORK/nginx.conf" -s stop >/dev/null 2>&1 || true' EXIT

"$NGINX_TREE/sbin/nginx" -p "$NGINX_TREE" -c "$WORK/nginx.conf"
sleep 1
check() { # 描述 期望 实际
    if [ "$2" = "$3" ]; then echo "PASS $1 ($3)"; else echo "FAIL $1: 期望 $2 实际 $3" >&2; exit 1; fi
}
check "lua 正常请求" 200 "$(curl -s -o /dev/null -w '%{http_code}' "http://127.0.0.1:$PORT/lua")"
body="$(curl -s "http://127.0.0.1:$PORT/lua")"
grep -q 'lua-ok-3-a+b+c' <<<"$body" || { echo "FAIL lua body: $body" >&2; exit 1; }
echo "PASS lua 输出 ($body)"
check "WAF 规则拦截" 403 "$(curl -s -o /dev/null -w '%{http_code}' "http://127.0.0.1:$PORT/lua?q=attack")"
check "Lua 脚本拒绝 v1" 403 "$(curl -s -o /dev/null -w '%{http_code}' -H 'X-Api-Version: 1' "http://127.0.0.1:$PORT/lua")"
check "Lua 脚本放行 v2" 200 "$(curl -s -o /dev/null -w '%{http_code}' -H 'X-Api-Version: 2' "http://127.0.0.1:$PORT/lua")"
echo "PASS modsecurity lua + lua-nginx-module"
