#!/usr/bin/env bash
# nginx@1.31 --static + lua-nginx-module 的 builtin 模式：
# 模块编进 nginx 本体，pcre2 保持 static，pcre2_dfa_match_8 不再缺符号。
# 用法：P=/path/to/phprt bash test.sh（默认 cargo run -q --）
set -euo pipefail
cd "${ROOT:-.}"

P=${P:-cargo run -q --}
TREE=.phprt/nginx-1.31.10
SPEC='lua-nginx-module=mode:builtin,version:0.10.29'

# 固定 0.10.29：catalog 里的 lua-resty-core 0.1.32 只接受 0.10.29 的
# ngx_lua_version（0.10.31 会在 require resty.core 时报 "0.10.29 required"）。

# 1. plan：builtin 模式不触发 pcre2 约束，主 unit 仍全 static。
$P plan nginx@1.31 --static --component "$SPEC" --json > /tmp/builtin-plan.json
python3 - <<'PY'
import json
plan = json.load(open("/tmp/builtin-plan.json"))
assert not plan.get("constraints"), plan.get("constraints")
variants = {n["id"]: n.get("variant") for n in plan["order"]}
assert variants["dep:pcre2"] == "static", variants
assert variants["dep:luajit"] == "static", variants
component = [n for n in plan["order"] if n["id"] == "component:lua-nginx-module"][0]
assert component["mode"] == "builtin", component["mode"]
assert component["strategy"] == "fold", component["strategy"]
print("plan ok")
PY

# 2. 安装：builtin 编进本体。
$P install nginx@1.31 --static --component "$SPEC" --reinstall

# 3. 本体带 --add-module，没有动态模块目录。
#    先存变量再 grep：grep -q 提前退出会让生产者吃到 SIGPIPE，pipefail 下变成 141。
version_text=$($TREE/sbin/nginx -V 2>&1)
grep -q "add-module=.*lua-nginx-module" <<<"$version_text"
if grep -q "add-dynamic-module" <<<"$version_text"; then
    echo "builtin 构建不应出现 --add-dynamic-module" >&2
    exit 1
fi
[ ! -e "$TREE/modules/ngx_http_lua_module.so" ]

# 4. pcre2 静态进本体：符号在二进制里，没有 libpcre2 运行时依赖。
nm "$TREE/sbin/nginx" > /tmp/builtin-nm.txt
grep -q "pcre2_dfa_match_8" /tmp/builtin-nm.txt
ldd "$TREE/sbin/nginx" > /tmp/builtin-ldd.txt
if grep -q pcre2 /tmp/builtin-ldd.txt; then
    echo "builtin + --static 不应有 libpcre2 运行时依赖" >&2
    exit 1
fi

# 5. 内置模块直接可用，不需要 load_module。
CONF=/tmp/builtin-lua.conf
cat > "$CONF" <<EOF
worker_processes 1;
error_log /tmp/builtin-lua-error.log info;
pid /tmp/builtin-lua.pid;
events { worker_connections 16; }
http {
    access_log off;
    server {
        listen 127.0.0.1:18096;
        location / { content_by_lua_block { ngx.say("lua-ok") } }
    }
}
EOF
$TREE/sbin/nginx -t -c "$CONF"
$TREE/sbin/nginx -c "$CONF"
trap '$TREE/sbin/nginx -c "$CONF" -s stop || true' EXIT
sleep 1
body=$(curl -s --max-time 5 http://127.0.0.1:18096/)
[ "$body" = "lua-ok" ] || { echo "unexpected body: $body" >&2; exit 1; }
echo "builtin ok"
