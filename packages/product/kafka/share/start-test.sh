#!/usr/bin/env bash
# Kafka 4.4 单节点 KRaft 启动与收发测试。
#
# 只在临时目录工作，不修改安装树里的 config/；需要 PATH 里有 java
# （Kafka 运行时要求 Java 17+）。
# 环境变量：
#   KAFKA_TREE        安装树，默认 <repo>/.phprt/kafka-4.4.0
#   WORK              临时目录，默认 /tmp/opencode/kafka-share-test
#   BROKER_PORT       PLAINTEXT 端口，默认 19092
#   CONTROLLER_PORT   controller 端口，默认 19093
#   TOPIC             测试 topic，默认 kafka-share-smoke
set -euo pipefail

HERE="$(cd "$(dirname "${BASH_SOURCE[0]}")" && pwd)"
REPO="$(cd "$HERE/../../../.." && pwd)"
TREE="${KAFKA_TREE:-$REPO/.phprt/kafka-4.4.0}"
WORK="${WORK:-/tmp/opencode/kafka-share-test}"
BROKER_PORT="${BROKER_PORT:-19092}"
CONTROLLER_PORT="${CONTROLLER_PORT:-19093}"
TOPIC="${TOPIC:-kafka-share-smoke}"

command -v java >/dev/null 2>&1 || { echo "缺少 java（Kafka 运行需要 Java 17+）" >&2; exit 1; }
[ -x "$TREE/bin/kafka-server-start.sh" ] || {
    echo "缺少 $TREE/bin/kafka-server-start.sh（设置 KAFKA_TREE 或先 phprt install kafka@4.4）" >&2
    exit 1
}

if [ -e "$WORK" ]; then
    rm -rf "$WORK"
fi
mkdir -p "$WORK/data"

sed -e "s|@WORK@|$WORK|g" \
    -e "s|@BROKER_PORT@|$BROKER_PORT|g" \
    -e "s|@CONTROLLER_PORT@|$CONTROLLER_PORT|g" \
    "$HERE/server.single-node.properties.example" > "$WORK/server.properties"

cleanup() {
    if [ -n "${BROKER_PID:-}" ] && kill -0 "$BROKER_PID" 2>/dev/null; then
        kill "$BROKER_PID" 2>/dev/null || true
        wait "$BROKER_PID" 2>/dev/null || true
    fi
    rm -rf "$WORK"
}
trap cleanup EXIT

CID="$("$TREE/bin/kafka-storage.sh" random-uuid)"
"$TREE/bin/kafka-storage.sh" format --standalone -t "$CID" \
    -c "$WORK/server.properties" >"$WORK/format.log" 2>&1

"$TREE/bin/kafka-server-start.sh" "$WORK/server.properties" >"$WORK/server.log" 2>&1 &
BROKER_PID=$!

READY=0
for _ in $(seq 1 60); do
    if "$TREE/bin/kafka-topics.sh" --bootstrap-server "127.0.0.1:$BROKER_PORT" --list >/dev/null 2>&1; then
        READY=1
        break
    fi
    if ! kill -0 "$BROKER_PID" 2>/dev/null; then
        echo "broker 提前退出；日志：" >&2
        tail -60 "$WORK/server.log" >&2
        exit 1
    fi
    sleep 1
done
if [ "$READY" != 1 ]; then
    echo "broker 未在 60 秒内就绪；日志：" >&2
    tail -80 "$WORK/server.log" >&2
    exit 1
fi

"$TREE/bin/kafka-topics.sh" --bootstrap-server "127.0.0.1:$BROKER_PORT" \
    --create --topic "$TOPIC" --partitions 1 --replication-factor 1 \
    >"$WORK/create.log" 2>&1
printf 'hello-kafka\n' | "$TREE/bin/kafka-console-producer.sh" \
    --bootstrap-server "127.0.0.1:$BROKER_PORT" --topic "$TOPIC" \
    >"$WORK/producer.log" 2>&1
OUT="$(timeout 30 "$TREE/bin/kafka-console-consumer.sh" \
    --bootstrap-server "127.0.0.1:$BROKER_PORT" --topic "$TOPIC" \
    --from-beginning --max-messages 1 2>"$WORK/consumer.err")"
if [ "$OUT" != "hello-kafka" ]; then
    echo "消费内容不符：期望 hello-kafka，实际 $OUT" >&2
    exit 1
fi

echo "kafka=$("$TREE/bin/kafka-topics.sh" --version 2>/dev/null || true)"
echo "cluster_id=$CID"
echo "topic=$TOPIC consumed=$OUT"
echo "KAFKA_SHARE_TEST_OK"
