#!/usr/bin/env bash
# Redis 服务端启动与读写快速测试。
#
# 只使用临时目录和临时配置，不修改安装树；退出时停止 redis-server 并删除临时目录。
#
# 环境变量：
#   REDIS_TREE   Redis 安装树，默认 <repo>/.phprt/redis-8.12.2
#   WORK         临时目录，默认 /tmp/opencode/redis-share-test
#   PORT         监听端口，默认 19379
#   BIND_ADDR    监听地址，默认 127.0.0.1
set -euo pipefail

HERE="$(cd "$(dirname "${BASH_SOURCE[0]}")" && pwd)"
REPO="$(cd "$HERE/../../../.." && pwd)"
TREE="${REDIS_TREE:-$REPO/.phprt/redis-8.12.2}"
WORK="${WORK:-/tmp/opencode/redis-share-test}"
PORT="${PORT:-19379}"
BIND_ADDR="${BIND_ADDR:-127.0.0.1}"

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

if "$CLI" -h "$BIND_ADDR" -p "$PORT" ping >/dev/null 2>&1; then
    echo "$BIND_ADDR:$PORT 已有 Redis 响应，换一个 PORT 再测" >&2
    exit 1
fi

if [ -e "$WORK" ]; then
    rm -rf "$WORK"
fi
mkdir -p "$WORK/data"

SERVER_PID=""
cleanup() {
    if [ -n "$SERVER_PID" ] && kill -0 "$SERVER_PID" 2>/dev/null; then
        kill "$SERVER_PID" 2>/dev/null || true
        wait "$SERVER_PID" 2>/dev/null || true
    fi
    rm -rf "$WORK"
}
trap cleanup EXIT

sed -e "s|@BIND_ADDR@|$BIND_ADDR|g" \
    -e "s|@PORT@|$PORT|g" \
    -e "s|@DATA_DIR@|$WORK/data|g" \
    "$HERE/redis.conf.example" > "$WORK/redis.conf"

"$SERVER" "$WORK/redis.conf" >"$WORK/server.log" 2>&1 &
SERVER_PID=$!

READY=0
for _ in $(seq 1 30); do
    if [ "$("$CLI" -h "$BIND_ADDR" -p "$PORT" ping 2>/dev/null || true)" = "PONG" ]; then
        READY=1
        break
    fi
    if ! kill -0 "$SERVER_PID" 2>/dev/null; then
        echo "redis-server 提前退出；日志：" >&2
        tail -40 "$WORK/server.log" >&2 || true
        exit 1
    fi
    sleep 0.2
done
if [ "$READY" != 1 ]; then
    echo "redis-server 未在 6 秒内就绪；日志：" >&2
    tail -40 "$WORK/server.log" >&2 || true
    exit 1
fi

KEY="redis-share:smoke:$$"
VALUE="hello-redis"
PING="$("$CLI" -h "$BIND_ADDR" -p "$PORT" ping)"
SET="$("$CLI" -h "$BIND_ADDR" -p "$PORT" set "$KEY" "$VALUE" EX 60)"
GET="$("$CLI" -h "$BIND_ADDR" -p "$PORT" get "$KEY")"
DEL="$("$CLI" -h "$BIND_ADDR" -p "$PORT" del "$KEY")"
CONFIG_DIR="$("$CLI" -h "$BIND_ADDR" -p "$PORT" config get dir | tail -n 1)"

[ "$PING" = PONG ]
[ "$SET" = OK ]
[ "$GET" = "$VALUE" ]
[ "$DEL" = 1 ]
[ "$CONFIG_DIR" = "$WORK/data" ]

VERSION="$("$SERVER" --version)"
echo "$VERSION"
echo "bind=$BIND_ADDR port=$PORT dir=$CONFIG_DIR"
echo "ping=$PING set=$SET get=$GET del=$DEL"
echo "REDIS_SHARE_TEST_OK"
