#!/bin/bash
# 验证 GreatSQL 默认 managed 依赖：zlib / zstd 按 system + 前缀变量交给 CMake，
# 装完能跑、运行库从安装树解析。只读已装好的树，不重新构建。
set -u
cd "$(dirname "$0")/../../../.." || exit 1

fail=0
tree=.phprt/greatsql-8.4.4-5

echo "== 1. mysqld --version =="
"$tree/bin/mysqld" --version || fail=1

echo "== 2. 运行库来自安装树 =="
for lib in libz.so.1 libzstd.so.1 libicuuc.so.73 libssl.so.3; do
  line=$(ldd "$tree/bin/mysqld" | grep "$lib ")
  case "$line" in
    *"$PWD/$tree"*) echo "OK  $line" ;;
    *) echo "FAIL $lib: $line"; fail=1 ;;
  esac
done

echo "== 3. scheme 往返 =="
out=$(cargo run -q -- scheme greatsql@8.4)
echo "$out"
[ "$out" = "phprt install greatsql@8.4" ] || { echo "FAIL scheme 不是默认方案"; fail=1; }

exit "$fail"
