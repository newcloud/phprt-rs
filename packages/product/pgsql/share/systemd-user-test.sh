#!/usr/bin/env bash
# 验证已启用 systemd feature 的 pgsql 安装树能被 systemd --user 以 Type=notify 启动和停止。
#
# 前置：安装树带 systemd feature，例如：
#   phprt install pgsql@18 --feature systemd --reinstall
# 需要可用的 systemd --user manager（XDG_RUNTIME_DIR 和 systemctl --user 正常）。
set -euo pipefail

ROOT=${1:-$(pwd)}
ROOT=$(cd "$ROOT" && pwd)
T=${TREE:-$ROOT/.phprt/pgsql-18.7}
RUN=${RUN:-/tmp/opencode/pgsql-systemd-user-smoke}
PORT=${PORT:-55458}
UNIT=${UNIT:-pgsql-systemd-user-test}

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
command -v systemd-run >/dev/null 2>&1 || { echo "缺少 systemd-run" >&2; exit 2; }
command -v systemctl >/dev/null 2>&1 || { echo "缺少 systemctl" >&2; exit 2; }
if ! systemctl --user show-environment >/dev/null 2>&1; then
    echo "systemd --user 不可用（需要可用的 user manager 和 XDG_RUNTIME_DIR）" >&2
    exit 2
fi

cleanup() {
    systemctl --user stop "$UNIT" >/dev/null 2>&1 || true
    systemctl --user reset-failed "$UNIT" >/dev/null 2>&1 || true
    rm -rf "$RUN"
}
trap cleanup EXIT

rm -rf "$RUN"
mkdir -p "$RUN"
"$T/bin/initdb" -D "$RUN/data" -U postgres -A trust --no-locale -E UTF8 \
    >/tmp/opencode/pgsql-systemd-user-initdb.log 2>&1

systemctl --user stop "$UNIT" >/dev/null 2>&1 || true
systemctl --user reset-failed "$UNIT" >/dev/null 2>&1 || true

if ! systemd-run --user --unit="$UNIT" --collect \
    --property=Type=notify \
    --property=TimeoutStartSec=30 \
    --property=TimeoutStopSec=30 \
    "$T/bin/postgres" -D "$RUN/data" \
    -c listen_addresses= \
    -c unix_socket_directories="$RUN" \
    -c port="$PORT"; then
    echo "systemd --user 启动 postgres 失败" >&2
    systemctl --user status "$UNIT" --no-pager >&2 || true
    journalctl --user -u "$UNIT" -n 30 --no-pager >&2 || true
    exit 1
fi

STATE=$(systemctl --user show -p ActiveState --value "$UNIT")
TYPE=$(systemctl --user show -p Type --value "$UNIT")
MAINPID=$(systemctl --user show -p MainPID --value "$UNIT")
[ "$STATE" = "active" ] || {
    echo "systemd unit 状态不是 active：$STATE" >&2
    exit 1
}
[ "$TYPE" = "notify" ] || {
    echo "systemd unit Type 不是 notify：$TYPE" >&2
    exit 1
}
[ "$MAINPID" -gt 0 ] || {
    echo "systemd unit 没有 MainPID" >&2
    exit 1
}
ps -p "$MAINPID" -o comm= | grep -qx postgres || {
    echo "MainPID $MAINPID 不是 postgres 进程" >&2
    ps -p "$MAINPID" -o pid,comm,args >&2 || true
    exit 1
}

OUT=$("$T/bin/psql" -h "$RUN" -p "$PORT" -U postgres -d postgres -X -At \
    -v ON_ERROR_STOP=1 <<'SQL'
SELECT 'version=' || current_setting('server_version');
CREATE TABLE systemd_t (id int);
INSERT INTO systemd_t VALUES (1), (2);
SELECT 'rows=' || count(*) FROM systemd_t;
SQL
)
printf '%s\n' "$OUT" | grep -q '^version=' || {
    echo "psql 通过 systemd --user 实例查询失败" >&2
    printf '%s\n' "$OUT" >&2
    exit 1
}
printf '%s\n' "$OUT" | grep -qx 'rows=2' || {
    echo "systemd --user 实例查询结果不符合预期" >&2
    printf '%s\n' "$OUT" >&2
    exit 1
}

systemctl --user stop "$UNIT"
for _ in $(seq 1 50); do
    STATE=$(systemctl --user show -p ActiveState --value "$UNIT" 2>/dev/null || echo inactive)
    [ "$STATE" = "inactive" ] || [ "$STATE" = "failed" ] && break
    sleep 0.1
done
if kill -0 "$MAINPID" 2>/dev/null; then
    echo "systemctl --user stop 后 postgres 仍在运行（PID $MAINPID）" >&2
    exit 1
fi

systemctl --user reset-failed "$UNIT" >/dev/null 2>&1 || true
trap - EXIT
rm -rf "$RUN"
echo SYSTEMD_USER_OK
