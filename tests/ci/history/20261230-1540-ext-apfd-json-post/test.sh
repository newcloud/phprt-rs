#!/usr/bin/env bash
# PECL apfd 1.0.3 + json_post 1.1.0：PHP 7.4～8.6 最小安装矩阵（shared / --static）。
# 两个组件一起安装，验证各自测试及联合 PUT/PATCH JSON 测试。
# 使用 php-ext-matrix.sh；tests/php-ext/apfd.php 与 tests/php-ext/json_post.php 会被入口自动执行。
set -euo pipefail

REPO="$(cd "$(dirname "${BASH_SOURCE[0]}")/../../../.." && pwd)"
cd "$REPO"

export PHPRT="${PHPRT:-/home/z/.cargo/target/debug/phprt}"
export DOWNLOAD_DIR="${DOWNLOAD_DIR:-/home/z/testphp/downloads}"
export BUILD_DIR="${BUILD_DIR:-/home/z/testphp/apfd-build-test}"
export OFFLINE="${OFFLINE:-1}"
export ISOLATE="${ISOLATE:-1}"
export JOBS="${JOBS:-3}"
export PARALLEL="${PARALLEL:-6}"
SERIES="${SERIES:-7.4 8.0 8.1 8.2 8.3 8.4 8.5 8.6}"

ROOT_BASE="${ROOT_BASE:-/home/z/testphp/apfdjp-test-shared}" \
    tests/ci/php-ext-matrix.sh --series "$SERIES" apfd json_post

ROOT_BASE="${ROOT_BASE%-shared}-static" STATIC=1 \
    tests/ci/php-ext-matrix.sh --series "$SERIES" apfd json_post
