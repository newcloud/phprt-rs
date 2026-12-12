#!/usr/bin/env bash
# M2.5 集合表达式（`...` / `-名字` / `[]`）的 plan 验证。
# 只依赖仓库里的 recipes；不做下载和编译。
# 用法：PHPRT=/path/to/phprt ./test.sh
set -euo pipefail
cd "$(dirname "$0")/../../../.."

P=${PHPRT:-$(command -v phprt || true)}
if [ -z "$P" ] || [ ! -x "$P" ]; then
    echo "设置 PHPRT 指向 phprt 可执行文件" >&2
    exit 1
fi

ROOT=$(mktemp -d /tmp/phprt-expr-root-XXXXXX)
trap 'rm -rf "$ROOT"' EXIT

echo "== nginx 产品 feature =="
default=$("$P" --root "$ROOT" --recipes "$PWD/recipes" plan nginx@1.31 --json)
echo "$default" | grep -q '"features": \[' && echo "$default" | grep -q xcrypt
default_dep=$("$P" --root "$ROOT" --recipes "$PWD/recipes" plan nginx@1.31 --json |
    python3 -c 'import json,sys; d=json.load(sys.stdin); print("yes" if any(n["id"]=="dep:libxcrypt" for n in d["order"]) else "no")')
[ "$default_dep" = yes ]

for spec in "...,-xcrypt" "[]"; do
    out=$("$P" --root "$ROOT" --recipes "$PWD/recipes" plan nginx@1.31 --feature "$spec" --json)
    echo "$out" | python3 -c 'import json,sys; d=json.load(sys.stdin); assert "features" not in d, d.get("features"); assert not any(n["id"]=="dep:libxcrypt" for n in d["order"])'
done

# 没有 ... 的精确集合仍然可以打开默认 feature。
out=$("$P" --root "$ROOT" --recipes "$PWD/recipes" plan nginx@1.31 --feature xcrypt --json)
echo "$out" | python3 -c 'import json,sys; d=json.load(sys.stdin); assert d["features"]==["xcrypt"], d.get("features"); assert any(n["id"]=="dep:libxcrypt" for n in d["order"])'
# --feature= 回到 bundle 默认。
out=$("$P" --root "$ROOT" --recipes "$PWD/recipes" plan nginx@1.31 --feature= --json)
echo "$out" | python3 -c 'import json,sys; d=json.load(sys.stdin); assert d["features"]==["xcrypt"], d.get("features")'

echo "== php 依赖 feature =="
dep_features() {
    "$P" --root "$ROOT" --recipes "$PWD/recipes" plan php@8.5 "$@" --json 2>/dev/null |
        python3 -c '
import json, sys
d = json.load(sys.stdin)
n = next(x for x in d["order"] if x["kind"] == "dep" and x["name"] == "libcurl")
print(",".join(n.get("features", [])))
'
}

[ "$(dep_features --component curl)" = "libidn2,nghttp2,ssl,zlib" ]
# 组件 dep: 是 delta，保留默认值。
[ "$(dep_features --component 'curl=dep:libcurl[brotli]')" = "brotli,libidn2,nghttp2,ssl,zlib" ]
# --dep 没有 ...：精确集合。
[ "$(dep_features --dep 'libcurl=feature:[brotli]')" = "brotli" ]
# --dep 有 ...：在默认集合上追加。
[ "$(dep_features --dep 'libcurl=feature:[...,brotli]')" = "brotli,libidn2,nghttp2,ssl,zlib" ]
# 显式空。
[ -z "$(dep_features --dep 'libcurl=feature:[]')" ]

echo ok
