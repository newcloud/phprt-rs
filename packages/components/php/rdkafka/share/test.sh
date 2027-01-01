#!/usr/bin/env bash
# PHP rdkafka 扩展连接 Kafka 的端到端测试。
#
# 默认用安装树里的 Kafka 启动一个临时单节点 KRaft broker，再跑 PHP 收发脚本；
# 也可以设置 KAFKA_BOOTSTRAP 连接已有 broker。临时工作目录默认
# /tmp/opencode/rdkafka-share-test，退出时停止 broker 并清理。
#
# 环境变量：
#   PHP_BIN           带 rdkafka 扩展的 PHP，默认 PATH 里的 php
#   KAFKA_BOOTSTRAP   已有 broker 地址；设置后不启动临时 broker
#   KAFKA_TOPIC       测试 topic，默认 php-smoke
#   KAFKA_TREE        Kafka 安装树，默认 <repo>/.phprt/kafka-4.4.0
#   WORK              临时目录，默认 /tmp/opencode/rdkafka-share-test
#   BROKER_PORT       临时 broker 的 PLAINTEXT 端口，默认 19192
#   CONTROLLER_PORT   临时 broker 的 controller 端口，默认 19193
set -euo pipefail

HERE="$(cd "$(dirname "${BASH_SOURCE[0]}")" && pwd)"
REPO="$(cd "$HERE/../../../../.." && pwd)"
PHP_BIN="${PHP_BIN:-php}"
KAFKA_BOOTSTRAP="${KAFKA_BOOTSTRAP:-}"
KAFKA_TOPIC="${KAFKA_TOPIC:-php-smoke}"
KAFKA_TREE="${KAFKA_TREE:-$REPO/.phprt/kafka-4.4.0}"
WORK="${WORK:-/tmp/opencode/rdkafka-share-test}"
BROKER_PORT="${BROKER_PORT:-19192}"
CONTROLLER_PORT="${CONTROLLER_PORT:-19193}"

command -v "$PHP_BIN" >/dev/null 2>&1 || { echo "找不到 PHP_BIN: $PHP_BIN" >&2; exit 1; }
PHP_BIN="$(command -v "$PHP_BIN")"
"$PHP_BIN" -r 'exit(extension_loaded("rdkafka") ? 0 : 1);' || {
    echo "PHP 缺少 rdkafka 扩展: $PHP_BIN（用 PHP_BIN 指定已带该扩展的 PHP）" >&2
    exit 1
}

echo "php=$("$PHP_BIN" -r 'echo PHP_VERSION, " ", (PHP_ZTS ? "ZTS" : "NTS");')"
echo "rdkafka=$("$PHP_BIN" -r 'echo phpversion("rdkafka");')"

BROKER_PID=""
cleanup() {
    if [ -n "$BROKER_PID" ] && kill -0 "$BROKER_PID" 2>/dev/null; then
        kill "$BROKER_PID" 2>/dev/null || true
        wait "$BROKER_PID" 2>/dev/null || true
    fi
    if [ -n "${WORK_CREATED:-}" ]; then
        rm -rf "$WORK"
    fi
}
trap cleanup EXIT

if [ -z "$KAFKA_BOOTSTRAP" ]; then
    command -v java >/dev/null 2>&1 || { echo "缺少 java（启动临时 Kafka 需要 Java 17+）" >&2; exit 1; }
    [ -x "$KAFKA_TREE/bin/kafka-server-start.sh" ] || {
        echo "缺少 $KAFKA_TREE/bin/kafka-server-start.sh（设置 KAFKA_TREE，或用 KAFKA_BOOTSTRAP 连接已有 Kafka）" >&2
        exit 1
    }

    WORK_CREATED=1
    if [ -e "$WORK" ]; then
        rm -rf "$WORK"
    fi
    mkdir -p "$WORK/data"
    cp "$KAFKA_TREE/config/server.properties" "$WORK/server.properties"
    sed -i \
        -e "s|^log.dirs=.*|log.dirs=$WORK/data|" \
        -e "s|9092|$BROKER_PORT|g" \
        -e "s|9093|$CONTROLLER_PORT|g" \
        "$WORK/server.properties"

    CID="$("$KAFKA_TREE/bin/kafka-storage.sh" random-uuid)"
    "$KAFKA_TREE/bin/kafka-storage.sh" format --standalone -t "$CID" \
        -c "$WORK/server.properties" >"$WORK/format.log" 2>&1

    "$KAFKA_TREE/bin/kafka-server-start.sh" "$WORK/server.properties" >"$WORK/server.log" 2>&1 &
    BROKER_PID=$!

    READY=0
    for _ in $(seq 1 60); do
        if "$KAFKA_TREE/bin/kafka-topics.sh" --bootstrap-server "127.0.0.1:$BROKER_PORT" --list >/dev/null 2>&1; then
            READY=1
            break
        fi
        if ! kill -0 "$BROKER_PID" 2>/dev/null; then
            echo "临时 Kafka broker 提前退出；日志：" >&2
            tail -60 "$WORK/server.log" >&2
            exit 1
        fi
        sleep 1
    done
    if [ "$READY" != 1 ]; then
        echo "临时 Kafka broker 未在 60 秒内就绪；日志：" >&2
        tail -80 "$WORK/server.log" >&2
        exit 1
    fi

    "$KAFKA_TREE/bin/kafka-topics.sh" --bootstrap-server "127.0.0.1:$BROKER_PORT" \
        --create --topic "$KAFKA_TOPIC" --partitions 1 --replication-factor 1 \
        >"$WORK/create.log" 2>&1
    KAFKA_BOOTSTRAP="127.0.0.1:$BROKER_PORT"
fi

KAFKA_BOOTSTRAP="$KAFKA_BOOTSTRAP" KAFKA_TOPIC="$KAFKA_TOPIC" \
    "$PHP_BIN" "$HERE/php-kafka-smoke.php"

echo "RDKAFKA_SHARE_TEST_OK"
