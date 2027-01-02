#!/usr/bin/env bash
# LLVM JIT 烟测（pgsql@18 / pgsql@19；需要先启用 llvm feature 安装）。
# pgsql@19 用 TREE=.phprt/pgsql-19.0 PORT=55448 RUN=/tmp/opencode/pgsql-llvm-jit-19 运行。
set -euo pipefail

ROOT=${1:-/home/z/testphp/phprtv3}
TREE=${TREE:-$ROOT/.phprt/pgsql-18.7}
PORT=${PORT:-55447}
RUN=${RUN:-/tmp/opencode/pgsql-llvm-jit}

TREE="$TREE" PORT="$PORT" RUN="$RUN" \
    bash "$ROOT/packages/product/pgsql/share/llvm-jit-test.sh" "$ROOT"
