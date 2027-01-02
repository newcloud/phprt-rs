#!/bin/bash
# 验证 MariaDB 的四个压缩 provider feature：
#   provider-lz4 / provider-bzip2 / provider-lzma / provider-snappy
# 前置：安装时启用 --feature provider-lz4,provider-bzip2,provider-lzma,provider-snappy。
# 对每个 provider：加载插件，核对插件状态和 Innodb_have_* 状态，切换到对应
# innodb_compression_algorithm，创建 PAGE_COMPRESSED=1 的 InnoDB 表并读写数据。
set -euo pipefail

script_dir=$(CDPATH= cd -- "$(dirname -- "$0")" && pwd)
repo_root=$(CDPATH= cd -- "$script_dir/../../../.." && pwd)
tree=${1:-${MARIADB_TREE:-$repo_root/.phprt/mariadb-11.4.14}}
tmp_base=${MARIADB_COMPRESS_TMP:-/tmp/opencode}

for alg in lz4 bzip2 lzma snappy; do
  [ -f "$tree/lib/plugin/provider_${alg}.so" ] || {
    echo "缺少 lib/plugin/provider_${alg}.so（先用 --feature provider-lz4,provider-bzip2,provider-lzma,provider-snappy 安装）" >&2
    exit 1
  }
done

mkdir -p "$tmp_base"
work=$(mktemp -d "$tmp_base/mariadb-compress.XXXXXX")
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
"$tree/scripts/mariadb-install-db" --no-defaults \
  --basedir="$tree" --datadir="$work/data" \
  --auth-root-authentication-method=normal --skip-test-db >/dev/null
"$tree/bin/mariadbd" --no-defaults \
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

client=("$tree/bin/mariadb" --no-defaults -uroot --socket="$work/mariadb.sock" -N -B)
for alg in lz4 bzip2 lzma snappy; do
  plugin="provider_${alg}"
  current=$("${client[@]}" -e "SELECT PLUGIN_STATUS FROM information_schema.PLUGINS WHERE PLUGIN_NAME='${plugin}';" || true)
  if [ "${current:-}" != "ACTIVE" ]; then
    "${client[@]}" -e "INSTALL PLUGIN ${plugin} SONAME '${plugin}.so';"
  fi
  status=$("${client[@]}" -e "SELECT PLUGIN_STATUS FROM information_schema.PLUGINS WHERE PLUGIN_NAME='${plugin}';")
  [ "$status" = "ACTIVE" ] || { echo "$plugin 状态应为 ACTIVE，实际: $status" >&2; exit 1; }
  have=$("${client[@]}" -e "SHOW GLOBAL STATUS LIKE 'Innodb_have_${alg}';" | awk '{print $2}')
  [ "$have" = "ON" ] || { echo "Innodb_have_${alg} 应为 ON，实际: $have" >&2; exit 1; }
  "${client[@]}" -e "SET GLOBAL innodb_compression_algorithm='${alg}';"
  active_alg=$("${client[@]}" -e "SELECT @@innodb_compression_algorithm;")
  [ "$active_alg" = "$alg" ] || { echo "innodb_compression_algorithm 应为 $alg，实际: $active_alg" >&2; exit 1; }
  "${client[@]}" -e "CREATE DATABASE IF NOT EXISTS compress_test; DROP TABLE IF EXISTS compress_test.t_${alg}; CREATE TABLE compress_test.t_${alg} (id INT PRIMARY KEY, v TEXT) ENGINE=InnoDB PAGE_COMPRESSED=1; INSERT INTO compress_test.t_${alg} VALUES (1, REPEAT('abc', 200)), (2, REPEAT('def', 200));"
  got=$("${client[@]}" -e "SELECT COUNT(*), SUM(LENGTH(v)) FROM compress_test.t_${alg};")
  [ "$got" = $'2\t1200' ] || { echo "t_${alg} 读写结果不符: $got" >&2; exit 1; }
  "${client[@]}" -e "DROP TABLE compress_test.t_${alg}; SET GLOBAL innodb_compression_algorithm=DEFAULT;"
  echo "${plugin}: ACTIVE, Innodb_have_${alg}=ON, page_compressed table OK"
done
echo "compression providers OK"
