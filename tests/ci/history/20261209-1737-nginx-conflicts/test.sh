#!/usr/bin/env bash
# 组件约束：`constraints = [conflicts(...)]` 的报错、plan 输出和 reason 为空时的
# 「规则」行。用法：P=/path/to/phprt bash test.sh（默认 cargo run -q --）
set -euo pipefail
cd "${ROOT:-.}"

P=${P:-cargo run -q --}
RECIPES=${RECIPES:-recipes}
TMP=$(mktemp -d)
trap 'rm -rf "$TMP"' EXIT

plan_json() {
    $P plan "$@" --json --root "$TMP" --recipes "$RECIPES"
}

# 1. `--static` + 显式 dynamic：命中约束，只报第一条，带稳定 id、方向、原因和出路。
if out=$(plan_json nginx@1.30 --static --component 'lua-nginx-module=mode:dynamic' 2>&1); then
    echo "预期报错，实际成功：$out" >&2
    exit 1
fi
grep -q "error\[pcre2-dynamic-module\]" <<<"$out"
grep -q "dep:pcre2 只支持 shared 变体" <<<"$out"
grep -q "父产品主 unit" <<<"$out"
grep -q "原因：Nginx 使用 --static" <<<"$out"
grep -q "mode:static" <<<"$out"

# 2. `--static` + 不写 mode：组件被推导成 static，pcre2 也是 static，无约束。
plan_json nginx@1.30 --static --component lua-nginx-module > "$TMP/fold.json"
python3 - "$TMP/fold.json" <<'PY'
import json, sys
plan = json.load(open(sys.argv[1]))
assert not plan.get("constraints"), plan.get("constraints")
modes = {n["id"]: n["mode"] for n in plan["order"] if n["kind"] == "component"}
assert modes["component:lua-nginx-module"] == "static", modes
pcre2 = [n for n in plan["order"] if n["id"] == "dep:pcre2"]
assert len(pcre2) == 1 and pcre2[0]["variant"] == "static", pcre2
print("fold ok")
PY

# 3. 默认安装：plan 保留 only 预览，并输出 id / 方向 / 不允许的链接方式 / 原因。
plan_json nginx@1.30 --component lua-nginx-module > "$TMP/plan.json"
python3 - "$TMP/plan.json" <<'PY'
import json, sys
plan = json.load(open(sys.argv[1]))
constraints = plan.get("constraints") or []
assert len(constraints) == 1, constraints
c = constraints[0]
assert c["id"] == "pcre2-dynamic-module", c
assert c["dep"] == "pcre2" and c["unit"] == "parent", c
assert c["linkage"] == "static" and c["only"] == ["shared"], c
assert c["by"] == "lua-nginx-module" and c["mode"] == "dynamic", c
assert c["reason"].startswith("Nginx 使用 --static"), c
pcre2 = [n for n in plan["order"] if n["id"] == "dep:pcre2"]
assert len(pcre2) == 1 and pcre2[0]["variant"] == "shared", pcre2
print("default ok")
PY

# 4. `when.mode` 不命中：显式 static 时不出现约束、不报错。
plan_json nginx@1.30 --static --component 'lua-nginx-module=mode:static' > "$TMP/static.json"
python3 - "$TMP/static.json" <<'PY'
import json, sys
plan = json.load(open(sys.argv[1]))
assert not plan.get("constraints"), plan.get("constraints")
pcre2 = [n for n in plan["order"] if n["id"] == "dep:pcre2"]
assert len(pcre2) == 1 and pcre2[0]["variant"] == "static", pcre2
print("static ok")
PY

# 5. reason 为空：报错打印规则所在的 recipe 与 id，没有「原因」行。
cp -R "$RECIPES" "$TMP/recipes"
python3 - "$TMP/recipes/components/nginx/lua-nginx-module.star" <<'PY'
import sys
path = sys.argv[1]
text = open(path).read()
start = text.index('                reason = "Nginx 使用 --static')
end = text.index('\n', start) + 1
open(path, "w").write(text[:start] + text[end:])
PY
if out=$($P plan nginx@1.30 --json --root "$TMP" --recipes "$TMP/recipes" \
        --static --component 'lua-nginx-module=mode:dynamic' 2>&1); then
    echo "缺 reason 时预期报错，实际成功：$out" >&2
    exit 1
fi
grep -q "规则：.*lua-nginx-module.star（pcre2-dynamic-module）" <<<"$out"
if grep -q "原因：" <<<"$out"; then
    echo "reason 为空时不应出现「原因」行：$out" >&2
    exit 1
fi
echo "rule ok"
