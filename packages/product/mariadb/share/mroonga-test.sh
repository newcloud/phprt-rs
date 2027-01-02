#!/bin/bash
# 验证 mroonga feature（Mroonga 全文检索存储引擎）：
#   - lib/plugin/ha_mroonga.so 与 share/mroonga 数据文件存在，插件不依赖宿主
#     zlib/lz4/mecab/kytea/libstemmer/zeromq/libevent/msgpack 等可选库；
#   - 启动临时 mariadbd，加载 mroonga，确认 MROONGA 引擎可用；
#   - 创建 ENGINE=Mroonga 表和 FULLTEXT 索引，验证布尔模式检索、更新/删除后的索引同步。
set -euo pipefail

script_dir=$(CDPATH= cd -- "$(dirname -- "$0")" && pwd)
repo_root=$(CDPATH= cd -- "$script_dir/../../../.." && pwd)
tree=${1:-${MARIADB_TREE:-$repo_root/.phprt/mariadb-11.4.14}}
tmp_base=${MARIADB_MROONGA_TMP:-/tmp/opencode}

plugin="$tree/lib/plugin/ha_mroonga.so"
[ -f "$plugin" ] || {
  echo "缺少 $plugin（先用 --feature mroonga 安装）" >&2
  exit 1
}
for f in share/mroonga/install.sql share/mroonga/uninstall.sql; do
  [ -f "$tree/$f" ] || { echo "缺少 $f" >&2; exit 1; }
done
if ldd "$plugin" | grep -q 'not found'; then
  echo "ha_mroonga.so 存在未解析的动态库：" >&2
  ldd "$plugin" >&2
  exit 1
fi
if ldd "$plugin" | grep -qE 'lib(z\.so|lz4|mecab|kytea|stemmer|zmq|event|msgpack|zstd)'; then
  echo "ha_mroonga.so 不应链接宿主可选库：" >&2
  ldd "$plugin" >&2
  exit 1
fi

mkdir -p "$tmp_base"
work=$(mktemp -d "$tmp_base/mariadb-mroonga.XXXXXX")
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
status=$("${client[@]}" -e "SELECT PLUGIN_STATUS FROM information_schema.PLUGINS WHERE LOWER(PLUGIN_NAME)='mroonga';" || true)
if [ "${status:-}" != "ACTIVE" ]; then
  "${client[@]}" -e "INSTALL PLUGIN mroonga SONAME 'ha_mroonga.so';"
fi
status=$("${client[@]}" -e "SELECT PLUGIN_STATUS FROM information_schema.PLUGINS WHERE LOWER(PLUGIN_NAME)='mroonga';")
[ "$status" = "ACTIVE" ] || { echo "Mroonga 插件状态应为 ACTIVE，实际: $status" >&2; exit 1; }
support=$("${client[@]}" -e "SELECT SUPPORT FROM information_schema.ENGINES WHERE LOWER(ENGINE)='mroonga';")
case "$support" in
  YES|DEFAULT|ENABLED) ;;
  *) echo "Mroonga 引擎不可用: $support" >&2; exit 1 ;;
esac

"${client[@]}" --default-character-set=utf8mb4 -e "SET NAMES utf8mb4;
CREATE DATABASE mroonga_test;
CREATE TABLE mroonga_test.articles (
  id INT PRIMARY KEY,
  title VARCHAR(255) NOT NULL,
  body TEXT NOT NULL,
  FULLTEXT INDEX ft_body (body) COMMENT 'tokenizer \"TokenBigramSplitSymbolAlphaDigit\"'
) ENGINE=Mroonga DEFAULT CHARSET=utf8mb4;
INSERT INTO mroonga_test.articles VALUES
  (1, 'Mroonga intro', 'MariaDB fulltext search with Mroonga'),
  (2, 'Spider intro', 'Spider is another storage engine'),
  (3, '天気', '明日の天気について');"

got=$("${client[@]}" -e "SELECT GROUP_CONCAT(id ORDER BY id) FROM mroonga_test.articles WHERE MATCH(body) AGAINST('Mroonga' IN BOOLEAN MODE);")
[ "$got" = "1" ] || { echo "英文全文检索结果不符: $got" >&2; exit 1; }
got=$("${client[@]}" --default-character-set=utf8mb4 -e "SELECT GROUP_CONCAT(id ORDER BY id) FROM mroonga_test.articles WHERE MATCH(body) AGAINST('天気' IN BOOLEAN MODE);")
[ "$got" = "3" ] || { echo "日文全文检索结果不符: $got" >&2; exit 1; }

"${client[@]}" -e "UPDATE mroonga_test.articles SET body='Mroonga fulltext search updated' WHERE id=1;
DELETE FROM mroonga_test.articles WHERE id=2;"
got=$("${client[@]}" -e "SELECT COUNT(*) FROM mroonga_test.articles WHERE MATCH(body) AGAINST('MariaDB' IN BOOLEAN MODE);")
[ "$got" = "0" ] || { echo "更新后旧词仍命中: $got" >&2; exit 1; }
got=$("${client[@]}" -e "SELECT GROUP_CONCAT(id ORDER BY id) FROM mroonga_test.articles WHERE MATCH(body) AGAINST('updated' IN BOOLEAN MODE);")
[ "$got" = "1" ] || { echo "更新后新词未命中: $got" >&2; exit 1; }
got=$("${client[@]}" -e "SELECT COUNT(*) FROM mroonga_test.articles WHERE MATCH(body) AGAINST('Spider' IN BOOLEAN MODE);")
[ "$got" = "0" ] || { echo "删除后仍命中 Spider: $got" >&2; exit 1; }
got=$("${client[@]}" -e "SELECT COUNT(*) FROM mroonga_test.articles;")
[ "$got" = "2" ] || { echo "删除后总行数不符: $got" >&2; exit 1; }

"${client[@]}" -e "DROP DATABASE mroonga_test;"
echo "mroonga OK: plugin=ACTIVE, engine=$support, fulltext EN/JA + update/delete OK"
