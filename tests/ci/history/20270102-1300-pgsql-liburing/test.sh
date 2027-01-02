#!/usr/bin/env bash
# liburing / io_uring 烟测（pgsql@18 / pgsql@19；需要先启用 liburing feature 安装）。
# pgsql@19 用 TREE=.phprt/pgsql-19.0 PORT=55450 RUN=/tmp/opencode/pgsql-io-uring-19 运行。
set -euo pipefail

ROOT=${1:-/home/z/testphp/phprtv3}
TREE=${TREE:-$ROOT/.phprt/pgsql-18.7}
PORT=${PORT:-55449}
RUN=${RUN:-/tmp/opencode/pgsql-io-uring}

TREE="$TREE" PORT="$PORT" RUN="$RUN" \
    bash "$ROOT/packages/product/pgsql/share/io-uring-test.sh" "$ROOT"
