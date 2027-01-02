#!/bin/bash
# 验证 spider feature（Spider 存储引擎）：
#   - lib/plugin/ha_spider.so 存在，无缺失的动态库依赖；
#   - 启动临时 mariadbd，加载 ha_spider，确认 SPIDER 引擎可用；
#   - 用本地 socket 和后端 InnoDB 表创建 ENGINE=SPIDER 表，
#     验证通过 Spider 表读取、插入、更新、删除会作用到后端表。
set -euo pipefail

script_dir=$(CDPATH= cd -- "$(dirname -- "$0")" && pwd)
repo_root=$(CDPATH= cd -- "$script_dir/../../../.." && pwd)
tree=${1:-${MARIADB_TREE:-$repo_root/.phprt/mariadb-11.4.14}}
tmp_base=${MARIADB_SPIDER_TMP:-/tmp/opencode}

plugin="$tree/lib/plugin/ha_spider.so"
[ -f "$plugin" ] || {
  echo "缺少 $plugin（先用 --feature spider 安装）" >&2
  exit 1
}
if ldd "$plugin" | grep -q 'not found'; then
  echo "ha_spider.so 存在未解析的动态库：" >&2
  ldd "$plugin" >&2
  exit 1
fi
if readelf -d "$plugin" | grep -q 'NEEDED.*libmariadb'; then
  echo "ha_spider.so 不应直接链接 libmariadb" >&2
  exit 1
fi

mkdir -p "$tmp_base"
work=$(mktemp -d "$tmp_base/mariadb-spider.XXXXXX")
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
  --plugin-dir="$tree/lib/plugin" \
  --socket="$work/mariadb.sock" --pid-file="$work/mariadb.pid" \
  --log-error="$work/mariadb.err" --skip-networking &
for _ in $(seq 1 120); do
  [ -S "$work/mariadb.sock" ] && break
  sleep 0.25
done
if [ ! -S "$work/mariadb.sock" ]; then
  echo "mariadbd 未启动：" >&2
  cat "$work/mariadb.err" >&2 || true
  exit 1
fi

client=("$tree/bin/mariadb" --no-defaults -uroot --socket="$work/mariadb.sock" -N -B)
status=$("${client[@]}" -e "SELECT PLUGIN_STATUS FROM information_schema.PLUGINS WHERE PLUGIN_NAME='SPIDER';" || true)
if [ "${status:-}" != "ACTIVE" ]; then
  "${client[@]}" -e "INSTALL SONAME 'ha_spider';"
fi
status=$("${client[@]}" -e "SELECT PLUGIN_STATUS FROM information_schema.PLUGINS WHERE PLUGIN_NAME='SPIDER';")
[ "$status" = "ACTIVE" ] || { echo "SPIDER 插件状态应为 ACTIVE，实际: $status" >&2; exit 1; }
support=$("${client[@]}" -e "SELECT SUPPORT FROM information_schema.ENGINES WHERE ENGINE='SPIDER';")
case "$support" in
  YES|DEFAULT|ENABLED) ;;
  *) echo "SPIDER 引擎不可用: $support" >&2; exit 1 ;;
esac

"${client[@]}" -e "SET GLOBAL spider_same_server_link=1;
CREATE DATABASE spider_test;
CREATE TABLE spider_test.backend (id INT PRIMARY KEY, v VARCHAR(32)) ENGINE=InnoDB;
INSERT INTO spider_test.backend VALUES (1, 'one'), (2, 'two');
CREATE SERVER spider_srv FOREIGN DATA WRAPPER mysql
  OPTIONS (host 'localhost', user 'root', socket '$work/mariadb.sock');
CREATE TABLE spider_test.spider_t (
  id INT PRIMARY KEY,
  v VARCHAR(32)
) ENGINE=SPIDER COMMENT='wrapper \"mysql\", srv \"spider_srv\", database \"spider_test\", table \"backend\"';"

got=$("${client[@]}" -e "SELECT COUNT(*), GROUP_CONCAT(CONCAT(id, ':', v) ORDER BY id) FROM spider_test.spider_t;")
[ "$got" = $'2\t1:one,2:two' ] || { echo "Spider 表初始读取不符: $got" >&2; exit 1; }

"${client[@]}" -e "INSERT INTO spider_test.spider_t VALUES (3, 'three');
UPDATE spider_test.spider_t SET v='updated' WHERE id=2;
DELETE FROM spider_test.spider_t WHERE id=1;"
got_spider=$("${client[@]}" -e "SELECT COUNT(*), GROUP_CONCAT(CONCAT(id, ':', v) ORDER BY id) FROM spider_test.spider_t;")
got_backend=$("${client[@]}" -e "SELECT COUNT(*), GROUP_CONCAT(CONCAT(id, ':', v) ORDER BY id) FROM spider_test.backend;")
[ "$got_spider" = $'2\t2:updated,3:three' ] || { echo "Spider 表读写结果不符: $got_spider" >&2; exit 1; }
[ "$got_backend" = $'2\t2:updated,3:three' ] || { echo "后端表数据未同步: $got_backend" >&2; exit 1; }

"${client[@]}" -e "DROP TABLE spider_test.spider_t; DROP TABLE spider_test.backend; DROP SERVER spider_srv; DROP DATABASE spider_test;"
echo "spider OK: plugin=ACTIVE, engine=$support, backend CRUD sync=OK"
