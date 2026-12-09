#!/usr/bin/env bash
# 2026-12-10 dep 的 rebuild = "fresh" 端到端验证。
#
# 临时给 luajit 加 rebuild = "fresh"，在源码树里放脏标记、删掉它的 opt 前缀，
# 用 --reinstall 触发重建：应当删除旧源码目录并重新解压；脏标记消失。
# 然后再跑一次不重建的 install：共享源码目录不能被删。
set -euo pipefail
cd "$(dirname "$0")/../../../.."

STAR=recipes/dep/luajit.star
TREE=.phprt/nginx-1.31.10
CONF=/tmp/phprt-rebuild-fresh.conf
BAK=$(mktemp)
cp "$STAR" "$BAK"
BACKUPS_BEFORE=$(ls -d "$TREE"-backup-* 2>/dev/null || true)
SUCCESS=0

cleanup() {
    if [ -f /tmp/phprt-rebuild-fresh.pid ] && [ -x "$TREE/sbin/nginx" ]; then
        "$TREE/sbin/nginx" -c "$CONF" -s quit >/dev/null 2>&1 || true
    fi
    cp "$BAK" "$STAR"
    rm -f "$BAK"
    if [ "$SUCCESS" = 1 ]; then
        # 本次 --reinstall 产生的备份，验完删掉，别留垃圾。
        for dir in "$TREE"-backup-*; do
            [ -d "$dir" ] || continue
            case "$BACKUPS_BEFORE" in
                *"$dir"*) ;;
                *) rm -rf "$dir" ;;
            esac
        done
    else
        echo "失败：保留本次 --reinstall 产生的备份，先确认安装树是否可用" >&2
    fi
}
trap cleanup EXIT

echo "== 1. 临时给 luajit 加 rebuild = \"fresh\" =="
python3 - <<'PY'
path = "recipes/dep/luajit.star"
text = open(path).read()
anchor = "        build = script(\n"
assert text.count(anchor) == 1
open(path, "w").write(text.replace(anchor, '        rebuild = "fresh",\n' + anchor))
PY
grep -n 'rebuild = "fresh"' "$STAR"

echo "== 2. 定位源码目录和当前前缀 =="
plan=$(cargo run -q -- plan nginx@1.31 --component lua-nginx-module 2>/dev/null)
UNPACK=$(printf '%s\n' "$plan" \
    | awk '/^\[[0-9]+\/[0-9]+\] dep:luajit /{on=1; next} on && $1=="unpack"{print $2; exit}')
[ -d "$UNPACK" ] || { echo "源码目录不存在: $UNPACK"; exit 1; }
case "$UNPACK" in
    */deps/src/luajit/*) ;;
    *) echo "源码目录定位错了: $UNPACK"; exit 1 ;;
esac
PREFIX=$(python3 - <<'PY'
import json

deps = json.load(open(".phprt/nginx-1.31.10/.phprt-deps.json"))
entry = next(iter(deps["luajit"].values()))
print(f'.phprt/opt/{entry["package"]}-{entry["build_id"][:8]}')
PY
)
echo "unpack=$UNPACK"
echo "prefix=$PREFIX"
[ -d "$PREFIX" ] || { echo "前缀不存在: $PREFIX"; exit 1; }

echo "== 3. 放脏标记，删掉 luajit 和 resty 前缀逼它重建 =="
echo stale > "$UNPACK/STALE-MARKER"
rm -rf "$PREFIX"
# lua-resty-core / lrucache 把 .lua 装进 luajit 的前缀。只删 luajit 前缀时它们仍
# 判定为已就绪、不会重装（见 docs/plan/LUA-RESTY-LIBS.md），所以这里一起删。
python3 - <<'PY'
import json
import shutil

deps = json.load(open(".phprt/nginx-1.31.10/.phprt-deps.json"))
for name in ("lua-resty-core", "lua-resty-lrucache"):
    for entry in deps[name].values():
        path = f'.phprt/opt/{entry["package"]}-{entry["build_id"][:8]}'
        print("rm -rf", path)
        shutil.rmtree(path, ignore_errors=True)
PY

echo "== 4. 重装：应当删除旧源码目录并重新解压 =="
out=$(cargo run -q -- install nginx@1.31 --offline --reinstall --component lua-nginx-module 2>&1)
printf '%s\n' "$out" | grep -E '删除旧源码目录|重新解压|dep:luajit' | head -5
printf '%s\n' "$out" | grep -q '删除旧源码目录' || { echo "没有删除旧源码目录"; exit 1; }
printf '%s\n' "$out" | grep -q '重新解压' || { echo "没有重新解压"; exit 1; }
[ -d "$PREFIX" ] || { echo "前缀没有重建"; exit 1; }
[ ! -e "$UNPACK/STALE-MARKER" ] || { echo "脏标记还在，fresh 没生效"; exit 1; }

echo "== 5. 已就绪时再跑：不能删共享源码目录 =="
echo keep > "$UNPACK/KEEP-MARKER"
cargo run -q -- install nginx@1.31 --offline --component lua-nginx-module > /tmp/phprt-rebuild-fresh-reuse.log 2>&1
grep -E '复用|已安装' /tmp/phprt-rebuild-fresh-reuse.log | head -3
[ -e "$UNPACK/KEEP-MARKER" ] || { echo "复用路径删了共享源码目录"; exit 1; }
rm -f "$UNPACK/KEEP-MARKER" # 只删自己放的标记

echo "== 6. 运行时仍是 lua-ok 10029 =="
cat > "$CONF" <<EOF
pid /tmp/phprt-rebuild-fresh.pid;
error_log /tmp/phprt-rebuild-fresh.log notice;
events { worker_connections 16; }
http {
    client_body_temp_path /tmp/phprt-rebuild-fresh-body;
    proxy_temp_path /tmp/phprt-rebuild-fresh-proxy;
    fastcgi_temp_path /tmp/phprt-rebuild-fresh-fastcgi;
    uwsgi_temp_path /tmp/phprt-rebuild-fresh-uwsgi;
    scgi_temp_path /tmp/phprt-rebuild-fresh-scgi;
    server {
        listen 127.0.0.1:18090;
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
sleep 1
got=$(curl -s -m 2 http://127.0.0.1:18090/lua)
echo "$got"
[ "$got" = "lua-ok 10029" ] || { echo "运行时失败"; exit 1; }
"$TREE/sbin/nginx" -c "$CONF" -s quit

SUCCESS=1
echo ok
