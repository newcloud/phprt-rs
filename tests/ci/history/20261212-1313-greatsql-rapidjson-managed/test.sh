#!/bin/bash
# 验证 rapidjson 切到 managed 后的 GreatSQL 安装：版本、scheme 往返、
# 头文件前缀。rapidjson 是头文件库，不产生运行时 .so。
set -u
cd "$(dirname "$0")/../../../.." || exit 1

fail=0
tree=.phprt/greatsql-8.4.4-5

echo "== 1. mysqld --version =="
"$tree/bin/mysqld" --version || fail=1

echo "== 2. scheme 往返 =="
out=$(cargo run -q -- scheme greatsql@8.4)
echo "$out"
case "$out" in
  *"rapidjson=source:managed"*) ;;
  *) echo "FAIL scheme 没带 rapidjson managed"; fail=1 ;;
esac

echo "== 3. 安装树里没有 rapidjson 运行时库 =="
if find "$tree/lib" -maxdepth 2 -name '*rapidjson*' | grep -q .; then
  echo "FAIL 头文件库不应该出现在运行库里"
  find "$tree/lib" -maxdepth 2 -name '*rapidjson*'
  fail=1
else
  echo "OK  没有 rapidjson 运行库"
fi

exit "$fail"
