#!/usr/bin/env bash
# Kafka 4.4.0 官方二进制包安装与 KRaft 运行烟测（运行阶段使用宿主 Java）。
set -euo pipefail

ROOT=${1:-/home/z/testphp/phprtv3}
P=${PHPRT:-/home/z/.cargo/target/debug/phprt}
RUN=/tmp/opencode/kafka-smoke

cd "$ROOT"
mkdir -p /tmp/opencode

"$P" install kafka@4.4 --log-batch kafka >/tmp/opencode/install-kafka.log 2>&1

T="$ROOT/.phprt/kafka-4.4.0"
for f in \
    bin/kafka-server-start.sh \
    bin/kafka-storage.sh \
    config/server.properties \
    libs/kafka_2.13-4.4.0.jar \
    LICENSE \
    NOTICE
do
    test -e "$T/$f"
done
test -x "$T/bin/kafka-storage.sh"
test -x "$T/bin/kafka-server-start.sh"

# plan 只走安装流程：没有 java / 构建工具声明，脚本只复制发行包。
PLAN=$("$P" plan kafka@4.4)
printf '%s\n' "$PLAN" | grep -q 'configure  kafka-install'
if printf '%s\n' "$PLAN" | grep -qiE '(^|[^a-z])(java|javac|mvn|gradle|scala)([^a-z]|$)'; then
    echo "plan 不应声明 Java/构建工具" >&2
    exit 1
fi

# 安装树里的官方配置在烟测前后不能被修改。
before_cfg=$(sha256sum "$T/config/server.properties")

"$T/bin/kafka-topics.sh" --version 2>/dev/null | grep -q '4.4.0'

rm -rf "$RUN"
mkdir -p "$RUN/data"
cp "$T/config/server.properties" "$RUN/server.properties"
sed -i \
    -e "s|^log.dirs=.*|log.dirs=$RUN/data|" \
    -e 's|9092|19092|g' \
    -e 's|9093|19093|g' \
    "$RUN/server.properties"

CID=$("$T/bin/kafka-storage.sh" random-uuid)
test -n "$CID"
"$T/bin/kafka-storage.sh" format --standalone -t "$CID" -c "$RUN/server.properties" >"$RUN/format.log" 2>&1

"$T/bin/kafka-server-start.sh" "$RUN/server.properties" >"$RUN/server.log" 2>&1 &
pid=$!
cleanup() {
    kill "$pid" 2>/dev/null || true
    wait "$pid" 2>/dev/null || true
}
trap cleanup EXIT

ready=0
for _ in $(seq 1 60); do
    if "$T/bin/kafka-topics.sh" --bootstrap-server 127.0.0.1:19092 --list >/dev/null 2>&1; then
        ready=1
        break
    fi
    if ! kill -0 "$pid" 2>/dev/null; then
        echo "kafka broker 提前退出" >&2
        tail -60 "$RUN/server.log" >&2
        exit 1
    fi
    sleep 1
done
if [ "$ready" != 1 ]; then
    echo "kafka broker 未就绪" >&2
    tail -60 "$RUN/server.log" >&2
    exit 1
fi

"$T/bin/kafka-topics.sh" --bootstrap-server 127.0.0.1:19092 \
    --create --topic smoke-topic --partitions 1 --replication-factor 1 >"$RUN/create.log" 2>&1
"$T/bin/kafka-topics.sh" --bootstrap-server 127.0.0.1:19092 \
    --describe --topic smoke-topic >"$RUN/describe.log" 2>&1
grep -q 'smoke-topic' "$RUN/describe.log"

printf 'hello-kafka\n' | "$T/bin/kafka-console-producer.sh" \
    --bootstrap-server 127.0.0.1:19092 --topic smoke-topic >"$RUN/producer.log" 2>&1
OUT=$(timeout 30 "$T/bin/kafka-console-consumer.sh" \
    --bootstrap-server 127.0.0.1:19092 --topic smoke-topic \
    --from-beginning --max-messages 1 2>"$RUN/consumer.err")
test "$OUT" = "hello-kafka"

cleanup
trap - EXIT

after_cfg=$(sha256sum "$T/config/server.properties")
test "$before_cfg" = "$after_cfg"

echo "kafka 4.4.0 OK"
