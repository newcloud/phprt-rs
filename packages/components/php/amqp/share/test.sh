#!/usr/bin/env bash
# PHP amqp 扩展连接 RabbitMQ 的端到端测试。
#
# 默认用 RabbitMQ 安装树启动一个临时单节点，再跑 PHP 收发脚本；也可以设置
# RABBITMQ_ADDR=host:port 连接已有 RabbitMQ，此时不启动/停止节点，也不需要 Erlang。
# 临时目录默认 /tmp/opencode/php-amqp-share-test，退出时停止节点并清理。
#
# 环境变量：
#   PHP_BIN         带 amqp 扩展的 PHP，默认 PATH 里的 php
#   RABBITMQ_ADDR   已有 RabbitMQ 地址 host:port；设置后不启动临时节点
#   RABBITMQ_TREE   RabbitMQ 安装树，默认 <repo>/.phprt/rabbitmq-4.4.2
#   WORK            临时目录，默认 /tmp/opencode/php-amqp-share-test
#   AMQP_PORT       临时 RabbitMQ AMQP 端口，默认 16829
#   DIST_PORT       临时 RabbitMQ Erlang 分布端口，默认 26829
#   EPMD_PORT       临时 epmd 端口，默认 14379
#   AMQP_USER       RabbitMQ 用户，默认 guest
#   AMQP_PASSWORD   RabbitMQ 密码，默认 guest
#   AMQP_VHOST      RabbitMQ vhost，默认 /
set -euo pipefail

HERE="$(cd "$(dirname "${BASH_SOURCE[0]}")" && pwd)"
REPO="$(cd "$HERE/../../../../.." && pwd)"
PHP_BIN="${PHP_BIN:-php}"
RABBITMQ_ADDR="${RABBITMQ_ADDR:-}"
RABBITMQ_TREE="${RABBITMQ_TREE:-$REPO/.phprt/rabbitmq-4.4.2}"
WORK="${WORK:-/tmp/opencode/php-amqp-share-test}"
AMQP_PORT="${AMQP_PORT:-16829}"
DIST_PORT="${DIST_PORT:-26829}"
EPMD_PORT="${EPMD_PORT:-14379}"
AMQP_USER="${AMQP_USER:-guest}"
AMQP_PASSWORD="${AMQP_PASSWORD:-guest}"
AMQP_VHOST="${AMQP_VHOST:-/}"

command -v "$PHP_BIN" >/dev/null 2>&1 || { echo "找不到 PHP_BIN: $PHP_BIN" >&2; exit 1; }
PHP_BIN="$(command -v "$PHP_BIN")"
"$PHP_BIN" -r 'exit(extension_loaded("amqp") ? 0 : 1);' || {
    echo "PHP 缺少 amqp 扩展: $PHP_BIN（用 PHP_BIN 指定已带该扩展的 PHP）" >&2
    exit 1
}

echo "php=$("$PHP_BIN" -r 'echo PHP_VERSION, " ", (PHP_ZTS ? "ZTS" : "NTS");')"
echo "amqp=$("$PHP_BIN" -r 'echo phpversion("amqp");')"

SERVER_PID=""
STARTED=0
WORK_CREATED=0
AMQP_HOST=127.0.0.1

port_in_use() {
    (exec 3<>"/dev/tcp/127.0.0.1/$1") 2>/dev/null
}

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
    if [ "$WORK_CREATED" = 1 ]; then
        ERL_EPMD_PORT="$EPMD_PORT" epmd -kill >/dev/null 2>&1 || true
        for _ in $(seq 1 20); do
            port_in_use "$EPMD_PORT" || break
            sleep 0.1
        done
        if port_in_use "$EPMD_PORT"; then
            echo "自定义端口 $EPMD_PORT 的 epmd 未退出" >&2
            rc=1
        fi
    fi
    return "$rc"
}

cleanup() {
    local status=$?
    set +e
    stop_node
    if [ "$status" -ne 0 ] && [ "$WORK_CREATED" = 1 ] && [ -d "$WORK" ]; then
        echo "--- server.log（最后 80 行）---" >&2
        tail -80 "$WORK/server.log" 2>/dev/null >&2
    fi
    if [ "$WORK_CREATED" = 1 ]; then
        rm -rf "$WORK"
    fi
    exit "$status"
}
trap cleanup EXIT

BEFORE_MANIFEST=""
if [ -n "$RABBITMQ_ADDR" ]; then
    case "$RABBITMQ_ADDR" in
        *:*)
            AMQP_HOST="${RABBITMQ_ADDR%:*}"
            AMQP_PORT="${RABBITMQ_ADDR##*:}"
            ;;
        *)
            echo "RABBITMQ_ADDR 需要 host:port 格式: $RABBITMQ_ADDR" >&2
            exit 1
            ;;
    esac
else
    command -v erl >/dev/null 2>&1 || {
        echo "缺少 erl（启动临时 RabbitMQ 需要 Erlang/OTP 27.0～29.x；也可设置 RABBITMQ_ADDR 连接已有节点）" >&2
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

    [ -d "$RABBITMQ_TREE" ] || {
        echo "缺少 RabbitMQ 安装树 $RABBITMQ_TREE（设置 RABBITMQ_TREE，或设置 RABBITMQ_ADDR 连接已有节点）" >&2
        exit 1
    }
    RABBITMQ_TREE="$(cd "$RABBITMQ_TREE" && pwd -P)"
    for f in sbin/rabbitmq-server sbin/rabbitmqctl; do
        [ -x "$RABBITMQ_TREE/$f" ] || {
            echo "缺少 $RABBITMQ_TREE/$f（设置 RABBITMQ_TREE 或先 phprt install rabbitmq@4.4）" >&2
            exit 1
        }
    done

    case "$WORK" in
        ""|"/"|"."|"..")
            echo "WORK 不能是空、/、. 或 ..: $WORK" >&2
            exit 1
            ;;
    esac
    mkdir -p "$(dirname "$WORK")"
    WORK="$(cd "$(dirname "$WORK")" && pwd -P)/$(basename "$WORK")"
    case "$WORK" in
        "$RABBITMQ_TREE"|"$RABBITMQ_TREE"/*)
            echo "WORK 必须位于 RabbitMQ 安装树外: $WORK 在 $RABBITMQ_TREE 内" >&2
            exit 1
            ;;
    esac
    for port in "$AMQP_PORT" "$DIST_PORT" "$EPMD_PORT"; do
        if port_in_use "$port"; then
            echo "127.0.0.1:$port 已被占用，换一个端口或设置 RABBITMQ_ADDR" >&2
            exit 1
        fi
    done

    WORK_CREATED=1
    rm -rf "$WORK"
    mkdir -p \
        "$WORK/home" \
        "$WORK/etc/conf.d" \
        "$WORK/log" \
        "$WORK/mnesia" \
        "$WORK/plugins-expand"
    printf '[].\n' > "$WORK/etc/enabled_plugins"
    cat >"$WORK/etc/rabbitmq.conf" <<EOF
listeners.tcp.default = 127.0.0.1:$AMQP_PORT
distribution.listener.interface = 127.0.0.1
distribution.listener.port_range.min = $DIST_PORT
distribution.listener.port_range.max = $DIST_PORT
EOF

    NODE="rabbit_php_amqp_$$@localhost"
    CTL="$RABBITMQ_TREE/sbin/rabbitmqctl"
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
    export RABBITMQ_PID_FILE="$WORK/rabbitmq.pid"
    export RABBITMQ_PLUGINS_DIR="$RABBITMQ_TREE/plugins"
    export RABBITMQ_PLUGINS_EXPAND_DIR="$WORK/plugins-expand"
    export ERL_EPMD_PORT="$EPMD_PORT"
    export ERL_EPMD_ADDRESS=127.0.0.1

    manifest() {
        (
            cd "$RABBITMQ_TREE"
            find . -printf '%y %p %l\n' | LC_ALL=C sort
            find . -type f -print0 | LC_ALL=C sort -z | xargs -0 sha256sum
        )
    }
    BEFORE_MANIFEST="$(manifest)"

    "$RABBITMQ_TREE/sbin/rabbitmq-server" >"$WORK/server.log" 2>&1 &
    SERVER_PID=$!
    STARTED=1

    READY=0
    DEADLINE=$((SECONDS + 60))
    while [ "$SECONDS" -lt "$DEADLINE" ]; do
        if timeout 5 "$CTL" status >"$WORK/status.log" 2>&1; then
            READY=1
            break
        fi
        if ! kill -0 "$SERVER_PID" 2>/dev/null; then
            echo "rabbitmq-server 提前退出；日志：" >&2
            tail -80 "$WORK/server.log" >&2
            exit 1
        fi
        sleep 0.5
    done
    if [ "$READY" != 1 ]; then
        echo "RabbitMQ 未在 60 秒内就绪；日志：" >&2
        tail -80 "$WORK/server.log" >&2
        exit 1
    fi
fi

AMQP_HOST="$AMQP_HOST" \
AMQP_PORT="$AMQP_PORT" \
AMQP_USER="$AMQP_USER" \
AMQP_PASSWORD="$AMQP_PASSWORD" \
AMQP_VHOST="$AMQP_VHOST" \
    "$PHP_BIN" "$HERE/php-amqp-smoke.php"

if [ "$WORK_CREATED" = 1 ]; then
    stop_node
    AFTER_MANIFEST="$(manifest)"
    if [ "$BEFORE_MANIFEST" != "$AFTER_MANIFEST" ]; then
        echo "RabbitMQ 安装树在测试前后发生变化（运行期文件必须在安装树外）" >&2
        exit 1
    fi
fi

echo "PHP_AMQP_SHARE_TEST_OK"
