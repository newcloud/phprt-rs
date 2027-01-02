#!/usr/bin/env bash
# PL/Perl 烟测（pgsql@18 / pgsql@19；需要先启用 plperl feature 安装）。
# pgsql@19 用 TREE=.phprt/pgsql-19.0 PORT=55462 RUN=/tmp/opencode/pgsql-plperl-19 运行。
set -euo pipefail

ROOT=${1:-/home/z/testphp/phprtv3}
TREE=${TREE:-$ROOT/.phprt/pgsql-18.7}
PORT=${PORT:-55461}
RUN=${RUN:-/tmp/opencode/pgsql-plperl}

TREE="$TREE" PORT="$PORT" RUN="$RUN" \
    bash "$ROOT/packages/product/pgsql/share/plperl-test.sh" "$ROOT"
