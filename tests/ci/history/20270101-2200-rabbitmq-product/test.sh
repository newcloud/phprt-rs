#!/usr/bin/env bash
# RabbitMQ 4.4.2 官方二进制包安装与 share 烟测（运行阶段 Erlang 由容器提供）。
#
# 运行 share 前需要有一个可执行 erl/epmd 的容器（本次为 Fedora 43 + Erlang 29.2.1），
# 挂载：
#   - 本仓库到 /repo（只读，含 .phprt/rabbitmq-4.4.2）
#   - 带 amqp 扩展的 PHP 树到 /php（只读）
# 例如：podman exec phprt-rmq-share env PHP_BIN=/php/bin/php \
#   bash /repo/packages/product/rabbitmq/share/start-test.sh
set -euo pipefail

ROOT=${1:-/home/z/testphp/phprtv3}
P=${PHPRT:-/home/z/.cargo/target/debug/phprt}
CONTAINER=${RABBITMQ_TEST_CONTAINER:-phprt-rmq-share}
CACHE=/home/z/testphp/downloads/rabbitmq

cd "$ROOT"

if [ ! -f "$CACHE/rabbitmq-server-generic-unix-4.4.2.tar.xz" ]; then
    mkdir -p "$CACHE"
    cp /tmp/opencode/rabbitmq-dl/rabbitmq-server-generic-unix-4.4.2.tar.xz "$CACHE/"
fi

"$P" install rabbitmq@4.4 --offline --log-batch rabbitmq >/tmp/opencode/install-rabbitmq.log 2>&1

T="$ROOT/.phprt/rabbitmq-4.4.2"
for f in \
    sbin/rabbitmq-server \
    sbin/rabbitmqctl \
    sbin/rabbitmq-plugins \
    plugins/rabbit_common-4.4.2/ebin/rabbit_common.app \
    LICENSE \
    INSTALL
do
    test -e "$T/$f"
done
test -x "$T/sbin/rabbitmq-server"
test -x "$T/sbin/rabbitmqctl"
test -x "$T/sbin/rabbitmq-plugins"

PLAN=$("$P" plan rabbitmq@4.4)
printf '%s\n' "$PLAN" | grep -q 'rabbitmq-install'
if printf '%s\n' "$PLAN" | grep -qiE '(^|[^a-z])(erl|erlc|escript)([^a-z]|$)'; then
    echo "plan 不应声明 Erlang" >&2
    exit 1
fi

SHOW=$("$P" show rabbitmq@4.4)
printf '%s\n' "$SHOW" | grep -q 'rabbitmq 4.4.2'

CAT=$("$P" catalog update --dry-run rabbitmq)
printf '%s\n' "$CAT" | grep -q '无更新 4.4.2'

python3 scripts/check-bundles.py
cargo test -p phprt-upstream --quiet

trap 'podman rm -f "$CONTAINER" >/dev/null 2>&1 || true; podman rmi -f phprt-rmq-erlang:test >/dev/null 2>&1 || true' EXIT

OUT=$(podman exec "$CONTAINER" env PHP_BIN=/php/bin/php \
    bash /repo/packages/product/rabbitmq/share/start-test.sh)
printf '%s\n' "$OUT"
printf '%s\n' "$OUT" | grep -q 'RABBITMQ_SHARE_TEST_OK'

# 容器内不应残留测试节点进程或自定义端口监听。
podman exec "$CONTAINER" bash -c '
for p in /proc/[0-9]*; do
  comm=$(cat "$p/comm" 2>/dev/null || true)
  state=$(awk "{print \$3}" "$p/stat" 2>/dev/null || true)
  case "$comm" in
    beam.smp|rabbitmq-server|epmd) [ "$state" = Z ] || exit 1;;
  esac
done
for f in /proc/net/tcp /proc/net/tcp6; do
  awk "NR>1 && \$4==\"0A\" {print \$2}" "$f"
done | grep -qiE ":(4159|415A|6869|3821)$" && exit 1
test ! -e /tmp/opencode/rabbitmq-share-test
'

echo "rabbitmq 4.4.2 OK"
