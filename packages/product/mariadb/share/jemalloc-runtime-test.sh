#!/bin/bash
# 验证 MariaDB 的 jemalloc feature：
#   1. mariadbd 不链接 jemalloc，但安装树 lib/phprt 里有 jemalloc 5.4 运行时库；
#   2. LD_PRELOAD 加载后 /proc/<pid>/maps 出现 libjemalloc.so.2；
#   3. SHOW GLOBAL VARIABLES LIKE 'version_malloc_library' 显示 jemalloc 5.4.0...
#   4. SQL 建库建表读写正常。
# 用法：jemalloc-runtime-test.sh [安装树]；默认用仓库里 .phprt/mariadb-11.4.14。
set -euo pipefail

script_dir=$(CDPATH= cd -- "$(dirname -- "$0")" && pwd)
repo_root=$(CDPATH= cd -- "$script_dir/../../../.." && pwd)
tree=${1:-${MARIADB_TREE:-$repo_root/.phprt/mariadb-11.4.14}}
tmp_base=${MARIADB_JEMALLOC_TMP:-/tmp/opencode}
lib="$tree/lib/phprt/libjemalloc.so"

[ -x "$tree/bin/mariadbd" ] || { echo "缺少 mariadbd: $tree/bin/mariadbd" >&2; exit 1; }
[ -f "$lib" ] || {
  echo "缺少 $lib（安装树需要用 --feature jemalloc 安装）" >&2
  exit 1
}
if readelf -d "$tree/bin/mariadbd" 2>/dev/null | grep -qi jemalloc; then
  echo "$tree/bin/mariadbd 不应直接链接 jemalloc" >&2
  exit 1
fi

mkdir -p "$tmp_base"
work=$(mktemp -d "$tmp_base/mariadb-jemalloc.XXXXXX")
cleanup() {
  if [ -S "$work/mariadb.sock" ]; then
    "$tree/bin/mariadb-admin" --no-defaults -uroot --socket="$work/mariadb.sock" shutdown >/dev/null 2>&1 || true
  fi
  if [ -f "$work/mariadb.pid" ]; then
    pid=$(cat "$work/mariadb.pid" 2>/dev/null || true)
    if [ -n "${pid:-}" ] && kill -0 "$pid" 2>/dev/null; then
      kill "$pid" 2>/dev/null || true
      sleep 1
      kill -9 "$pid" 2>/dev/null || true
    fi
  fi
  rm -rf "$work"
}
trap cleanup EXIT

mkdir -p "$work/data"
LD_PRELOAD="$lib" "$tree/scripts/mariadb-install-db" --no-defaults \
  --basedir="$tree" --datadir="$work/data" \
  --auth-root-authentication-method=normal --skip-test-db >/dev/null

LD_PRELOAD="$lib" "$tree/bin/mariadbd" --no-defaults \
  --basedir="$tree" --datadir="$work/data" \
  --socket="$work/mariadb.sock" --pid-file="$work/mariadb.pid" \
  --log-error="$work/mariadb.err" --skip-networking &
for i in $(seq 1 60); do
  [ -S "$work/mariadb.sock" ] && break
  sleep 0.25
done
if [ ! -S "$work/mariadb.sock" ]; then
  echo "mariadbd 未启动：" >&2
  cat "$work/mariadb.err" >&2 || true
  exit 1
fi
pid=$(cat "$work/mariadb.pid")
maps=$(grep -c 'libjemalloc.so.2' "/proc/$pid/maps" || true)
if [ "$maps" -lt 1 ]; then
  echo "mariadbd 进程映射里没有 libjemalloc.so.2" >&2
  exit 1
fi

client=("$tree/bin/mariadb" --no-defaults -uroot --socket="$work/mariadb.sock")
malloc_lib=$("${client[@]}" -N -B -e "SELECT @@version_malloc_library")
case "$malloc_lib" in
  "jemalloc 5.4.0"*) ;;
  *) echo "version_malloc_library 不是 jemalloc 5.4.0*: ${malloc_lib:-空}" >&2; exit 1 ;;
esac
"${client[@]}" -e "SELECT VERSION(); CREATE DATABASE smoke_test; CREATE TABLE smoke_test.t (id INT PRIMARY KEY, v VARCHAR(32)) ENGINE=InnoDB; INSERT INTO smoke_test.t VALUES (1, 'ok'); SELECT * FROM smoke_test.t;"
echo "jemalloc maps=$maps version_malloc_library=$malloc_lib"
