#!/bin/bash
# 验证 tirpc 切到 managed 后的 GreatSQL 安装：pkg-config 找到 phprt 前缀，
# group_replication 插件的 libtirpc 从安装树解析。
set -u
cd "$(dirname "$0")/../../../.." || exit 1

fail=0
tree=.phprt/greatsql-8.4.4-5
plugin="$tree/lib/plugin/group_replication.so"

echo "== 1. mysqld --version =="
"$tree/bin/mysqld" --version || fail=1

echo "== 2. scheme 往返 =="
out=$(cargo run -q -- scheme greatsql@8.4)
echo "$out"
case "$out" in
  *"tirpc=source:managed"*) ;;
  *) echo "FAIL scheme 没带 tirpc managed"; fail=1 ;;
esac

echo "== 3. libtirpc 来自安装树 =="
line=$(ldd "$plugin" 2>/dev/null | grep 'libtirpc\.so' || true)
case "$line" in
  *"$PWD/$tree"*) echo "OK  $line" ;;
  *) echo "FAIL libtirpc: $line"; fail=1 ;;
esac
[ -e "$tree/lib/phprt/libtirpc.so.3" ] || { echo "FAIL 安装树没有 libtirpc.so.3"; fail=1; }

exit "$fail"
