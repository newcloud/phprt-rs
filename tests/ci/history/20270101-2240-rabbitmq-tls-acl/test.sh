#!/usr/bin/env bash
# RabbitMQ TLS / 账号 / VHost 权限 share 测试记录。
#
# 前置：容器 phprt-rmq-tls（Fedora 43 + Erlang 29.2.1 + OpenSSL）正在运行，已只读挂载
# 本仓库到 /repo、PHP 8.5.14 + amqp 2.3.0 树到 /php。
set -euo pipefail

ROOT=${1:-/home/z/testphp/phprtv3}
CONTAINER=${RABBITMQ_TEST_CONTAINER:-phprt-rmq-tls}

cd "$ROOT"

OUT=$(podman exec "$CONTAINER" env PHP_BIN=/php/bin/php TLS_BIND=0.0.0.0 \
    bash /repo/packages/product/rabbitmq/share/tls-acl-test.sh)
printf '%s\n' "$OUT"
printf '%s\n' "$OUT" | grep -q 'RABBITMQ_TLS_ACL_TEST_OK'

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
done | grep -qiE ":(422B|693B|383F)$" && exit 1
test ! -e /tmp/opencode/rabbitmq-tls-acl-test
'

echo "rabbitmq tls/acl share OK"
