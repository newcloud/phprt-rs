#!/bin/bash
# 验证 editline 切到 managed 后的 GreatSQL 安装：客户端能启动，libedit 和
# ncurses 都从安装树解析。交互补全没有在无凭据环境里跑。
set -u
cd "$(dirname "$0")/../../../.." || exit 1

fail=0
tree=.phprt/greatsql-8.4.4-5

echo "== 1. mysqld / mysql 版本 =="
"$tree/bin/mysqld" --version || fail=1
"$tree/bin/mysql" --version || fail=1

echo "== 2. scheme 往返 =="
out=$(cargo run -q -- scheme greatsql@8.4)
echo "$out"
case "$out" in
  *"editline=source:managed"*) ;;
  *) echo "FAIL scheme 没带 editline managed"; fail=1 ;;
esac

echo "== 3. libedit / ncurses 来自安装树 =="
for lib in libedit.so.0 libncurses.so.6; do
  line=$(ldd "$tree/bin/mysql" | grep "$lib " || true)
  case "$line" in
    *"$PWD/$tree"*) echo "OK  $line" ;;
    *) echo "FAIL $lib: $line"; fail=1 ;;
  esac
done
[ -e "$tree/lib/phprt/libedit.so.0" ] || { echo "FAIL 安装树没有 libedit.so.0"; fail=1; }

echo "== 4. 客户端能启动（连接失败是预期） =="
"$tree/bin/mysql" --no-defaults -e 'select 1' 2>&1 | head -2 || true

exit "$fail"
