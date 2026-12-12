#!/usr/bin/env bash
# M3：GreatSQL router 产品 feature 的 plan / scheme 验证，以及可选安装树检查。
#
# 只跑 plan / scheme 时不需要构建：
#   PHPRT=/path/to/phprt ./test.sh
#
# 构建完成后加上安装树路径，额外检查 mysqlrouter 能启动、NEEDED 没有缺失：
#   PHPRT=/path/to/phprt GREATSQL_TREE=.phprt/greatsql-8.4.4-5 ./test.sh
set -euo pipefail
cd "$(dirname "$0")/../../../.."

P=${PHPRT:-$(command -v phprt || true)}
if [ -z "$P" ] || [ ! -x "$P" ]; then
    echo "设置 PHPRT 指向 phprt 可执行文件" >&2
    exit 1
fi

ROOT=$(mktemp -d /tmp/phprt-router-root-XXXXXX)
trap 'rm -rf "$ROOT"' EXIT

python3 - "$P" "$ROOT" "$PWD/recipes" <<'PY'
import json
import subprocess
import sys

phprt, root, recipes = sys.argv[1:4]


def plan(*args):
    out = subprocess.run(
        [phprt, "--root", root, "--recipes", recipes,
         "plan", "greatsql@8.4", *args, "--json"],
        check=True, capture_output=True, text=True,
    )
    return json.loads(out.stdout)


def product(sim):
    return next(n for n in sim["order"] if n["kind"] == "product")


print("== 默认：router 关闭 ==")
sim = plan()
configure = product(sim)["configure"]
assert "-DWITH_ROUTER=OFF" in configure, configure
assert not any("-DWITH_ROUTER=ON" == a for a in configure), configure
assert product(sim)["artifacts"] == ["bin/mysqld"], product(sim)["artifacts"]

print("== --feature router：只开 router ==")
sim = plan("--feature", "router")
assert sim["features"] == ["router"], sim.get("features")
configure = product(sim)["configure"]
assert "-DWITH_ROUTER=ON" in configure, configure
assert "-DWITH_ROUTER=OFF" not in configure, configure
assert "-DWITH_ROCKSDB=OFF" in configure, configure
artifacts = product(sim)["artifacts"]
assert "bin/mysqlrouter" in artifacts, artifacts
assert "bin/mysqlrouter_keyring" in artifacts, artifacts
assert "lib/plugin/ha_rocksdb.so" not in artifacts, artifacts

print("== --feature '...,rocksdb,router'：两个一起开 ==")
sim = plan("--feature", "...,rocksdb,router")
assert sim["features"] == ["rocksdb", "router"], sim.get("features")
configure = product(sim)["configure"]
assert "-DWITH_ROUTER=ON" in configure, configure
assert "-DWITH_ROCKSDB=ON" in configure, configure
artifacts = product(sim)["artifacts"]
for item in ("bin/mysqld", "lib/plugin/ha_rocksdb.so",
             "bin/mysqlrouter", "bin/mysqlrouter_keyring"):
    assert item in artifacts, (item, artifacts)
PY

echo "== scheme 往返 =="
mkdir -p "$ROOT/.phprt/greatsql-8.4"
cat >"$ROOT/.phprt/greatsql-8.4/state.json" <<'JSON'
{"version":9,"active":true,"product":"greatsql","series":"8.4","installed_version":"8.4.4-5","features":["...","rocksdb","router"],"components":{},"deps":{}}
JSON
scheme=$("$P" --root "$ROOT" --recipes "$PWD/recipes" scheme greatsql@8.4)
grep -Fq -- "--feature '...,rocksdb,router'" <<<"$scheme"

if [ -n "${GREATSQL_TREE:-}" ]; then
    echo "== 安装树 =="
    tree=$GREATSQL_TREE
    test -x "$tree/bin/mysqlrouter"
    test -x "$tree/bin/mysqlrouter_keyring"
    "$tree/bin/mysqlrouter" --version

    readelf -d "$tree/bin/mysqlrouter" | grep -q 'lib/mysqlrouter/private'
    readelf -d "$tree/bin/mysqlrouter" | grep -q 'lib/private'
    readelf -d "$tree/bin/mysqlrouter" | grep -q 'lib/phprt'

    missing=0
    for elf in "$tree/bin/mysqlrouter" "$tree/bin/mysqlrouter_keyring" \
        "$tree"/lib/mysqlrouter/*.so* "$tree"/lib/mysqlrouter/private/*.so*; do
        [ -f "$elf" ] || continue
        if ldd "$elf" 2>/dev/null | grep -q 'not found'; then
            echo "缺失运行库: $elf" >&2
            ldd "$elf" | grep 'not found' >&2
            missing=1
        fi
    done
    [ "$missing" = 0 ]
fi

echo ok
