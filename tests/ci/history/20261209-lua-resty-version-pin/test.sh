#!/usr/bin/env bash
# 2026-12-09 修复 lua-nginx-module / lua-resty-core 版本配对。
#
# lua-resty-core 0.1.32 的 resty.core 用相等判断校验 ngx_lua 版本，只接受
# lua-nginx-module 0.10.29；catalog 原来默认取线内最大的 0.10.31，nginx 启动时
# `require "resty.core"` 失败。本脚本确认默认选择已经是 0.10.29，并跑一次真实启动。
set -euo pipefail
cd "$(dirname "$0")/../../../.."

TREE=.phprt/nginx-1.31.10
CONF=/tmp/phprt-lua-resty.conf
PIDFILE=/tmp/phprt-lua-resty.pid
PORT=18087

echo "== 1. plan 解析出的版本 =="
cargo run -q -- plan nginx@1.31 --component lua-nginx-module --json > /tmp/phprt-lua-plan.json
python3 - <<'PY'
import json

plan = json.load(open("/tmp/phprt-lua-plan.json"))
want = {
    "component:lua-nginx-module": "0.10.29",
    "dep:lua-resty-core": "0.1.32",
}
seen = {}


def walk(node):
    if isinstance(node, dict):
        if node.get("id") in want:
            seen[node["id"]] = node.get("version")
        for value in node.values():
            walk(value)
    elif isinstance(node, list):
        for value in node:
            walk(value)


walk(plan)
for key, version in want.items():
    got = seen.get(key)
    assert got == version, f"{key}: 期望 {version}，实际 {got}"
print("ok", want)
PY

echo "== 2. 重新构建（模块 0.10.29）=="
cargo run -q -- install nginx@1.31 --offline --reinstall --component lua-nginx-module
"$TREE/sbin/nginx" -V 2>&1 | tr ' ' '\n' | grep -E 'lua-nginx-module/' | grep -q 'v0\.10\.29' \
  || { echo "nginx -V 里不是 lua-nginx-module v0.10.29"; exit 1; }

echo "== 3. 启动并执行 resty.core =="
cat > "$CONF" <<EOF
pid $PIDFILE;
error_log /tmp/phprt-lua-resty-error.log notice;
events { worker_connections 16; }
http {
    client_body_temp_path /tmp/phprt-lua-body;
    proxy_temp_path /tmp/phprt-lua-proxy;
    fastcgi_temp_path /tmp/phprt-lua-fastcgi;
    uwsgi_temp_path /tmp/phprt-lua-uwsgi;
    scgi_temp_path /tmp/phprt-lua-scgi;
    server {
        listen 127.0.0.1:$PORT;
        location = /lua {
            content_by_lua_block {
                require "resty.core"
                ngx.say("lua-ok ", ngx.config.ngx_lua_version)
            }
        }
    }
}
EOF
"$TREE/sbin/nginx" -c "$CONF"
trap '"$TREE/sbin/nginx" -c "$CONF" -s quit >/dev/null 2>&1 || true' EXIT
sleep 1
out=$(curl -s -m 2 "http://127.0.0.1:$PORT/lua")
echo "$out"
[ "$out" = "lua-ok 10029" ] || { echo "resty.core 没有正常执行"; exit 1; }
"$TREE/sbin/nginx" -c "$CONF" -s quit
trap - EXIT

echo "ok"
