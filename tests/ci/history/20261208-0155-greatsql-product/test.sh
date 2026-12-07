#!/usr/bin/env bash
# GreatSQL 8.4：源码构建、初始化数据目录、启动、SQL 读写。
#
# 前置：在 /home/z/testphp/greatsql-image-test 里用 buildimage 跑过
#   phprt --recipes <recipes> --root . install greatsql@8.4 --instance greatsql-fedora43
# 第一个参数可以换成别的根目录。
set -euo pipefail

ROOT=${1:-/home/z/testphp/greatsql-image-test}
TREE="$ROOT/.phprt/greatsql-8.4.4-5"
RUN=/tmp/opencode/greatsql-run
SOCK=$RUN/mysql.sock

# 1. 版本和编译注释来自源码包的 8.4.4-5。
"$TREE/bin/mysqld" --version | grep -q 'Ver 8.4.4-5'
"$TREE/bin/mysqld" --version | grep -q 'GreatSQL'

# 2. 运行时 OpenSSL / libaio / ncurses 从安装树解析，不依赖宿主 / 环境变量。
#    ldd 打印的是 rpath 命中的路径，会带 bin/..；libssl 由 MySQL 自己装到
#    lib/private（STANDALONE 布局的预期），libaio / ncurses 在 phprt 收的 lib/phprt。
ldd "$TREE/bin/mysqld" | grep -q "libssl.so.3 => $TREE/bin/../lib/private/libssl.so.3"
ldd "$TREE/bin/mysqld" | grep -q "libaio.so.1 => $TREE/bin/../lib/phprt/libaio.so.1"
ldd "$TREE/bin/mysql" | grep -q "libncurses.so.6 => $TREE/bin/../lib/phprt/libncurses.so.6"

# 3. 初始化数据目录。
rm -rf "$RUN"
mkdir -p "$RUN/data"
"$TREE/bin/mysqld" --no-defaults \
    --basedir="$TREE" \
    --datadir="$RUN/data" \
    --initialize-insecure \
    --log-error="$RUN/init.err"

# 4. 启动，只走 socket，避免和宿主已有实例抢端口。
"$TREE/bin/mysqld" --no-defaults \
    --basedir="$TREE" \
    --datadir="$RUN/data" \
    --socket="$SOCK" \
    --pid-file="$RUN/mysqld.pid" \
    --log-error="$RUN/run.err" \
    --skip-networking \
    --mysqlx=OFF &
pid=$!
trap 'kill "$pid" 2>/dev/null || true' EXIT
for _ in $(seq 120); do
    [ -S "$SOCK" ] && break
    sleep 0.5
done
test -S "$SOCK"

# 5. SQL：版本、InnoDB、建库建表、写入读回。
out=$("$TREE/bin/mysql" --no-defaults -uroot --socket="$SOCK" -N -e "
    SELECT VERSION(), @@version_comment;
    CREATE DATABASE greatsql_test;
    CREATE TABLE greatsql_test.t (id INT PRIMARY KEY, v VARCHAR(32)) ENGINE=InnoDB;
    INSERT INTO greatsql_test.t VALUES (1, 'hello');
    SELECT v FROM greatsql_test.t WHERE id = 1;
    SELECT ENGINE FROM information_schema.ENGINES
      WHERE ENGINE = 'InnoDB' AND SUPPORT IN ('DEFAULT', 'YES');
")
grep -q '^8.4.4-5' <<<"$out"
grep -q 'GreatSQL' <<<"$out"
grep -qx hello <<<"$out"
grep -qx InnoDB <<<"$out"

# 6. 正常关闭。
"$TREE/bin/mysqladmin" --no-defaults -uroot --socket="$SOCK" shutdown
wait "$pid" || true
trap - EXIT

echo OK
