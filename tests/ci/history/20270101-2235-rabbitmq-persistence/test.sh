#!/usr/bin/env bash
# RabbitMQ 持久化 share 与 systemd 模板验收记录。
#
# 前置：容器 phprt-rmq-persist（Fedora 43 + Erlang 29.2.1）正在运行，已只读挂载本仓库
# 到 /repo、PHP 8.5.14 + amqp 2.3.0 树到 /php。
set -euo pipefail

ROOT=${1:-/home/z/testphp/phprtv3}
CONTAINER=${RABBITMQ_TEST_CONTAINER:-phprt-rmq-persist}
TREE="$ROOT/.phprt/rabbitmq-4.4.2"

cd "$ROOT"

OUT=$(podman exec "$CONTAINER" env PHP_BIN=/php/bin/php \
    bash /repo/packages/product/rabbitmq/share/persistence-test.sh)
printf '%s\n' "$OUT"
printf '%s\n' "$OUT" | grep -q 'RABBITMQ_PERSISTENCE_TEST_OK'

# 容器内不应残留非僵尸节点进程或待测端口监听。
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
done | grep -qiE ":(4221|6931|3835)$" && exit 1
test ! -e /tmp/opencode/rabbitmq-persistence-test
'

# 渲染 systemd 模板并做静态校验（宿主无 Erlang，不实际启动服务）。
WORK=/tmp/opencode/rabbitmq-systemd-verify
rm -rf "$WORK"
mkdir -p "$WORK/home" "$WORK/conf/conf.d" "$WORK/log" "$WORK/data"
sed -e "s|@TREE@|$TREE|g" -e "s|@ENV_FILE@|$WORK/rabbitmq.env|g" \
    packages/product/rabbitmq/share/rabbitmq.service.example > "$WORK/rabbitmq.service"
sed -e "s|@TREE@|$TREE|g" \
    -e "s|@HOME_DIR@|$WORK/home|g" \
    -e "s|@CONF_DIR@|$WORK/conf|g" \
    -e "s|@LOG_DIR@|$WORK/log|g" \
    -e "s|@DATA_DIR@|$WORK/data|g" \
    -e "s|@NODE_NAME@|rabbit@localhost|g" \
    -e "s|@EPMD_PORT@|14369|g" \
    packages/product/rabbitmq/share/rabbitmq.env.example > "$WORK/rabbitmq.env"
chmod 600 "$WORK/rabbitmq.env"
systemd-analyze verify "$WORK/rabbitmq.service"
rm -rf "$WORK"

echo "rabbitmq persistence/systemd share OK"
