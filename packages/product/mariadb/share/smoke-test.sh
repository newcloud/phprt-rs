#!/bin/bash
# 对已安装的 MariaDB 核心产品做一次独立烟测：临时 datadir/socket/端口启动，
# 初始化、建库建表读写、查 version_malloc_library，最后关闭并清理临时目录。
# 用法：smoke-test.sh [安装树]；默认用仓库里 .phprt/mariadb-11.4.14。
set -euo pipefail

script_dir=$(CDPATH= cd -- "$(dirname -- "$0")" && pwd)
repo_root=$(CDPATH= cd -- "$script_dir/../../../.." && pwd)
tree=${1:-${MARIADB_TREE:-$repo_root/.phprt/mariadb-11.4.14}}
tmp_base=${MARIADB_SMOKE_TMP:-/tmp/opencode}
port=${MARIADB_SMOKE_PORT:-33306}

if [ ! -x "$tree/bin/mariadbd" ]; then
  echo "找不到 mariadbd: $tree/bin/mariadbd" >&2
  exit 1
fi
mkdir -p "$tmp_base"
work=$(mktemp -d "$tmp_base/mariadb-smoke.XXXXXX")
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
echo "== version"
"$tree/bin/mariadbd" --version
"$tree/bin/mariadb" --version

echo "== mariadb-install-db"
"$tree/scripts/mariadb-install-db" --no-defaults \
  --basedir="$tree" --datadir="$work/data" \
  --auth-root-authentication-method=normal --skip-test-db >/dev/null

echo "== start on port $port"
"$tree/bin/mariadbd" --no-defaults \
  --basedir="$tree" --datadir="$work/data" \
  --socket="$work/mariadb.sock" --pid-file="$work/mariadb.pid" \
  --log-error="$work/mariadb.err" \
  --port="$port" --bind-address=127.0.0.1 \
  --skip-name-resolve &
for i in $(seq 1 60); do
  [ -S "$work/mariadb.sock" ] && break
  sleep 1
done
if [ ! -S "$work/mariadb.sock" ]; then
  echo "mariadbd 未启动：" >&2
  cat "$work/mariadb.err" >&2 || true
  exit 1
fi

client=("$tree/bin/mariadb" --no-defaults -uroot --socket="$work/mariadb.sock")
version=$("${client[@]}" -N -B -e "SELECT VERSION()")
case "$version" in
  *-MariaDB) ;;
  *) echo "意外的 VERSION(): $version" >&2; exit 1 ;;
esac
malloc_lib=$("${client[@]}" -N -B -e "SHOW GLOBAL VARIABLES LIKE 'version_malloc_library'" | awk '{print $2}')
if [ "$malloc_lib" != "system" ]; then
  echo "核心产品 version_malloc_library 应为 system，实际: ${malloc_lib:-空}" >&2
  exit 1
fi

echo "== SQL smoke"
"${client[@]}" \
  -e "SELECT VERSION(), @@version_comment AS server_comment; CREATE DATABASE smoke_test; CREATE TABLE smoke_test.t (id INT PRIMARY KEY, v VARCHAR(32)) ENGINE=InnoDB; INSERT INTO smoke_test.t VALUES (1, 'ok'); SELECT * FROM smoke_test.t;"
echo "version_malloc_library=$malloc_lib"
echo "OK"
