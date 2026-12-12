#!/usr/bin/env bash
# 产品 feature 的 M2 验证：GreatSQL rocksdb 默认关、--feature rocksdb 打开。
# 用法：PHPRT=/path/to/phprt ./test.sh（在仓库根目录跑）
set -euo pipefail
cd "$(dirname "$0")/../../../.."

P=${PHPRT:-$(command -v phprt || true)}
if [ -z "$P" ] || [ ! -x "$P" ]; then
    echo "设置 PHPRT 指向 phprt 可执行文件" >&2
    exit 1
fi

ROOT=$(mktemp -d /tmp/phprt-rocksdb-root-XXXXXX)
trap 'rm -rf "$ROOT"' EXIT

plan() {
    "$P" --root "$ROOT" --recipes "$PWD/recipes" plan greatsql@8.4 "$@" --json 2>/dev/null |
        python3 -c '
import json, sys
sim = json.load(sys.stdin)
node = next(n for n in sim["order"] if n["kind"] == "product")
print("features=" + ",".join(node["features"]))
print("rocksdb=" + ",".join(a for a in node["configure"] if "ROCKSDB" in a))
print("artifacts=" + ",".join(node["artifacts"]))
'
}

echo "== 默认 =="
plan | tee /tmp/phprt-rocksdb-default.txt
grep -qx 'features=' /tmp/phprt-rocksdb-default.txt
grep -qx 'rocksdb=-DWITH_ROCKSDB=OFF' /tmp/phprt-rocksdb-default.txt
grep -qx 'artifacts=bin/mysqld' /tmp/phprt-rocksdb-default.txt

echo "== --feature rocksdb =="
plan --feature rocksdb | tee /tmp/phprt-rocksdb-on.txt
grep -qx 'features=rocksdb' /tmp/phprt-rocksdb-on.txt
grep -qx 'rocksdb=-DWITH_ROCKSDB=ON' /tmp/phprt-rocksdb-on.txt
grep -q 'lib/plugin/ha_rocksdb.so' /tmp/phprt-rocksdb-on.txt

echo "== 安装树 =="
test -f .phprt/greatsql-8.4.4-5/lib/plugin/ha_rocksdb.so
readelf -d .phprt/greatsql-8.4.4-5/lib/plugin/ha_rocksdb.so | grep -q 'NEEDED'
.phprt/greatsql-8.4.4-5/bin/mysqld --version

echo "== scheme =="
"$P" scheme greatsql@8.4 | tee /tmp/phprt-rocksdb-scheme.txt
grep -q -- '--feature rocksdb' /tmp/phprt-rocksdb-scheme.txt

echo ok
