#!/bin/bash
# 验证 protobuf / tirpc 切到 managed 后的 GreatSQL 安装：configure 用的是
# phprt 前缀里的 protobuf（FindProtobuf 缓存变量）和 libtirpc（pkg-config），
# 运行期两份库都从 opt 解析。
set -u
cd "$(dirname "$0")/../../../.." || exit 1

fail=0
tree=.phprt/greatsql-8.4.4-5
plugin="$tree/lib/plugin/group_replication.so"

echo "== 1. mysqld / mysql --version =="
"$tree/bin/mysqld" --version || fail=1
"$tree/bin/mysql" --version || fail=1

echo "== 2. protoc 版本 =="
protoc=$(ls -d .phprt/opt/libprotobuf-*/bin/protoc | head -1)
"$protoc" --version || fail=1

echo "== 3. scheme 往返 =="
out=$(cargo run -q -- scheme greatsql@8.4)
echo "$out"
case "$out" in
  *"libprotobuf=source:managed"*) ;;
  *) echo "FAIL scheme 没带 libprotobuf managed"; fail=1 ;;
esac
case "$out" in
  *"tirpc=source:managed"*) ;;
  *) echo "FAIL scheme 没带 tirpc managed"; fail=1 ;;
esac

echo "== 4. protobuf 来自 opt =="
line=$(ldd "$tree/bin/mysqld" | grep 'libprotobuf' || true)
case "$line" in
  *"/.phprt/opt/libprotobuf-"*) echo "OK  $line" ;;
  *) echo "FAIL libprotobuf: $line"; fail=1 ;;
esac

echo "== 5. libtirpc 来自 opt =="
line=$(ldd "$plugin" 2>/dev/null | grep 'libtirpc\.so' || true)
case "$line" in
  *"/.phprt/opt/libtirpc-"*) echo "OK  $line" ;;
  *) echo "FAIL libtirpc: $line"; fail=1 ;;
esac

exit "$fail"
