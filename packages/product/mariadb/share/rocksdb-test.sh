#!/bin/bash
# 验证 rocksdb feature（MyRocks 存储引擎）：
#   - lib/plugin/ha_rocksdb.so 和工具产物存在，压缩库全部来自安装树 lib/phprt/；
#   - 启动临时 mariadbd，加载 ha_rocksdb，确认 ROCKSDB 引擎可用；
#   - 创建 RocksDB 表，完成插入/更新/删除/查询；
#   - 停止并重启服务，确认 RocksDB 表数据持久化可读。
set -euo pipefail

script_dir=$(CDPATH= cd -- "$(dirname -- "$0")" && pwd)
repo_root=$(CDPATH= cd -- "$script_dir/../../../.." && pwd)
tree=${1:-${MARIADB_TREE:-$repo_root/.phprt/mariadb-11.4.14}}
tmp_base=${MARIADB_ROCKSDB_TMP:-/tmp/opencode}

plugin="$tree/lib/plugin/ha_rocksdb.so"
[ -f "$plugin" ] || {
  echo "缺少 $plugin（先用 --feature rocksdb 安装）" >&2
  exit 1
}
for bin in mariadb-ldb sst_dump myrocks_hotbackup; do
  [ -x "$tree/bin/$bin" ] || { echo "缺少 bin/$bin" >&2; exit 1; }
done

# 插件动态链接的四个压缩库和 zlib 都解析到安装树 lib/phprt/
phprt_real=$(readlink -f "$tree/lib/phprt")
needed=$(readelf -d "$plugin")
for lib in liblz4.so.1 libbz2.so.1.0 libsnappy.so.1 libzstd.so.1 libz.so.1; do
  grep -q "NEEDED.*${lib//./\\.}" <<<"$needed" || { echo "ha_rocksdb.so 缺少对 $lib 的 NEEDED" >&2; exit 1; }
done
ldd_out=$(ldd "$plugin")
for lib in liblz4.so libbz2.so libsnappy.so libzstd.so libz.so; do
  line=$(grep -E "[[:space:]]${lib//./\\.}\\." <<<"$ldd_out" | head -1 || true)
  path=$(sed -n 's/.* => \([^ ]*\).*/\1/p' <<<"$line")
  real=$(readlink -f "$path" 2>/dev/null || true)
  if [ -z "$real" ] || [ "${real#"$phprt_real"/}" = "$real" ]; then
    echo "$lib 未解析到安装树 lib/phprt: $line" >&2
    exit 1
  fi
done

# 服务端本身不直接链接 RocksDB 使用的压缩库
for bin in "$tree/bin/mariadbd" "$tree/lib/libmariadb.so.3"; do
  for lib in liblz4 libbz2 libsnappy libzstd; do
    if readelf -d "$bin" | grep -q "NEEDED.*${lib}\\.so"; then
      echo "$bin 不应直接链接 $lib" >&2
      exit 1
    fi
  done
done

mkdir -p "$tmp_base"
work=$(mktemp -d "$tmp_base/mariadb-rocksdb.XXXXXX")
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

start_server() {
  rm -f "$work/mariadb.sock" "$work/mariadb.pid"
  "$tree/bin/mariadbd" --no-defaults \
    --basedir="$tree" --datadir="$work/data" \
    --plugin-dir="$tree/lib/plugin" \
    --socket="$work/mariadb.sock" --pid-file="$work/mariadb.pid" \
    --log-error="$work/mariadb.err" --skip-networking &
  for _ in $(seq 1 120); do
    [ -S "$work/mariadb.sock" ] && return 0
    sleep 0.25
  done
  echo "mariadbd 未启动：" >&2
  cat "$work/mariadb.err" >&2 || true
  return 1
}

stop_server() {
  "$tree/bin/mariadb-admin" --no-defaults -uroot --socket="$work/mariadb.sock" shutdown >/dev/null
  for _ in $(seq 1 120); do
    [ -S "$work/mariadb.sock" ] || return 0
    sleep 0.25
  done
  echo "mariadbd 未停止" >&2
  return 1
}

mkdir -p "$work/data"
"$tree/scripts/mariadb-install-db" --no-defaults \
  --basedir="$tree" --datadir="$work/data" \
  --auth-root-authentication-method=normal --skip-test-db >/dev/null
start_server
client=("$tree/bin/mariadb" --no-defaults -uroot --socket="$work/mariadb.sock" -N -B)

status=$("${client[@]}" -e "SELECT PLUGIN_STATUS FROM information_schema.PLUGINS WHERE PLUGIN_NAME='ROCKSDB';" || true)
if [ "${status:-}" != "ACTIVE" ]; then
  "${client[@]}" -e "INSTALL SONAME 'ha_rocksdb';"
fi
status=$("${client[@]}" -e "SELECT PLUGIN_STATUS FROM information_schema.PLUGINS WHERE PLUGIN_NAME='ROCKSDB';")
[ "$status" = "ACTIVE" ] || { echo "ROCKSDB 插件状态应为 ACTIVE，实际: $status" >&2; exit 1; }
support=$("${client[@]}" -e "SELECT SUPPORT FROM information_schema.ENGINES WHERE ENGINE='ROCKSDB';")
case "$support" in
  YES|DEFAULT|ENABLED) ;;
  *) echo "ROCKSDB 引擎不可用: $support" >&2; exit 1 ;;
esac

"${client[@]}" -e "CREATE DATABASE rocksdb_test;
CREATE TABLE rocksdb_test.t (id INT PRIMARY KEY, v VARCHAR(64), body TEXT) ENGINE=ROCKSDB;
INSERT INTO rocksdb_test.t VALUES
  (1, 'one', REPEAT('abc', 200)),
  (2, 'two', REPEAT('def', 200)),
  (3, 'three', REPEAT('ghi', 200));
UPDATE rocksdb_test.t SET v='updated' WHERE id=2;
DELETE FROM rocksdb_test.t WHERE id=3;"
got=$("${client[@]}" -e "SELECT COUNT(*), GROUP_CONCAT(CONCAT(id, ':', v) ORDER BY id) FROM rocksdb_test.t;")
[ "$got" = $'2\t1:one,2:updated' ] || { echo "RocksDB 表读写结果不符: $got" >&2; exit 1; }
find "$work/data" -maxdepth 2 -name '#rocksdb' -type d | grep -q . || {
  echo "数据目录中没有 #rocksdb 目录" >&2
  exit 1
}

stop_server
start_server
status=$("${client[@]}" -e "SELECT PLUGIN_STATUS FROM information_schema.PLUGINS WHERE PLUGIN_NAME='ROCKSDB';" || true)
if [ "${status:-}" != "ACTIVE" ]; then
  "${client[@]}" -e "INSTALL SONAME 'ha_rocksdb';"
fi
got=$("${client[@]}" -e "SELECT COUNT(*), GROUP_CONCAT(CONCAT(id, ':', v) ORDER BY id) FROM rocksdb_test.t;")
[ "$got" = $'2\t1:one,2:updated' ] || { echo "重启后 RocksDB 表数据不符: $got" >&2; exit 1; }
"${client[@]}" -e "DROP DATABASE rocksdb_test;"
stop_server

echo "rocksdb OK: plugin=ACTIVE, engine=$support, restart persistence=OK"
