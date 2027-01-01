#!/usr/bin/env bash
# PHP Redis 扩展端到端测试：Redis 类连接 + PHP session 保存到 Redis。
#
# 默认在临时目录启动一个临时 Redis（不修改安装树和用户配置），再运行
# php-redis-smoke.php 和 php-redis-session.php；退出时停止 Redis、删除临时目录。
# 也可以设置 REDIS_ADDR 连接已有 Redis，此时脚本不会启动或停止 Redis。
#
# 环境变量：
#   PHP_BIN         带 redis 扩展的 PHP，默认 PATH 里的 php
#   REDIS_ADDR      已有 Redis 地址 host:port；设置后不启动临时 Redis
#   REDIS_HOST      临时 Redis 监听地址/连接地址，默认 127.0.0.1
#   REDIS_PORT      临时 Redis / 连接端口，默认 19381
#   REDIS_DB        Redis database，默认 0
#   SESSION_PREFIX  session key 前缀，默认 PHPREDIS_SESSION:
#   REDIS_TREE      Redis 安装树，默认 <repo>/.phprt/redis-8.12.2
#   WORK            临时目录，默认 /tmp/opencode/php-redis-share-test
set -euo pipefail

HERE="$(cd "$(dirname "${BASH_SOURCE[0]}")" && pwd)"
REPO="$(cd "$HERE/../../../../.." && pwd)"
PHP_BIN="${PHP_BIN:-php}"
REDIS_ADDR="${REDIS_ADDR:-}"
REDIS_HOST="${REDIS_HOST:-127.0.0.1}"
REDIS_PORT="${REDIS_PORT:-19381}"
REDIS_DB="${REDIS_DB:-0}"
SESSION_PREFIX="${SESSION_PREFIX:-PHPREDIS_SESSION:}"
REDIS_TREE="${REDIS_TREE:-$REPO/.phprt/redis-8.12.2}"
WORK="${WORK:-/tmp/opencode/php-redis-share-test}"

command -v "$PHP_BIN" >/dev/null 2>&1 || { echo "找不到 PHP_BIN: $PHP_BIN" >&2; exit 1; }
PHP_BIN="$(command -v "$PHP_BIN")"
"$PHP_BIN" -r 'exit(extension_loaded("redis") && class_exists("Redis") ? 0 : 1);' || {
    echo "PHP 缺少 redis 扩展或 Redis 类: $PHP_BIN（用 PHP_BIN 指定已带该扩展的 PHP）" >&2
    exit 1
}

echo "php=$("$PHP_BIN" -r 'echo PHP_VERSION, " ", (PHP_ZTS ? "ZTS" : "NTS");')"
echo "redis_ext=$("$PHP_BIN" -r 'echo phpversion("redis");')"

REDIS_PID=""
WORK_CREATED=""
cleanup() {
    if [ -n "$REDIS_PID" ] && kill -0 "$REDIS_PID" 2>/dev/null; then
        kill "$REDIS_PID" 2>/dev/null || true
        wait "$REDIS_PID" 2>/dev/null || true
    fi
    if [ -n "$WORK_CREATED" ]; then
        rm -rf "$WORK"
    fi
}
trap cleanup EXIT

if [ -n "$REDIS_ADDR" ]; then
    case "$REDIS_ADDR" in
        *:*) ;;
        *) echo "REDIS_ADDR 需要 host:port 格式: $REDIS_ADDR" >&2; exit 1 ;;
    esac
    REDIS_HOST="${REDIS_ADDR%:*}"
    REDIS_PORT="${REDIS_ADDR##*:}"
else
    SERVER="$REDIS_TREE/bin/redis-server"
    CLI="$REDIS_TREE/bin/redis-cli"
    [ -x "$SERVER" ] || {
        echo "缺少 $SERVER（设置 REDIS_TREE，或用 REDIS_ADDR 连接已有 Redis）" >&2
        exit 1
    }
    [ -x "$CLI" ] || {
        echo "缺少 $CLI（设置 REDIS_TREE，或用 REDIS_ADDR 连接已有 Redis）" >&2
        exit 1
    }
    if "$CLI" -h "$REDIS_HOST" -p "$REDIS_PORT" ping >/dev/null 2>&1; then
        echo "$REDIS_HOST:$REDIS_PORT 已有 Redis 响应，换一个 REDIS_PORT 或设置 REDIS_ADDR" >&2
        exit 1
    fi

    WORK_CREATED=1
    if [ -e "$WORK" ]; then
        rm -rf "$WORK"
    fi
    mkdir -p "$WORK/data"

    "$SERVER" --bind "$REDIS_HOST" --port "$REDIS_PORT" \
        --dir "$WORK/data" --save "" --appendonly no --daemonize no \
        >"$WORK/redis.log" 2>&1 &
    REDIS_PID=$!

    READY=0
    for _ in $(seq 1 30); do
        if [ "$("$CLI" -h "$REDIS_HOST" -p "$REDIS_PORT" ping 2>/dev/null || true)" = "PONG" ]; then
            READY=1
            break
        fi
        if ! kill -0 "$REDIS_PID" 2>/dev/null; then
            echo "临时 Redis 提前退出；日志：" >&2
            tail -40 "$WORK/redis.log" >&2 || true
            exit 1
        fi
        sleep 0.2
    done
    if [ "$READY" != 1 ]; then
        echo "临时 Redis 未在 6 秒内就绪；日志：" >&2
        tail -40 "$WORK/redis.log" >&2 || true
        exit 1
    fi
fi

REDIS_HOST="$REDIS_HOST" REDIS_PORT="$REDIS_PORT" REDIS_DB="$REDIS_DB" \
    "$PHP_BIN" "$HERE/php-redis-smoke.php"

SAVE_PATH="tcp://${REDIS_HOST}:${REDIS_PORT}?database=${REDIS_DB}&prefix=${SESSION_PREFIX}&timeout=2&read_timeout=2"
REDIS_HOST="$REDIS_HOST" REDIS_PORT="$REDIS_PORT" REDIS_DB="$REDIS_DB" \
SESSION_PREFIX="$SESSION_PREFIX" \
    "$PHP_BIN" -d session.save_handler=redis \
    -d "session.save_path=\"$SAVE_PATH\"" \
    "$HERE/php-redis-session.php"

echo "PHP_REDIS_SHARE_TEST_OK"
