#!/usr/bin/env bash
# GreatSQL systemd feature + jemalloc runtime-lib 测试。
#
# 前置：安装树已用 systemd feature 和 runtime-lib jemalloc 构建，例如：
#   phprt install greatsql@8.4 --feature rocksdb,router,systemd \
#     --runtime-lib jemalloc --parallel 8
#
# 用 systemd --user 临时 service 验证：
#   1. 生成的 systemd unit 通过 systemd-analyze verify；
#   2. Environment=LD_PRELOAD=... 能传给 mysqld，jemalloc 映射和 profiling 生效；
#   3. EnvironmentFile=... 里的 LD_PRELOAD=... 同样能传入。
set -euo pipefail

HERE="$(cd "$(dirname "${BASH_SOURCE[0]}")" && pwd)"
REPO="$(cd "$HERE/../../../.." && pwd)"
TREE="${GREATSQL_TREE:-$REPO/.phprt/greatsql-8.4.4-5}"
WORK="${WORK:-/tmp/opencode/greatsql-jemalloc-systemd-test}"
PORT="${PORT:-33996}"
B="$TREE/bin"
L="$TREE/lib/phprt/libjemalloc.so"
UNIT="${UNIT:-greatsql-jemalloc-systemd-test}"

[ -x "$B/mysqld" ] || { echo "缺少 $B/mysqld" >&2; exit 1; }
[ -f "$TREE/usr/lib/systemd/system/mysqld.service" ] || {
    echo "缺少 systemd unit：先用 --feature systemd 安装" >&2
    exit 1
}
[ -f "$L" ] || { echo "缺少 $L（安装树需要 --runtime-lib jemalloc）" >&2; exit 1; }
command -v systemd-run >/dev/null || { echo "缺少 systemd-run" >&2; exit 1; }

systemd-analyze verify \
    "$TREE/usr/lib/systemd/system/mysqld.service" \
    "$TREE/usr/lib/systemd/system/mysqld@.service"

if [ -e "$WORK" ]; then
    chmod -R u+w "$WORK" 2>/dev/null || true
    rm -rf "$WORK"
fi
mkdir -p "$WORK/data"
sed -e "s|@WORK@|$WORK|g" -e "s|@PORT@|$PORT|g" \
    "$HERE/my.cnf.example" > "$WORK/my.cnf"
sed -e "s|@TREE@|$TREE|g" \
    "$HERE/mysqld.service.example" > "$WORK/mysqld.service"
sed -e "s|@TREE@|$TREE|g" \
    "$HERE/mysqld@.service.example" > "$WORK/mysqld@.service"
systemd-analyze verify "$WORK/mysqld.service" "$WORK/mysqld@.service"
sed -e "s|@TREE@|$TREE|g" \
    "$HERE/mysqld.service.d-jemalloc.conf.example" > "$WORK/jemalloc.conf"
LD_PRELOAD_VALUE="$(sed -n 's|^Environment=LD_PRELOAD=||p' "$WORK/jemalloc.conf")"
MALLOC_CONF_VALUE="$(sed -n 's|^Environment=MALLOC_CONF=||p' "$WORK/jemalloc.conf")"
[ -n "$LD_PRELOAD_VALUE" ] && [ -n "$MALLOC_CONF_VALUE" ] || {
    echo "无法从 jemalloc.conf 模板解析 Environment" >&2
    exit 1
}

stop_unit() {
    systemctl --user stop "$UNIT" >/dev/null 2>&1 || true
    systemctl --user reset-failed "$UNIT" >/dev/null 2>&1 || true
}
cleanup() {
    stop_unit
    rm -rf "$WORK"
}
trap cleanup EXIT

wait_ready() {
    local i
    for i in $(seq 1 30); do
        if "$B/mysqladmin" --no-defaults -uroot -S "$WORK/mysql.sock" ping >/dev/null 2>&1; then
            return 0
        fi
        sleep 1
    done
    echo "mysqld 未在 30 秒内就绪；日志：" >&2
    tail -30 "$WORK/error.log" >&2 || true
    return 1
}

check_running() {
    local pid
    pid=$(systemctl --user show -p MainPID --value "$UNIT")
    echo "MainPID=$pid"
    systemctl --user show "$UNIT" -p ActiveState -p Environment --value
    grep -q "libjemalloc.so.2" "/proc/$pid/maps" || {
        echo "mysqld 映射里没有 libjemalloc.so.2" >&2
        exit 1
    }
    "$B/mysql" --no-defaults -uroot -S "$WORK/mysql.sock" -e "
      SELECT VERSION();
      SHOW VARIABLES LIKE 'jemalloc%';
      CREATE DATABASE IF NOT EXISTS t;
      USE t;
      DROP TABLE IF EXISTS x;
      CREATE TABLE x(id INT PRIMARY KEY, v VARCHAR(16));
      INSERT INTO x VALUES (1,'systemd'),(2,'jemalloc');
      SELECT COUNT(*), SUM(id), MAX(v) FROM x;
    "
}

# 初始化数据目录；测试进程仍由 z 用户运行。
LD_PRELOAD="$L" MALLOC_CONF="prof:true" \
    "$B/mysqld" --defaults-file="$WORK/my.cnf" --initialize-insecure --user=z \
    >"$WORK/init.out" 2>&1

# 1) Environment=LD_PRELOAD=...
stop_unit
systemd-run --user --unit="$UNIT" --collect \
    --property=Type=notify \
    --property=Environment=LD_PRELOAD="$LD_PRELOAD_VALUE" \
    --property=Environment=MALLOC_CONF="$MALLOC_CONF_VALUE" \
    "$B/mysqld" --defaults-file="$WORK/my.cnf"
wait_ready
check_running
"$B/mysqladmin" --no-defaults -uroot -S "$WORK/mysql.sock" shutdown
sleep 1
stop_unit

# 2) EnvironmentFile= 中写 LD_PRELOAD=...
sed -e "s|@TREE@|$TREE|g" \
    "$HERE/sysconfig-mysql.example" > "$WORK/systemd-env"
systemd-run --user --unit="$UNIT" --collect \
    --property=Type=notify \
    --property=EnvironmentFile="$WORK/systemd-env" \
    "$B/mysqld" --defaults-file="$WORK/my.cnf"
wait_ready
check_running
"$B/mysqladmin" --no-defaults -uroot -S "$WORK/mysql.sock" shutdown
sleep 1
stop_unit
