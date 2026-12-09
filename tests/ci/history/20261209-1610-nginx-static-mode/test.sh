#!/usr/bin/env bash
# nginx 组件 mode 改名：builtin -> static，让 --static 直接选中折叠方式。
# 用法：P=/path/to/phprt bash test.sh（默认 cargo run -q --）
set -euo pipefail
cd "${ROOT:-.}"

P=${P:-cargo run -q --}
RECIPES=${RECIPES:-recipes}
TMP=$(mktemp -d)
trap 'rm -rf "$TMP"' EXIT

plan_json() { $P plan "$@" --json --root "$TMP" --recipes "$RECIPES"; }

# 1. --static 自动把 nginx 模块折叠成 static（--add-module）。
plan_json nginx@1.31 --static --component lua-nginx-module > "$TMP/static.json"
python3 - "$TMP/static.json" <<'PY'
import json, sys
plan = json.load(open(sys.argv[1]))
assert not plan.get("constraints"), plan.get("constraints")
nodes = {n["id"]: n for n in plan["order"]}
assert nodes["component:lua-nginx-module"]["mode"] == "static", nodes["component:lua-nginx-module"]
assert nodes["dep:pcre2"]["variant"] == "static", nodes["dep:pcre2"]
print("static fold ok")
PY

# 2. 默认仍是 dynamic，pcre2 只有 shared。
plan_json nginx@1.30 --component lua-nginx-module > "$TMP/dynamic.json"
python3 - "$TMP/dynamic.json" <<'PY'
import json, sys
plan = json.load(open(sys.argv[1]))
c = plan["constraints"]
assert len(c) == 1 and c[0]["dep"] == "pcre2" and c[0]["only"] == ["shared"], c
nodes = {n["id"]: n for n in plan["order"]}
assert nodes["component:lua-nginx-module"]["mode"] == "dynamic", nodes["component:lua-nginx-module"]
assert nodes["dep:pcre2"]["variant"] == "shared", nodes["dep:pcre2"]
print("default dynamic ok")
PY

# 3. 显式 dynamic + --static 仍报错，提示改用 mode:static。
if out=$(plan_json nginx@1.31 --static --component 'lua-nginx-module=mode:dynamic' 2>&1); then
    echo "预期报错，实际成功：$out" >&2
    exit 1
fi
grep -q "只支持 shared 变体" <<<"$out"
grep -q "mode:static" <<<"$out"

# 4. ngx-brotli 同样折叠成 static。
plan_json nginx@1.31 --static --component ngx-brotli > "$TMP/brotli.json"
python3 - "$TMP/brotli.json" <<'PY'
import json, sys
plan = json.load(open(sys.argv[1]))
nodes = {n["id"]: n for n in plan["order"]}
assert nodes["component:ngx-brotli"]["mode"] == "static", nodes["component:ngx-brotli"]
print("brotli static ok")
PY

echo "all ok"
