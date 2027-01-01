#!/bin/bash
# 验证 MariaDB 的 mariabackup feature：
#   1. bin/mariadb-backup 与 bin/mbstream 存在且可运行；
#   2. 临时 datadir 上做一次完整在线备份 -> --prepare -> --copy-back，
#      启动恢复后的服务并核对备份时的数据；
#   3. 用 --stream=mbstream 备份、mbstream -x 解包并 --prepare 成功。
# 用法：mariabackup-test.sh [安装树]；默认用仓库里 .phprt/mariadb-11.4.14。
set -euo pipefail

script_dir=$(CDPATH= cd -- "$(dirname -- "$0")" && pwd)
repo_root=$(CDPATH= cd -- "$script_dir/../../../.." && pwd)
tree=${1:-${MARIADB_TREE:-$repo_root/.phprt/mariadb-11.4.14}}
tmp_base=${MARIADB_BACKUP_TMP:-/tmp/opencode}
backup_bin="$tree/bin/mariadb-backup"
mbstream_bin="$tree/bin/mbstream"

for f in "$tree/bin/mariadbd" "$tree/bin/mariadb" "$tree/bin/mariadb-admin" \
         "$backup_bin" "$mbstream_bin"; do
  [ -x "$f" ] || { echo "缺少可执行文件：$f（先用 --feature mariabackup 安装）" >&2; exit 1; }
done
"$backup_bin" --version
"$mbstream_bin" --help 2>&1 | head -2

mkdir -p "$tmp_base"
work=$(mktemp -d "$tmp_base/mariadb-mariabackup.XXXXXX")
data="$work/data"
restore="$work/restore"
backup="$work/backup"
stream="$work/backup.mbstream"
stream_dir="$work/stream_extract"
sock_data="$work/data.sock"
sock_restore="$work/restore.sock"

stop_server() {
  local sock=$1
  if [ -S "$sock" ]; then
    "$tree/bin/mariadb-admin" --no-defaults -uroot --socket="$sock" shutdown >/dev/null 2>&1 || true
  fi
}
cleanup() {
  stop_server "$sock_data"
  stop_server "$sock_restore"
  rm -rf "$work"
}
trap cleanup EXIT

start_server() {
  local data_dir=$1 sock=$2 err=$3
  "$tree/bin/mariadbd" --no-defaults \
    --basedir="$tree" --datadir="$data_dir" \
    --socket="$sock" --pid-file="$data_dir/mariadb.pid" \
    --log-error="$err" --skip-networking &
  for i in $(seq 1 80); do
    [ -S "$sock" ] && return 0
    sleep 0.25
  done
  echo "mariadbd 未启动：" >&2
  cat "$err" >&2 || true
  return 1
}

mkdir -p "$data" "$restore" "$backup" "$stream_dir"
"$tree/scripts/mariadb-install-db" --no-defaults \
  --basedir="$tree" --datadir="$data" \
  --auth-root-authentication-method=normal --skip-test-db >/dev/null
start_server "$data" "$sock_data" "$work/data.err"
client=("$tree/bin/mariadb" --no-defaults -uroot --socket="$sock_data")
"${client[@]}" -e "CREATE DATABASE backup_test; CREATE TABLE backup_test.t (id INT PRIMARY KEY, v VARCHAR(32)) ENGINE=InnoDB; INSERT INTO backup_test.t VALUES (1, 'before-backup'), (2, 'row2');"

echo "== backup"
"$backup_bin" --no-defaults --backup --target-dir="$backup" \
  --datadir="$data" --socket="$sock_data" --user=root >"$work/backup.log" 2>&1
tail -2 "$work/backup.log"

echo "== prepare"
"$backup_bin" --no-defaults --prepare --target-dir="$backup" >"$work/prepare.log" 2>&1
tail -2 "$work/prepare.log"

echo "== stream backup + mbstream extract + prepare"
"$backup_bin" --no-defaults --backup --stream=mbstream \
  --datadir="$data" --socket="$sock_data" --user=root >"$stream" 2>"$work/stream.log"
"$mbstream_bin" -x -C "$stream_dir" <"$stream"
[ -f "$stream_dir/ibdata1" ] || { echo "mbstream 解包后缺少 ibdata1" >&2; exit 1; }
"$backup_bin" --no-defaults --prepare --target-dir="$stream_dir" >"$work/stream-prepare.log" 2>&1
tail -2 "$work/stream-prepare.log"

# 备份完成后写入一条新数据，恢复后不应出现这条数据。
"${client[@]}" -e "INSERT INTO backup_test.t VALUES (3, 'after-backup');"
stop_server "$sock_data"

echo "== copy-back"
"$backup_bin" --no-defaults --copy-back --target-dir="$backup" --datadir="$restore" >"$work/copy.log" 2>&1
tail -2 "$work/copy.log"

echo "== restore check"
start_server "$restore" "$sock_restore" "$work/restore.err"
got=$("$tree/bin/mariadb" --no-defaults -uroot --socket="$sock_restore" -N -B \
  -e "SELECT GROUP_CONCAT(CONCAT(id, ':', v) ORDER BY id) FROM backup_test.t;")
echo "restored rows: $got"
if [ "$got" != "1:before-backup,2:row2" ]; then
  echo "恢复结果与备份点不一致: $got" >&2
  exit 1
fi
echo "mariabackup full backup/prepare/copy-back and mbstream stream OK"
