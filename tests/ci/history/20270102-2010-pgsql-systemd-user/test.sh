#!/usr/bin/env bash
# systemd --user 启动测试（pgsql@18 / pgsql@19；需要先启用 systemd feature 安装）。
# pgsql@19 用 TREE=.phprt/pgsql-19.0 PORT=55459 RUN=/tmp/opencode/pgsql-systemd-user-19 \
#   UNIT=pgsql-systemd-user-test-19 运行。
set -euo pipefail

ROOT=${1:-/home/z/testphp/phprtv3}
TREE=${TREE:-$ROOT/.phprt/pgsql-18.7}
PORT=${PORT:-55458}
RUN=${RUN:-/tmp/opencode/pgsql-systemd-user}
UNIT=${UNIT:-pgsql-systemd-user-test}

TREE="$TREE" PORT="$PORT" RUN="$RUN" UNIT="$UNIT" \
    bash "$ROOT/packages/product/pgsql/share/systemd-user-test.sh" "$ROOT"
