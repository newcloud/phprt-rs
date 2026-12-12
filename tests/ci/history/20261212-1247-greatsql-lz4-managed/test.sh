#!/bin/bash
# 验证 lz4 切到 managed 后的 GreatSQL 安装：版本、liblz4 解析、scheme 往返。
# 只读已装好的树，不重新构建。
set -u
cd "$(dirname "$0")/../../../.." || exit 1

fail=0
tree=.phprt/greatsql-8.4.4-5

echo "== 1. mysqld --version =="
"$tree/bin/mysqld" --version || fail=1

echo "== 2. liblz4 来自安装树 =="
found=0
for file in "$tree"/bin/mysqld "$tree"/bin/mysql "$tree"/lib/libperconaserverclient.so*; do
  [ -e "$file" ] || continue
  line=$(ldd "$file" 2>/dev/null | grep 'liblz4\.so' || true)
  [ -n "$line" ] || continue
  found=1
  case "$line" in
    *"$PWD/$tree"*) echo "OK  $file: $line" ;;
    *) echo "FAIL $file: $line"; fail=1 ;;
  esac
done
[ "$found" = 1 ] || { echo "FAIL 没有任何入口链接 liblz4"; fail=1; }

echo "== 3. scheme 往返 =="
out=$(cargo run -q -- scheme greatsql@8.4)
echo "$out"
case "$out" in
  *"lz4=source:managed"*) ;;
  *) echo "FAIL scheme 没带 lz4 managed"; fail=1 ;;
esac

exit "$fail"
