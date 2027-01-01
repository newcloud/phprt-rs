#!/usr/bin/env bash
# Redis systemd --user 模板测试。
#
# 1. 用临时配置渲染 redis.conf 和 redis.service，并执行 systemd-analyze verify；
# 2. 用 systemd-run --user 启动临时 transient unit，验证 PING / SET / GET；
# 3. 停止 unit 并删除临时目录。
#
# 不写 ~/.config/systemd/user，也不修改任何现有 user unit。
#
# 环境变量：
#   REDIS_TREE   Redis 安装树，默认 <repo>/.phprt/redis-8.12.2
#   WORK         临时目录，默认 /tmp/opencode/redis-share-systemd-test
#   PORT         监听端口，默认 19380
#   BIND_ADDR    监听地址，默认 127.0.0.1
#   UNIT         临时 unit 名，默认 redis-share-systemd-test
set -euo pipefail

HERE="$(cd "$(dirname "${BASH_SOURCE[0]}")" && pwd)"
REPO="$(cd "$HERE/../../../.." && pwd)"
TREE="${REDIS_TREE:-$REPO/.phprt/redis-8.12.2}"
WORK="${WORK:-/tmp/opencode/redis-share-systemd-test}"
PORT="${PORT:-19380}"
BIND_ADDR="${BIND_ADDR:-127.0.0.1}"
UNIT="${UNIT:-redis-share-systemd-test}"

SERVER="$TREE/bin/redis-server"
CLI="$TREE/bin/redis-cli"
[ -x "$SERVER" ] || {
    echo "缺少 $SERVER（设置 REDIS_TREE 或先 phprt install redis@8.12）" >&2
    exit 1
}
[ -x "$CLI" ] || {
    echo "缺少 $CLI（设置 REDIS_TREE 或先 phprt install redis@8.12）" >&2
    exit 1
}
command -v systemd-run >/dev/null 2>&1 || { echo "缺少 systemd-run" >&2; exit 1; }
command -v systemd-analyze >/dev/null 2>&1 || { echo "缺少 systemd-analyze" >&2; exit 1; }
command -v systemctl >/dev/null 2>&1 || { echo "缺少 systemctl" >&2; exit 1; }

if "$CLI" -h "$BIND_ADDR" -p "$PORT" ping >/dev/null 2>&1; then
    echo "$BIND_ADDR:$PORT 已有 Redis 响应，换一个 PORT 再测" >&2
    exit 1
fi

if [ -e "$WORK" ]; then
    rm -rf "$WORK"
fi
mkdir -p "$WORK/data"

stop_unit() {
    systemctl --user stop "$UNIT" >/dev/null 2>&1 || true
    systemctl --user reset-failed "$UNIT" >/dev/null 2>&1 || true
}
cleanup() {
    stop_unit
    rm -rf "$WORK"
}
trap cleanup EXIT

sed -e "s|@BIND_ADDR@|$BIND_ADDR|g" \
    -e "s|@PORT@|$PORT|g" \
    -e "s|@DATA_DIR@|$WORK/data|g" \
    "$HERE/redis.conf.example" > "$WORK/redis.conf"
sed -e "s|@TREE@|$TREE|g" \
    -e "s|@CONF@|$WORK/redis.conf|g" \
    "$HERE/redis.service.example" > "$WORK/redis.service"

systemd-analyze verify "$WORK/redis.service"

EXEC_LINE="$(sed -n 's/^ExecStart=//p' "$WORK/redis.service" | head -n 1)"
[ -n "$EXEC_LINE" ] || { echo "模板缺少 ExecStart" >&2; exit 1; }
read -r -a EXEC_CMD <<< "$EXEC_LINE"

stop_unit
systemd-run --user --unit="$UNIT" --collect \
    --property=Type=simple --property=Restart=no \
    "${EXEC_CMD[@]}"

READY=0
for _ in $(seq 1 30); do
    if [ "$("$CLI" -h "$BIND_ADDR" -p "$PORT" ping 2>/dev/null || true)" = "PONG" ]; then
        READY=1
        break
    fi
    if ! systemctl --user is-active --quiet "$UNIT"; then
        echo "临时 unit 提前退出；状态和日志：" >&2
        systemctl --user status --no-pager "$UNIT" >&2 || true
        journalctl --user -u "$UNIT" -n 30 --no-pager >&2 || true
        exit 1
    fi
    sleep 0.2
done
if [ "$READY" != 1 ]; then
    echo "临时 unit 未在 6 秒内就绪；状态和日志：" >&2
    systemctl --user status --no-pager "$UNIT" >&2 || true
    journalctl --user -u "$UNIT" -n 30 --no-pager >&2 || true
    exit 1
fi

KEY="redis-share:systemd:$$"
VALUE="hello-systemd-user"
PING="$("$CLI" -h "$BIND_ADDR" -p "$PORT" ping)"
SET="$("$CLI" -h "$BIND_ADDR" -p "$PORT" set "$KEY" "$VALUE" EX 60)"
GET="$("$CLI" -h "$BIND_ADDR" -p "$PORT" get "$KEY")"
DEL="$("$CLI" -h "$BIND_ADDR" -p "$PORT" del "$KEY")"
[ "$PING" = PONG ]
[ "$SET" = OK ]
[ "$GET" = "$VALUE" ]
[ "$DEL" = 1 ]

MAIN_PID="$(systemctl --user show -p MainPID --value "$UNIT")"
ACTIVE="$(systemctl --user show -p ActiveState --value "$UNIT")"
echo "$("$SERVER" --version)"
echo "unit=$UNIT active=$ACTIVE MainPID=$MAIN_PID"
echo "bind=$BIND_ADDR port=$PORT ping=$PING set=$SET get=$GET del=$DEL"

stop_unit
if "$CLI" -h "$BIND_ADDR" -p "$PORT" ping >/dev/null 2>&1; then
    echo "临时 unit 停止后端口仍有 Redis 响应" >&2
    exit 1
fi
echo "REDIS_SHARE_SYSTEMD_TEST_OK"
