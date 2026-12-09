#!/usr/bin/env bash
# 2026-12-09 LuaJIT 的 script 清理：换 prefix / 链接器后必须重编对象文件。
#
# LuaJIT 把 PREFIX 编进 LUA_ROOT，但它的 Makefile 不把编译参数当依赖；共享源码
# 目录里留着上次的 .o 时，`make install` 直接复用旧的 libluajit.a，nginx 里
# package.path 仍指向上一个 opt 目录。这里强制走一次“参数变化”的清理路径，确认
# 新产物里的路径就是当前 dep 的 opt 目录。
set -euo pipefail
cd "$(dirname "$0")/../../../.."

TREE=.phprt/nginx-1.31.10
LOG=/home/z/testphp/build/logs/dep-luajit-2.1-20261117-static.log
if [ ! -f "$LOG" ]; then
    LOG=build/logs/dep-luajit-2.1-20261117-static.log
fi

echo "== 1. 删掉当前三个 dep 前缀和 luajit 的源码签名 =="
python3 - > /tmp/phprt-luajit-dirs.txt <<'PY'
import json

deps = json.load(open(".phprt/nginx-1.31.10/.phprt-deps.json"))
for name in ("luajit", "lua-resty-core", "lua-resty-lrucache"):
    entry = next(iter(deps[name].values()))
    print(f"{entry['package']}-{entry['build_id'][:8]}")
PY
while read -r dir; do
    echo "rm -rf .phprt/opt/$dir"
    rm -rf ".phprt/opt/$dir"
done < /tmp/phprt-luajit-dirs.txt
SIG=$(find ../build/deps/src/luajit build/deps/src/luajit -name .phprt-sig 2>/dev/null | head -1 || true)
[ -n "$SIG" ] || { echo "没找到 luajit 的 .phprt-sig"; exit 1; }
rm -f "$SIG"
echo "rm -f $SIG"

echo "== 2. 重装（应当先 make clean 再重编）=="
cargo run -q -- install nginx@1.31 --offline --reinstall --component lua-nginx-module

echo "== 3. 日志里必须有 make clean，产物路径必须是当前 opt 目录 =="
grep -q '^\$ make clean$' "$LOG" || { echo "luajit 没有执行 make clean"; exit 1; }
luajit_dir=$(sed -n '1p' /tmp/phprt-luajit-dirs.txt)
baked=$(strings "$TREE/sbin/nginx" | grep -oE '/\.phprt/opt/luajit-[0-9a-f]{8}/share/lua/5\.1/\?\.lua' | head -1)
echo "baked=$baked"
echo "want=/.phprt/opt/$luajit_dir/share/lua/5.1/?.lua"
[ "$baked" = "/.phprt/opt/$luajit_dir/share/lua/5.1/?.lua" ] \
    || { echo "nginx 里的路径不是当前 luajit 目录"; exit 1; }
[ -f ".phprt/opt/$luajit_dir/share/lua/5.1/resty/core.lua" ] \
    || { echo "当前 luajit 目录里没有 resty/core.lua"; exit 1; }

echo "== 4. 启动并执行 resty.core =="
cat > /tmp/phprt-luajit-clean.conf <<EOF
pid /tmp/phprt-luajit-clean.pid;
error_log /tmp/phprt-luajit-clean.log notice;
events { worker_connections 16; }
http {
    client_body_temp_path /tmp/phprt-luajit-clean-body;
    proxy_temp_path /tmp/phprt-luajit-clean-proxy;
    fastcgi_temp_path /tmp/phprt-luajit-clean-fastcgi;
    uwsgi_temp_path /tmp/phprt-luajit-clean-uwsgi;
    scgi_temp_path /tmp/phprt-luajit-clean-scgi;
    server {
        listen 127.0.0.1:18089;
        location = /lua {
            content_by_lua_block {
                require "resty.core"
                ngx.say("lua-ok ", ngx.config.ngx_lua_version)
            }
        }
    }
}
EOF
"$TREE/sbin/nginx" -c /tmp/phprt-luajit-clean.conf
trap '"$TREE/sbin/nginx" -c /tmp/phprt-luajit-clean.conf -s quit >/dev/null 2>&1 || true' EXIT
sleep 1
out=$(curl -s -m 2 http://127.0.0.1:18089/lua)
echo "$out"
[ "$out" = "lua-ok 10029" ] || { echo "resty.core 没有正常执行"; exit 1; }
"$TREE/sbin/nginx" -c /tmp/phprt-luajit-clean.conf -s quit
trap - EXIT

echo "ok"
