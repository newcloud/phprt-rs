#!/usr/bin/env bash
# static-php-cli 参考 C1：7 个无新增依赖的外部扩展。
# 矩阵脚本自动按组件 recipe / compat 推导各系列支持范围：
#   - inotify/dio/ev/excimer/xhprof：7.4～8.6；
#   - deepclone：8.2～8.6；
#   - spx：7.4～8.5（上游明确不支持 8.6）。
set -euo pipefail
cd "$(dirname "${BASH_SOURCE[0]}")/../../../.."

COMPONENTS=(inotify dio ev excimer deepclone spx xhprof)
SERIES="${SERIES:-7.4 8.0 8.1 8.2 8.3 8.4 8.5 8.6}"

# 默认路径：依赖 shared，外部扩展 shared。
tests/ci/php-ext-matrix.sh --series "$SERIES" "${COMPONENTS[@]}"

# 非变体 php bundle 的静态路径：产品默认组件与内置组件 fold，依赖库用 static 变体。
STATIC=1 tests/ci/php-ext-matrix.sh --series "$SERIES" "${COMPONENTS[@]}"
