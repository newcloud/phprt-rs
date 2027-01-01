#!/usr/bin/env bash
# GreatSQL 8.4 + --runtime-lib jemalloc 安装/启动测试。
# 使用独立 datadir 和端口，不动现有实例；配置模板在 my.cnf.example。
set -euo pipefail

HERE="$(cd "$(dirname "${BASH_SOURCE[0]}")" && pwd)"
REPO="$(cd "$HERE/../../../.." && pwd)"
P="${PHPRT:-/home/z/.cargo/target/debug/phprt}"
TREE="${GREATSQL_TREE:-$REPO/.phprt/greatsql-8.4.4-5}"
WORK="${WORK:-/tmp/opencode/greatsql-jemalloc-test}"
PORT="${PORT:-33997}"

cd "$REPO"
"$P" install greatsql@8.4 --runtime-lib jemalloc --parallel 8
"$P" show greatsql@8.4

B="$TREE/bin"
L="$TREE/lib/phprt/libjemalloc.so"
[ -x "$B/mysqld" ] || { echo "缺少 $B/mysqld" >&2; exit 1; }
[ -f "$L" ] || { echo "缺少 $L（安装树需要 --runtime-lib jemalloc）" >&2; exit 1; }
if readelf -d "$B/mysqld" 2>/dev/null | grep -qi jemalloc; then
    echo "$B/mysqld 不应链接 jemalloc" >&2
    exit 1
fi

if [ -e "$WORK" ]; then
    chmod -R u+w "$WORK" 2>/dev/null || true
    rm -rf "$WORK"
fi
mkdir -p "$WORK/data"

sed -e "s|@WORK@|$WORK|g" -e "s|@PORT@|$PORT|g" \
    "$HERE/my.cnf.example" > "$WORK/my.cnf"

cleanup() {
    if [ -f "$WORK/mysqld.pid" ]; then
        "$B/mysqladmin" --no-defaults -uroot -S "$WORK/mysql.sock" shutdown \
            >/dev/null 2>&1 || true
        sleep 1
    fi
    rm -rf "$WORK"
}
trap cleanup EXIT

LD_PRELOAD="$L" MALLOC_CONF="prof:true" \
    "$B/mysqld" --defaults-file="$WORK/my.cnf" --initialize-insecure --user=z \
    >"$WORK/init.out" 2>&1
setsid env LD_PRELOAD="$L" MALLOC_CONF="prof:true" \
    "$B/mysqld" --defaults-file="$WORK/my.cnf" >"$WORK/server.out" 2>&1 </dev/null &

READY=0
for _ in $(seq 1 30); do
    if "$B/mysqladmin" --no-defaults -uroot -S "$WORK/mysql.sock" ping >/dev/null 2>&1; then
        READY=1
        break
    fi
    sleep 1
done
[ "$READY" = 1 ] || { echo "mysqld 未在 30 秒内就绪；日志：" >&2; tail -30 "$WORK/error.log" >&2; exit 1; }

PID="$(cat "$WORK/mysqld.pid")"
grep -q "libjemalloc.so.2" "/proc/$PID/maps" || {
    echo "mysqld 映射里没有 libjemalloc.so.2" >&2
    exit 1
}
lsof -p "$PID" 2>/dev/null | grep -F "mem" | grep -F "libjemalloc.so.2"

"$B/mysql" --no-defaults -uroot -S "$WORK/mysql.sock" -e "
  SELECT VERSION();
  SHOW VARIABLES LIKE 'jemalloc%';
  CREATE DATABASE IF NOT EXISTS t;
  USE t;
  DROP TABLE IF EXISTS x;
  CREATE TABLE x(id INT PRIMARY KEY, v VARCHAR(32));
  INSERT INTO x VALUES (1,'hello'),(2,'jemalloc');
  SELECT COUNT(*), SUM(id), MAX(v) FROM x;
"
"$B/mysqladmin" --no-defaults -uroot -S "$WORK/mysql.sock" shutdown
rm -f "$WORK/mysqld.pid"
