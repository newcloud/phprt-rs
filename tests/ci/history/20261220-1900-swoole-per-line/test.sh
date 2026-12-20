#!/usr/bin/env bash
# Swoole 按版本线分 Recipe：单个 swoole 包，bundle 默认线不变。
set -euo pipefail
cd "$(dirname "${BASH_SOURCE[0]}")/../../../.."

MATRIX='7.4:swoole;8.0:swoole;8.1:swoole;8.2:swoole;8.3:swoole;8.4:swoole;8.5:swoole'
SERIES='7.4 8.0 8.1 8.2 8.3 8.4 8.5'

# plan：覆盖 7.4～8.5 每条默认版本线，不下载、不编译。
tests/ci/php-ext-matrix.sh --plan-only --series "$SERIES" --matrix "$MATRIX"

# 非变体 php@<系列> bundle：默认 shared 与 STATIC=1 静态折叠两条路径。
tests/ci/php-ext-matrix.sh --series "$SERIES" --matrix "$MATRIX"
STATIC=1 tests/ci/php-ext-matrix.sh --series "$SERIES" --matrix "$MATRIX"

# 单版本集成：8.5 显式选择另一条线 6.3，加载 swoole-6.3.star。
tests/ci/php-ext-matrix.sh --plan-only --series 8.5 --matrix '8.5:swoole'
