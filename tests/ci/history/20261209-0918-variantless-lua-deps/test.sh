#!/usr/bin/env bash
# 不区分变体的 dep：nginx + lua-nginx-module（lua-resty-core / lua-resty-lrucache）。
# 在 phprtv3 仓库根执行；会真的编译 nginx、LuaJIT 和两个纯 Lua 包。
set -euo pipefail

P=${P:-cargo run -q --}
ROOT=${ROOT:-.}

$P add nginx@1.29 lua-nginx-module

$P plan nginx@1.29 --json | python3 -c '
import json, sys
plan = json.load(sys.stdin)
for node in plan["order"]:
    if node["id"] in ("dep:lua-resty-core", "dep:lua-resty-lrucache"):
        assert "variant" not in node, node
        print(node["id"], "no variant")
'

$P install nginx@1.29

test -f .phprt/nginx-1.29.8/modules/ngx_http_lua_module.so
.phprt/nginx-1.29.8/sbin/nginx -V 2>&1 | grep -q -- --add-dynamic-module
find .phprt/opt/lua-resty-core-*/ -maxdepth 1 -name build.json | while read -r f; do
    python3 -c 'import json,sys; assert json.load(open(sys.argv[1]))["variant"] == ""' "$f"
done
test -d .phprt/opt/luajit-*/share/lua/5.1/resty
$P install nginx@1.29 | grep -q '方案与本次一致'
