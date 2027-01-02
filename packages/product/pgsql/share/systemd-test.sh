#!/usr/bin/env bash
# 验证已启用 systemd feature 的 pgsql 安装树：USE_SYSTEMD、libsystemd 链接和 sd_notify。
set -euo pipefail

ROOT=${1:-$(pwd)}
ROOT=$(cd "$ROOT" && pwd)
T=${TREE:-$ROOT/.phprt/pgsql-18.7}
RUN=${RUN:-/tmp/opencode/pgsql-systemd-smoke}
PORT=${PORT:-55457}

if [ ! -x "$T/bin/postgres" ] || [ ! -x "$T/bin/psql" ] \
    || ! "$T/bin/pg_config" --configure | grep -q -- '--with-systemd'; then
    echo "安装树没有启用 systemd feature（pg_config --configure 缺少 --with-systemd）。" >&2
    echo "请先启用 systemd feature 重新安装：phprt install pgsql@18 --feature systemd --reinstall" >&2
    exit 2
fi

T=$(cd "$T" && pwd)
if ! grep -q '#define USE_SYSTEMD 1' "$T/include/server/pg_config.h"; then
    echo "pg_config.h 未定义 USE_SYSTEMD" >&2
    exit 2
fi
if command -v ldd >/dev/null 2>&1; then
    if ! ldd "$T/bin/postgres" 2>/dev/null | grep -q 'libsystemd'; then
        echo "postgres 没有链接 libsystemd" >&2
        exit 2
    fi
fi
if ! command -v python3 >/dev/null 2>&1; then
    echo "systemd 烟测需要 python3 接收 NOTIFY_SOCKET 的 datagram" >&2
    exit 2
fi

rm -rf "$RUN"
mkdir -p "$RUN"
"$T/bin/initdb" -D "$RUN/data" -U postgres -A trust --no-locale -E UTF8 \
    >/tmp/opencode/pgsql-systemd-initdb.log 2>&1

python3 - "$RUN/notify.sock" "$RUN/notify.log" <<'PY' &
import socket, sys, time

path, out = sys.argv[1], sys.argv[2]
s = socket.socket(socket.AF_UNIX, socket.SOCK_DGRAM)
s.bind(path)
s.settimeout(20)
deadline = time.time() + 20
with open(out, "w") as f:
    while time.time() < deadline:
        try:
            data = s.recv(4096)
        except socket.timeout:
            break
        f.write(data.decode(errors="replace") + "\n")
        f.flush()
        if b"STOPPING=1" in data:
            break
PY
LPID=$!
trap 'kill "$LPID" 2>/dev/null || true; "$T/bin/pg_ctl" -D "$RUN/data" -m fast -w stop >/dev/null 2>&1 || true' EXIT

for _ in $(seq 1 50); do
    [ -S "$RUN/notify.sock" ] && break
    sleep 0.1
done
[ -S "$RUN/notify.sock" ] || {
    echo "NOTIFY_SOCKET 监听 socket 未创建" >&2
    exit 1
}

NOTIFY_SOCKET="$RUN/notify.sock" "$T/bin/pg_ctl" -D "$RUN/data" -l "$RUN/postgres.log" \
    -o "-k $RUN -p $PORT" -w start
"$T/bin/psql" -h "$RUN" -p "$PORT" -U postgres -d postgres -X -At \
    -v ON_ERROR_STOP=1 -c "SELECT 'version=' || current_setting('server_version');"
NOTIFY_SOCKET="$RUN/notify.sock" "$T/bin/pg_ctl" -D "$RUN/data" -m fast -w stop
wait "$LPID" || true
trap - EXIT

if ! grep -qx 'READY=1' "$RUN/notify.log"; then
    echo "未收到 systemd READY=1 通知" >&2
    cat "$RUN/notify.log" >&2 || true
    exit 1
fi
if ! grep -qx 'STOPPING=1' "$RUN/notify.log"; then
    echo "未收到 systemd STOPPING=1 通知" >&2
    cat "$RUN/notify.log" >&2 || true
    exit 1
fi
echo SYSTEMD_OK
