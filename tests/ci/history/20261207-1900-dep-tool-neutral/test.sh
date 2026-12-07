#!/usr/bin/env bash
# 验证依赖的工具要求与产品无关：同一个 openssl / zlib 在 php 和 nginx 下命中
# 同一个 opt 条目；依赖的 build.json 只有自带的 make/ar/ranlib/sh 基线。
#
# 前提：/tmp/opencode/dep-neutral 里先装 nginx@1.30，再装 php@8.6。
set -euo pipefail

ROOT=${ROOT:-/tmp/opencode/dep-neutral}
PHPRT=${PHPRT:-/home/z/.cargo/target/release/phprt}
RECIPES=${RECIPES:-/home/z/testphp/phprtv3/recipes}

build_id() { # $1 产品树目录，$2 依赖槽
    python3 - "$ROOT" "$1" "$2" <<'PY'
import json, sys

root, tree, slot = sys.argv[1:4]
with open(f"{root}/.phprt/{tree}/.phprt-deps.json") as handle:
    print(json.load(handle)[slot]["build_id"])
PY
}

entries() { # $1 版本组目录名
    find "$ROOT/.phprt/opt/$1" -mindepth 1 -maxdepth 1 -type d \
        ! -name '*-static' -printf '%f\n' | sort
}

# 1. 两个产品引用同一个构建。
test "$(build_id php-8.6.0 zlib)" = "$(build_id nginx-1.30.8 zlib)"
test "$(build_id php-8.6.0 openssl)" = "$(build_id nginx-1.30.8 openssl)"

# 2. 版本组里只有一个构建变体（外加按需的 -static 视图）。
test "$(entries zlib-ng-compat-2.3.3 | wc -l)" -eq 1
test "$(entries openssl-3.5.10 | wc -l)" -eq 1

# 3. 依赖的 build.json 不再带产品 profile 的工具。
python3 - "$ROOT" <<'PY'
import glob, json, sys

root = sys.argv[1]
for name in ("zlib-ng-compat-2.3.3", "openssl-3.5.10"):
    paths = [p for p in glob.glob(f"{root}/.phprt/opt/{name}/*/build.json") if "/-static/" not in p]
    assert len(paths) == 1, (name, paths)
    record = json.load(open(paths[0]))
    tools = {item["name"] for item in record["tools"]}
    assert {"ar", "make", "ranlib", "sh"} <= tools, (name, tools)
    banned = {"m4", "pkg-config", "patchelf"}
    assert not banned & tools, (name, tools)
    # openssl 自己声明 perl；zlib 不应有基线之外的任何工具。
    allowed = {"ar", "make", "ranlib", "sh"} | ({"perl"} if name.startswith("openssl") else set())
    assert tools == allowed, (name, tools)
PY

# 4. plan 里 dep 节点只有基线和自己声明的工具。
"$PHPRT" --root "$ROOT" --recipes "$RECIPES" plan php@8.6 --json |
    python3 -c '
import json, sys

for node in json.load(sys.stdin)["order"]:
    if node["kind"] != "dep":
        continue
    names = [item.split()[0] for item in node["tools"]]
    banned = {"m4", "pkg-config", "patchelf"}
    assert not banned & set(names), (node["name"], names)
'

# 5. 产物可用。
"$ROOT/.phprt/nginx-1.30.8/sbin/nginx" -V 2>&1 | grep -q 'nginx version: nginx/1.30'
"$ROOT/.phprt/php-8.6.0/bin/php" -m | grep -qx openssl
"$ROOT/.phprt/php-8.6.0/bin/php" -m | grep -qx zip
