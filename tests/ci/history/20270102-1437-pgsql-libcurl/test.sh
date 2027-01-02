#!/usr/bin/env bash
# libcurl / libpq OAuth 模块烟测（pgsql@18 / pgsql@19；需要先启用 libcurl feature 安装）。
# pgsql@19 用 TREE=.phprt/pgsql-19.0 PORT=55452 RUN=/tmp/opencode/pgsql-libcurl-19 运行。
set -euo pipefail

ROOT=${1:-/home/z/testphp/phprtv3}
TREE=${TREE:-$ROOT/.phprt/pgsql-18.7}
PORT=${PORT:-55451}
RUN=${RUN:-/tmp/opencode/pgsql-libcurl}

TREE="$TREE" PORT="$PORT" RUN="$RUN" \
    bash "$ROOT/packages/product/pgsql/share/libcurl-oauth-test.sh" "$ROOT"
