#!/usr/bin/env bash
# PIE Supported 第一批：内置 XML 四件套 + zstd / brotli。
# 统一矩阵脚本自动按各系列 recipe/compat 推导支持范围：
#   - 默认跑 7.4～8.6 的 plan + 实际安装（内置 static、外部 shared）；
#   - 7.4 单独再跑一次内置 XML 的 shared，验证 standalone 构建。
set -euo pipefail
cd "$(dirname "${BASH_SOURCE[0]}")/../../../.."

COMPONENTS=(simplexml xml xmlreader xmlwriter zstd brotli)
SERIES="${SERIES:-7.4 8.0 8.1 8.2 8.3 8.4 8.5 8.6}"

tests/ci/php-ext-matrix.sh --series "$SERIES" "${COMPONENTS[@]}"

# 内置 XML 的 shared 路径（8.6 static fold 已由上面覆盖）。
if [[ " $SERIES " == *" 7.4 "* ]]; then
  MODE=shared tests/ci/php-ext-matrix.sh --series 7.4 \
    simplexml xml xmlreader xmlwriter
fi
