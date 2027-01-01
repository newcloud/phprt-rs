#!/usr/bin/env bash
# PHP amqp 组件 share 端到端测试记录。
#
# 前置：已用 Erlang 装好测试镜像对应的容器 phprt-amqp-share（Fedora 43 + Erlang 29.2.1），
# 并把本仓库挂到 /repo（只读）、临时 phprt 项目根挂到
# /tmp/opencode/php-amqp-test-root（只读）。临时 PHP 树由下面第一个 phprt install 生成。
set -euo pipefail

ROOT=${1:-/home/z/testphp/phprtv3}
P=${PHPRT:-/home/z/.cargo/target/debug/phprt}
TMPROOT=/tmp/opencode/php-amqp-test-root
BUILDDIR=/tmp/opencode/php-amqp-build
CONTAINER=${RABBITMQ_TEST_CONTAINER:-phprt-amqp-share}
PHP_BIN_IN_CONTAINER=/tmp/opencode/php-amqp-test-root/myphp-8.5

if [ ! -f "$TMPROOT/phprt.toml" ]; then
    mkdir -p "$TMPROOT"
    cat >"$TMPROOT/phprt.toml" <<EOF
resources = "$ROOT"
download_dir = "/home/z/testphp/downloads"
dependency_layout = "product-local"
enable_github_proxy_download = "disable"
EOF
fi

cd "$ROOT"

if [ ! -x "$TMPROOT/myphp-8.5" ]; then
    "$P" install php@8.5 --component amqp \
        --root "$TMPROOT" \
        --resources "$ROOT" \
        --download-dir /home/z/testphp/downloads \
        --build-dir "$BUILDDIR" \
        --opt-dir "$ROOT/.phprt/opt" \
        --offline --no-refresh --log-batch php-amqp >/tmp/opencode/php-amqp-install.log 2>&1
fi

PHP="$TMPROOT/myphp-8.5"
"$PHP" -v | grep -q 'PHP 8.5.14'
"$PHP" -m | grep -qx amqp
"$PHP" --ri amqp | grep -q 'Version => 2.3.0'
"$PHP" --ri amqp | grep -q 'librabbitmq version => 0.18.2'
find "$TMPROOT/.phprt/php-8.5.14" -name amqp.so -exec ldd {} \; \
    | grep -q 'librabbitmq.so.4 => .*/phprt/librabbitmq.so.4'

OUT=$(podman exec "$CONTAINER" env PATH=/usr/bin:/bin PHP_BIN="$PHP_BIN_IN_CONTAINER" \
    bash /repo/packages/components/php/amqp/share/test.sh)
printf '%s\n' "$OUT"
printf '%s\n' "$OUT" | grep -q 'PHP_AMQP_SHARE_TEST_OK'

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
done | grep -qiE ":(41BD|68CD|382B)$" && exit 1
test ! -e /tmp/opencode/php-amqp-share-test
'

echo "php amqp share OK"
