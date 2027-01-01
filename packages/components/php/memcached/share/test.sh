#!/usr/bin/env bash
# PHP memcached 扩展连接 Memcached 的端到端测试：Memcached 类读写 + PHP session。
#
# 默认在临时目录启动一个临时 memcached（不修改安装树和用户配置），再运行
# php-memcached-smoke.php 和 php-memcached-session.php；退出时停止 memcached、
# 删除临时目录。也可以设置 MEMCACHED_ADDR=host:port 连接已有 Memcached。
#
# 环境变量：
#   PHP_BIN          带 memcached 扩展的 PHP，默认 PATH 里的 php
#   MEMCACHED_ADDR   已有 Memcached 地址 host:port；设置后不启动临时 memcached
#   MEMCACHED_HOST   临时 Memcached 监听地址/连接地址，默认 127.0.0.1
#   MEMCACHED_PORT   临时 Memcached / 连接端口，默认 19382
#   SESSION_PREFIX   session key 前缀，默认取 memcached.sess_prefix
#   MEMCACHED_TREE   Memcached 安装树，默认 <repo>/.phprt/memcached-1.6.47
#   WORK             临时目录，默认 /tmp/opencode/php-memcached-share-test
set -euo pipefail

HERE="$(cd "$(dirname "${BASH_SOURCE[0]}")" && pwd)"
REPO="$(cd "$HERE/../../../../.." && pwd)"
PHP_BIN="${PHP_BIN:-php}"
MEMCACHED_ADDR="${MEMCACHED_ADDR:-}"
MEMCACHED_HOST="${MEMCACHED_HOST:-127.0.0.1}"
MEMCACHED_PORT="${MEMCACHED_PORT:-19382}"
MEMCACHED_TREE="${MEMCACHED_TREE:-$REPO/.phprt/memcached-1.6.47}"
WORK="${WORK:-/tmp/opencode/php-memcached-share-test}"
SESSION_PREFIX="${SESSION_PREFIX:-}"

command -v "$PHP_BIN" >/dev/null 2>&1 || { echo "找不到 PHP_BIN: $PHP_BIN" >&2; exit 1; }
PHP_BIN="$(command -v "$PHP_BIN")"
"$PHP_BIN" -r 'exit(extension_loaded("memcached") && class_exists("Memcached") ? 0 : 1);' || {
    echo "PHP 缺少 memcached 扩展或 Memcached 类: $PHP_BIN（用 PHP_BIN 指定已带该扩展的 PHP）" >&2
    exit 1
}

echo "php=$("$PHP_BIN" -r 'echo PHP_VERSION, " ", (PHP_ZTS ? "ZTS" : "NTS");')"
echo "memcached_ext=$("$PHP_BIN" -r 'echo phpversion("memcached");')"
echo "session_support=$("$PHP_BIN" -r 'echo (defined("Memcached::HAVE_SESSION") && Memcached::HAVE_SESSION) ? "yes" : "no";')"

SERVER_PID=""
WORK_CREATED=0
cleanup() {
    local status=$?
    if [ -n "$SERVER_PID" ] && kill -0 "$SERVER_PID" 2>/dev/null; then
        kill "$SERVER_PID" 2>/dev/null || true
        wait "$SERVER_PID" 2>/dev/null || true
    fi
    if [ "$status" -ne 0 ] && [ "$WORK_CREATED" = 1 ] && [ -f "$WORK/server.log" ]; then
        echo "--- memcached 日志（最后 40 行）---" >&2
        tail -40 "$WORK/server.log" >&2 || true
    fi
    if [ "$WORK_CREATED" = 1 ]; then
        rm -rf "$WORK"
    fi
}
trap cleanup EXIT

port_in_use() {
    (exec 3<>"/dev/tcp/$MEMCACHED_HOST/$MEMCACHED_PORT") 2>/dev/null
}

if [ -n "$MEMCACHED_ADDR" ]; then
    case "$MEMCACHED_ADDR" in
        *:*)
            MEMCACHED_HOST="${MEMCACHED_ADDR%:*}"
            MEMCACHED_PORT="${MEMCACHED_ADDR##*:}"
            ;;
        *)
            echo "MEMCACHED_ADDR 需要 host:port 格式: $MEMCACHED_ADDR" >&2
            exit 1
            ;;
    esac
else
    BIN="$MEMCACHED_TREE/bin/memcached"
    [ -x "$BIN" ] || {
        echo "缺少 $BIN（设置 MEMCACHED_TREE，或用 MEMCACHED_ADDR 连接已有 Memcached）" >&2
        exit 1
    }
    if port_in_use; then
        echo "$MEMCACHED_HOST:$MEMCACHED_PORT 已有服务响应，换一个 MEMCACHED_PORT 或设置 MEMCACHED_ADDR" >&2
        exit 1
    fi

    WORK_CREATED=1
    if [ -e "$WORK" ]; then
        rm -rf "$WORK"
    fi
    mkdir -p "$WORK"

    ARGS=(-l "$MEMCACHED_HOST" -p "$MEMCACHED_PORT" -U 0 -m 64)
    if [ "$(id -u)" = 0 ]; then
        ARGS+=(-u root)
    fi
    "$BIN" "${ARGS[@]}" >"$WORK/server.log" 2>&1 &
    SERVER_PID=$!

    READY=0
    for _ in $(seq 1 50); do
        if port_in_use; then
            READY=1
            break
        fi
        if ! kill -0 "$SERVER_PID" 2>/dev/null; then
            echo "临时 memcached 提前退出；日志：" >&2
            tail -40 "$WORK/server.log" >&2 || true
            exit 1
        fi
        sleep 0.1
    done
    if [ "$READY" != 1 ]; then
        echo "临时 memcached 未在 5 秒内就绪；日志：" >&2
        tail -40 "$WORK/server.log" >&2 || true
        exit 1
    fi
fi

MEMCACHED_HOST="$MEMCACHED_HOST" MEMCACHED_PORT="$MEMCACHED_PORT" \
    "$PHP_BIN" "$HERE/php-memcached-smoke.php"

MEMCACHED_HOST="$MEMCACHED_HOST" MEMCACHED_PORT="$MEMCACHED_PORT" \
SESSION_PREFIX="$SESSION_PREFIX" \
    "$PHP_BIN" -d session.save_handler=memcached \
    -d "session.save_path=$MEMCACHED_HOST:$MEMCACHED_PORT" \
    -d session.use_cookies=0 \
    "$HERE/php-memcached-session.php"

echo "PHP_MEMCACHED_SHARE_TEST_OK"
