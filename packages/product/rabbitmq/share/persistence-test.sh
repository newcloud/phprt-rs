#!/usr/bin/env bash
# RabbitMQ 4.4 durable 队列与消息跨重启持久化测试。
#
# 在安装树外的临时工作目录启动节点，发布一条持久消息到 durable 队列，停止节点，
# 复用同一数据目录重启节点，确认队列和消息仍在，取回校验后删除队列；最后清理
# 节点、自定义端口 epmd 和临时目录，并比较安装树清单。
#
# 环境变量：
#   RABBITMQ_TREE   RabbitMQ 安装树，默认 <repo>/.phprt/rabbitmq-4.4.2
#   PHP_BIN         带 amqp 扩展的 PHP，默认 PATH 里的 php
#   WORK            临时目录（不能在安装树内），默认 /tmp/opencode/rabbitmq-persistence-test
#   AMQP_PORT       AMQP 监听端口，默认 16929
#   DIST_PORT       Erlang 分布监听端口，默认 26929
#   EPMD_PORT       本次测试专用 epmd 端口，默认 14389
set -euo pipefail

HERE="$(cd "$(dirname "${BASH_SOURCE[0]}")" && pwd)"
REPO="$(cd "$HERE/../../../.." && pwd)"
TREE="${RABBITMQ_TREE:-$REPO/.phprt/rabbitmq-4.4.2}"
PHP_BIN="${PHP_BIN:-php}"
WORK="${WORK:-/tmp/opencode/rabbitmq-persistence-test}"
AMQP_PORT="${AMQP_PORT:-16929}"
DIST_PORT="${DIST_PORT:-26929}"
EPMD_PORT="${EPMD_PORT:-14389}"

command -v erl >/dev/null 2>&1 || {
    echo "缺少 erl（RabbitMQ 4.4 运行需要 Erlang/OTP 27.0～29.x）" >&2
    exit 1
}
ERL_OTP="$(erl -noshell -eval 'io:format("~s", [erlang:system_info(otp_release)]), halt().' 2>/dev/null)" || {
    echo "运行 erl 查询 Erlang 版本失败" >&2
    exit 1
}
case "$ERL_OTP" in
    27|28|29) ;;
    *)
        echo "Erlang/OTP 版本=$ERL_OTP 不在 RabbitMQ 4.4 支持范围 27～29 内" >&2
        exit 1
        ;;
esac
command -v epmd >/dev/null 2>&1 || { echo "缺少 epmd（随 Erlang/OTP 提供）" >&2; exit 1; }

[ -d "$TREE" ] || {
    echo "缺少安装树 $TREE（设置 RABBITMQ_TREE 或先 phprt install rabbitmq@4.4）" >&2
    exit 1
}
TREE="$(cd "$TREE" && pwd -P)"
for f in sbin/rabbitmq-server sbin/rabbitmqctl; do
    [ -x "$TREE/$f" ] || {
        echo "缺少 $TREE/$f（设置 RABBITMQ_TREE 或先 phprt install rabbitmq@4.4）" >&2
        exit 1
    }
done

command -v "$PHP_BIN" >/dev/null 2>&1 || { echo "找不到 PHP_BIN: $PHP_BIN" >&2; exit 1; }
PHP_BIN="$(command -v "$PHP_BIN")"
"$PHP_BIN" -r 'exit(extension_loaded("amqp") ? 0 : 1);' >/dev/null 2>&1 || {
    echo "PHP 缺少 amqp 扩展: $PHP_BIN（用 PHP_BIN 指定已带该扩展的 PHP）" >&2
    exit 1
}

case "$WORK" in
    ""|"/"|"."|"..")
        echo "WORK 不能是空、/、. 或 ..: $WORK" >&2
        exit 1
        ;;
esac
mkdir -p "$(dirname "$WORK")"
WORK="$(cd "$(dirname "$WORK")" && pwd -P)/$(basename "$WORK")"
case "$WORK" in
    "$TREE"|"$TREE"/*)
        echo "WORK 必须位于安装树外: $WORK 在 $TREE 内" >&2
        exit 1
        ;;
esac

port_in_use() {
    (exec 3<>"/dev/tcp/127.0.0.1/$1") 2>/dev/null
}
for port in "$AMQP_PORT" "$DIST_PORT" "$EPMD_PORT"; do
    if port_in_use "$port"; then
        echo "127.0.0.1:$port 已被占用，换一个端口再测" >&2
        exit 1
    fi
done

rm -rf "$WORK"
mkdir -p \
    "$WORK/home" \
    "$WORK/etc/conf.d" \
    "$WORK/log" \
    "$WORK/mnesia" \
    "$WORK/plugins-expand"
printf '[].\n' > "$WORK/etc/enabled_plugins"
cat > "$WORK/etc/rabbitmq.conf" <<EOF
listeners.tcp.default = 127.0.0.1:$AMQP_PORT
distribution.listener.interface = 127.0.0.1
distribution.listener.port_range.min = $DIST_PORT
distribution.listener.port_range.max = $DIST_PORT
EOF

NODE="rabbit_persist_$$@localhost"
CTL="$TREE/sbin/rabbitmqctl"
unset ERL_LIBS ERL_FLAGS
export HOME="$WORK/home"
export LANG=C.UTF-8
export RABBITMQ_NODENAME="$NODE"
export RABBITMQ_CONF_ENV_FILE="$WORK/etc/rabbitmq-env.conf"
export RABBITMQ_CONFIG_FILE="$WORK/etc/rabbitmq.conf"
export RABBITMQ_CONFIG_FILES="$WORK/etc/conf.d"
export RABBITMQ_ADVANCED_CONFIG_FILE="$WORK/etc/advanced.config"
export RABBITMQ_ENABLED_PLUGINS_FILE="$WORK/etc/enabled_plugins"
export RABBITMQ_LOG_BASE="$WORK/log"
export RABBITMQ_MNESIA_BASE="$WORK/mnesia"
export RABBITMQ_MNESIA_DIR="$WORK/mnesia/$NODE"
export RABBITMQ_FEATURE_FLAGS_FILE="$WORK/mnesia/$NODE-feature_flags"
export RABBITMQ_PID_FILE="$WORK/rabbitmq.pid"
export RABBITMQ_PLUGINS_DIR="$TREE/plugins"
export RABBITMQ_PLUGINS_EXPAND_DIR="$WORK/plugins-expand"
export ERL_EPMD_PORT="$EPMD_PORT"
export ERL_EPMD_ADDRESS=127.0.0.1

manifest() {
    (
        cd "$TREE"
        find . -printf '%y %p %l\n' | LC_ALL=C sort
        find . -type f -print0 | LC_ALL=C sort -z | xargs -0 sha256sum
    )
}

BEFORE_MANIFEST="$(manifest)"
SERVER_PID=""
STARTED=0

stop_node() {
    local rc=0
    if [ "$STARTED" = 1 ]; then
        timeout 20 "$CTL" shutdown >"$WORK/shutdown.log" 2>&1 || true
        for _ in $(seq 1 50); do
            kill -0 "$SERVER_PID" 2>/dev/null || break
            sleep 0.2
        done
        if kill -0 "$SERVER_PID" 2>/dev/null; then
            local node_pid
            node_pid="$(cat "$WORK/rabbitmq.pid" 2>/dev/null || true)"
            if [ -n "$node_pid" ] && kill -0 "$node_pid" 2>/dev/null; then
                kill -TERM "$node_pid" 2>/dev/null || true
            fi
            kill -TERM "$SERVER_PID" 2>/dev/null || true
            sleep 1
            if kill -0 "$SERVER_PID" 2>/dev/null; then
                kill -KILL "$SERVER_PID" 2>/dev/null || true
                rc=1
            fi
        fi
        wait "$SERVER_PID" 2>/dev/null || true
        STARTED=0
    fi
    ERL_EPMD_PORT="$EPMD_PORT" epmd -kill >/dev/null 2>&1 || true
    for _ in $(seq 1 20); do
        port_in_use "$EPMD_PORT" || break
        sleep 0.1
    done
    if port_in_use "$EPMD_PORT"; then
        echo "自定义端口 $EPMD_PORT 的 epmd 未退出" >&2
        rc=1
    fi
    for _ in $(seq 1 50); do
        port_in_use "$AMQP_PORT" || break
        sleep 0.1
    done
    if port_in_use "$AMQP_PORT"; then
        echo "停止后 AMQP 端口 $AMQP_PORT 仍在监听" >&2
        rc=1
    fi
    return "$rc"
}

cleanup() {
    local status=$?
    set +e
    stop_node
    if [ "$status" -ne 0 ] && [ -d "$WORK" ]; then
        echo "--- server.log（最后 80 行）---" >&2
        tail -80 "$WORK/server.log" 2>/dev/null >&2
        if [ -f "$WORK/log/$NODE.log" ]; then
            echo "--- $WORK/log/$NODE.log（最后 80 行）---" >&2
            tail -80 "$WORK/log/$NODE.log" >&2
        fi
    fi
    rm -rf "$WORK"
    exit "$status"
}
trap cleanup EXIT

: > "$WORK/server.log"

start_node() {
    "$TREE/sbin/rabbitmq-server" >>"$WORK/server.log" 2>&1 &
    SERVER_PID=$!
    STARTED=1

    local ready=0 deadline
    deadline=$((SECONDS + 60))
    while [ "$SECONDS" -lt "$deadline" ]; do
        if timeout 5 "$CTL" status >"$WORK/status.log" 2>&1; then
            ready=1
            break
        fi
        if ! kill -0 "$SERVER_PID" 2>/dev/null; then
            echo "rabbitmq-server 提前退出；日志：" >&2
            tail -80 "$WORK/server.log" >&2
            exit 1
        fi
        sleep 0.5
    done
    if [ "$ready" != 1 ]; then
        echo "RabbitMQ 未在 60 秒内就绪；日志：" >&2
        tail -80 "$WORK/server.log" >&2
        exit 1
    fi
}

QUEUE="phprt_rmq_persist_${$}_${RANDOM}"
PAYLOAD="persist-hello-rabbitmq-php-${RANDOM}"

start_node
AMQP_ACTION=publish \
AMQP_HOST=127.0.0.1 \
AMQP_PORT="$AMQP_PORT" \
AMQP_QUEUE="$QUEUE" \
AMQP_PAYLOAD="$PAYLOAD" \
    "$PHP_BIN" "$HERE/amqp-persistence.php" >"$WORK/publish.out"
cat "$WORK/publish.out"
grep -qx "published=$PAYLOAD" "$WORK/publish.out"

stop_node

start_node
AMQP_ACTION=consume \
AMQP_HOST=127.0.0.1 \
AMQP_PORT="$AMQP_PORT" \
AMQP_QUEUE="$QUEUE" \
AMQP_PAYLOAD="$PAYLOAD" \
    "$PHP_BIN" "$HERE/amqp-persistence.php" >"$WORK/consume.out"
cat "$WORK/consume.out"
grep -qx "consumed=$PAYLOAD" "$WORK/consume.out"

stop_node

AFTER_MANIFEST="$(manifest)"
if [ "$BEFORE_MANIFEST" != "$AFTER_MANIFEST" ]; then
    echo "安装树在持久化测试前后发生变化（运行期文件必须在安装树外）" >&2
    exit 1
fi

echo "queue=$QUEUE payload=$PAYLOAD restart=ok"
echo "RABBITMQ_PERSISTENCE_TEST_OK"
