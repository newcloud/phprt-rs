#!/usr/bin/env bash
# 组件声明的反向约束：`--static` 违反时直接报错，不改写依赖变体。
# 用法：P=/path/to/phprt bash test.sh（默认 cargo run -q --）
set -euo pipefail
cd "${ROOT:-.}"

P=${P:-cargo run -q --}
RECIPES=${RECIPES:-recipes}
TMP=$(mktemp -d)
trap 'rm -rf "$TMP"' EXIT

plan_json() {
    $P plan "$@" --json --root "$TMP" --recipes "$RECIPES"
}

# 1. `--static` + dynamic：违反声明，必须报错，不产出计划。
if out=$(plan_json nginx@1.30 --static --component lua-nginx-module 2>&1); then
    echo "预期报错，实际成功：$out" >&2
    exit 1
fi
grep -q "dep:pcre2 只支持 shared 变体" <<<"$out"
grep -q "component:lua-nginx-module 的 dynamic 约束" <<<"$out"
grep -q "本次请求：static（主 unit）" <<<"$out"
grep -q "mode:builtin" <<<"$out"

# 2. 默认安装满足声明：pcre2 只有 shared 一份。
plan_json nginx@1.30 --component lua-nginx-module > "$TMP/plan.json"
python3 - "$TMP/plan.json" <<'PY'
import json, sys
plan = json.load(open(sys.argv[1]))
constraints = plan.get("constraints") or []
assert len(constraints) == 1, constraints
c = constraints[0]
assert c["dep"] == "pcre2", c
assert c["only"] == ["shared"], c
assert c["by"] == "lua-nginx-module" and c["mode"] == "dynamic", c
pcre2 = [n for n in plan["order"] if n["id"] == "dep:pcre2"]
assert len(pcre2) == 1 and pcre2[0]["variant"] == "shared", pcre2
print("default ok")
PY

# 3. builtin 模式不声明这条约束：`--static` 下 pcre2 仍是 static。
plan_json nginx@1.31 --static --component 'lua-nginx-module=mode:builtin' > "$TMP/builtin.json"
python3 - "$TMP/builtin.json" <<'PY'
import json, sys
plan = json.load(open(sys.argv[1]))
assert not plan.get("constraints"), plan.get("constraints")
pcre2 = [n for n in plan["order"] if n["id"] == "dep:pcre2"]
assert len(pcre2) == 1 and pcre2[0]["variant"] == "static", pcre2
print("builtin ok")
PY
