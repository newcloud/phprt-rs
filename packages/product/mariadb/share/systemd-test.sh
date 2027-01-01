#!/bin/bash
# 验证 MariaDB 的 systemd feature：
#   1. systemd unit 文件存在且通过 systemd-analyze verify；
#   2. 设置 NOTIFY_SOCKET 启动 mariadbd 后能收到 READY=1 和 STOPPING=1。
# 用法：systemd-test.sh [安装树]；默认用仓库里 .phprt/mariadb-11.4.14。
set -euo pipefail

script_dir=$(CDPATH= cd -- "$(dirname -- "$0")" && pwd)
repo_root=$(CDPATH= cd -- "$script_dir/../../../.." && pwd)
tree=${1:-${MARIADB_TREE:-$repo_root/.phprt/mariadb-11.4.14}}
tmp_base=${MARIADB_SYSTEMD_TMP:-/tmp/opencode}

unit_dir="$tree/support-files/systemd"
for f in \
    "$tree/bin/mariadbd" \
    "$tree/bin/mariadb" \
    "$tree/bin/mariadb-admin" \
    "$tree/bin/mariadb-service-convert" \
    "$unit_dir/mariadb.service" \
    "$unit_dir/mariadb@.service"; do
  [ -e "$f" ] || {
    echo "缺少 systemd feature 产物：$f（先用 --feature systemd 安装）" >&2
    exit 1
  }
done
command -v systemd-analyze >/dev/null || {
  echo "缺少 systemd-analyze（需要宿主 systemd 工具）" >&2
  exit 1
}
systemd-analyze verify --man=no "$unit_dir/mariadb.service" "$unit_dir/mariadb@.service"

mkdir -p "$tmp_base"
work=$(mktemp -d "$tmp_base/mariadb-systemd.XXXXXX")
notify_sock="$work/notify.sock"
notify_out="$work/notify.txt"
listener=""
cleanup() {
  if [ -S "$work/mariadb.sock" ]; then
    "$tree/bin/mariadb-admin" --no-defaults -uroot --socket="$work/mariadb.sock" shutdown >/dev/null 2>&1 || true
  fi
  if [ -n "$listener" ] && kill -0 "$listener" 2>/dev/null; then
    kill "$listener" 2>/dev/null || true
    wait "$listener" 2>/dev/null || true
  fi
  rm -rf "$work"
}
trap cleanup EXIT

mkdir -p "$work/data"
"$tree/scripts/mariadb-install-db" --no-defaults \
  --basedir="$tree" --datadir="$work/data" \
  --auth-root-authentication-method=normal --skip-test-db >/dev/null

python3 - "$notify_sock" "$notify_out" <<'PY' &
import socket, sys
path, out = sys.argv[1], sys.argv[2]
s = socket.socket(socket.AF_UNIX, socket.SOCK_DGRAM)
s.bind(path)
s.settimeout(20)
msgs = []
try:
    while True:
        data, _ = s.recvfrom(4096)
        msgs.append(data.decode(errors="replace"))
        with open(out, "w") as f:
            f.write("\n---\n".join(msgs))
        if any("STOPPING=1" in m for m in msgs):
            break
except socket.timeout:
    pass
PY
listener=$!
for i in $(seq 1 50); do
  [ -S "$notify_sock" ] && break
  sleep 0.1
done
[ -S "$notify_sock" ] || { echo "NOTIFY_SOCKET 监听未就绪" >&2; exit 1; }

NOTIFY_SOCKET="$notify_sock" "$tree/bin/mariadbd" --no-defaults \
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
for i in $(seq 1 50); do
  grep -q "READY=1" "$notify_out" 2>/dev/null && break
  sleep 0.2
done
grep -q "READY=1" "$notify_out" || {
  echo "未收到 sd_notify READY=1：" >&2
  cat "$notify_out" >&2 || true
  exit 1
}
"$tree/bin/mariadb" --no-defaults -uroot --socket="$work/mariadb.sock" -N -B -e "SELECT VERSION();"
"$tree/bin/mariadb-admin" --no-defaults -uroot --socket="$work/mariadb.sock" shutdown >/dev/null
for i in $(seq 1 50); do
  grep -q "STOPPING=1" "$notify_out" 2>/dev/null && break
  sleep 0.1
done
grep -q "STOPPING=1" "$notify_out" || {
  echo "未收到 sd_notify STOPPING=1：" >&2
  cat "$notify_out" >&2 || true
  exit 1
}
echo "systemd unit verify + sd_notify OK"
