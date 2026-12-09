#!/usr/bin/env bash
# --static nginx + lua-nginx-module：LuaJIT 的 static .a 必须是 PIC。
# 前提：已经有 .phprt/nginx-1.30（--static 安装过）。会重编 nginx。
set -euo pipefail

P=${P:-cargo run -q --}

$P add nginx@1.30 lua-nginx-module --force

test -f .phprt/nginx-1.30.8/modules/ngx_http_lua_module.so
if ldd .phprt/nginx-1.30.8/modules/ngx_http_lua_module.so | grep -q luajit; then
    echo "module 不应依赖 libluajit" >&2
    exit 1
fi

# luajit 的 static build.json 里要有 TARGET_CFLAGS=-fPIC。
find .phprt/opt -maxdepth 2 -name build.json | while read -r f; do
    python3 - "$f" <<'PY'
import json, sys
d = json.load(open(sys.argv[1]))
if d.get("name") != "luajit":
    raise SystemExit(0)
if d["variant"] != "static":
    raise SystemExit(0)
cmd = " ".join(d["commands"])
assert "TARGET_CFLAGS=-fPIC" in cmd, cmd
print("ok:", sys.argv[1])
PY
done

# 已知问题：pcre2 static 时不导出 pcre2_dfa_match_8，模块加载失败。
# 这里只确认能链出来，不把 nginx -t 作为通过条件。
echo "linked ok; module load still blocked by static pcre2 (see note.md)"
