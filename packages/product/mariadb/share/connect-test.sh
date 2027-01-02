#!/bin/bash
# 验证 connect feature（CONNECT 存储引擎）：
#   - lib/plugin/ha_connect.so 存在，只链接安装树 lib/phprt/ 的 libxml2 和 zlib，
#     未链接 ODBC / Mongo / JVM；
#   - 启动临时 mariadbd，加载 ha_connect，确认 CONNECT 引擎可用；
#   - CSV 表写入/读取，XML 表通过 libxml2 后端读取；
#   - 可选 JSON 表读写。
set -euo pipefail

script_dir=$(CDPATH= cd -- "$(dirname -- "$0")" && pwd)
repo_root=$(CDPATH= cd -- "$script_dir/../../../.." && pwd)
tree=${1:-${MARIADB_TREE:-$repo_root/.phprt/mariadb-11.4.14}}
tmp_base=${MARIADB_CONNECT_TMP:-/tmp/opencode}

plugin="$tree/lib/plugin/ha_connect.so"
[ -f "$plugin" ] || {
  echo "缺少 $plugin（先用 --feature connect 安装）" >&2
  exit 1
}

phprt_real=$(readlink -f "$tree/lib/phprt")
needed=$(readelf -d "$plugin")
for lib in libxml2.so.16 libz.so.1; do
  grep -q "NEEDED.*${lib//./\\.}" <<<"$needed" || { echo "ha_connect.so 缺少对 $lib 的 NEEDED" >&2; exit 1; }
done
ldd_out=$(ldd "$plugin")
for lib in libxml2.so libz.so; do
  line=$(grep -E "[[:space:]]${lib//./\\.}\\." <<<"$ldd_out" | head -1 || true)
  path=$(sed -n 's/.* => \([^ ]*\).*/\1/p' <<<"$line")
  real=$(readlink -f "$path" 2>/dev/null || true)
  if [ -z "$real" ] || [ "${real#"$phprt_real"/}" = "$real" ]; then
    echo "$lib 未解析到安装树 lib/phprt: $line" >&2
    exit 1
  fi
done
if grep -Eiq 'libodbc|libmongoc|libjvm|libjava' <<<"$ldd_out"; then
  echo "ha_connect.so 不应链接 ODBC/Mongo/JVM 库" >&2
  exit 1
fi

for bin in "$tree/bin/mariadbd" "$tree/lib/libmariadb.so.3"; do
  for lib in libxml2; do
    if readelf -d "$bin" | grep -q "NEEDED.*${lib}\\.so"; then
      echo "$bin 不应直接链接 $lib" >&2
      exit 1
    fi
  done
done

mkdir -p "$tmp_base"
work=$(mktemp -d "$tmp_base/mariadb-connect.XXXXXX")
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
status=$("${client[@]}" -e "SELECT PLUGIN_STATUS FROM information_schema.PLUGINS WHERE PLUGIN_NAME='CONNECT';" || true)
if [ "${status:-}" != "ACTIVE" ]; then
  "${client[@]}" -e "INSTALL SONAME 'ha_connect';"
fi
status=$("${client[@]}" -e "SELECT PLUGIN_STATUS FROM information_schema.PLUGINS WHERE PLUGIN_NAME='CONNECT';")
[ "$status" = "ACTIVE" ] || { echo "CONNECT 插件状态应为 ACTIVE，实际: $status" >&2; exit 1; }
support=$("${client[@]}" -e "SELECT SUPPORT FROM information_schema.ENGINES WHERE ENGINE='CONNECT';")
case "$support" in
  YES|DEFAULT|ENABLED) ;;
  *) echo "CONNECT 引擎不可用: $support" >&2; exit 1 ;;
esac

"${client[@]}" -e "CREATE DATABASE connect_test;"

# CSV 文件表：写入后核对查询结果和底层文件
"${client[@]}" -e "CREATE TABLE connect_test.csv_t (
  id INT NOT NULL,
  name CHAR(16) NOT NULL
) ENGINE=CONNECT TABLE_TYPE=CSV FILE_NAME='csv_t.csv'
  HEADER=1 SEP_CHAR=',' QUOTED=1;
INSERT INTO connect_test.csv_t VALUES (1, 'alpha'), (2, 'beta');"
got=$("${client[@]}" -e "SELECT COUNT(*), GROUP_CONCAT(CONCAT(id, ':', name) ORDER BY id) FROM connect_test.csv_t;")
[ "$got" = $'2\t1:alpha,2:beta' ] || { echo "CSV 表读写结果不符: $got" >&2; exit 1; }
[ -f "$work/data/connect_test/csv_t.csv" ] || { echo "CSV 文件未生成" >&2; exit 1; }
grep -q 'alpha' "$work/data/connect_test/csv_t.csv" || { echo "CSV 文件内容不符" >&2; exit 1; }

# XML 文件表：通过 libxml2 后端读取
cat > "$work/data/connect_test/data.xml" <<'XML'
<?xml version="1.0" encoding="UTF-8"?>
<rows>
  <row><id>1</id><name>alpha</name></row>
  <row><id>2</id><name>beta</name></row>
</rows>
XML
"${client[@]}" -e "CREATE TABLE connect_test.xml_t (
  id INT,
  name CHAR(16)
) ENGINE=CONNECT TABLE_TYPE=XML FILE_NAME='data.xml'
  TABNAME='rows' OPTION_LIST='rownode=row,xmlsup=libxml2';"
got=$("${client[@]}" -e "SELECT COUNT(*), GROUP_CONCAT(CONCAT(id, ':', name) ORDER BY id) FROM connect_test.xml_t;")
[ "$got" = $'2\t1:alpha,2:beta' ] || { echo "XML(libxml2) 表读取结果不符: $got" >&2; exit 1; }

# JSON 表读写
"${client[@]}" -e "CREATE TABLE connect_test.json_t (
  id INT NOT NULL,
  name CHAR(16) NOT NULL
) ENGINE=CONNECT TABLE_TYPE=JSON FILE_NAME='json_t.json';
INSERT INTO connect_test.json_t VALUES (1, 'alpha'), (2, 'beta');"
got=$("${client[@]}" -e "SELECT COUNT(*), GROUP_CONCAT(CONCAT(id, ':', name) ORDER BY id) FROM connect_test.json_t;")
[ "$got" = $'2\t1:alpha,2:beta' ] || { echo "JSON 表读写结果不符: $got" >&2; exit 1; }

echo "connect OK: plugin=ACTIVE, engine=$support, CSV+XML(libxml2)+JSON OK"
