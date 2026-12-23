#!/usr/bin/env bash
set -euo pipefail
# 2026-12-23 ZTS 横切验证：标准 php bundle（不是 php-zts-embed 变体）
# 覆盖本升级方案修改：apcu 5.2、redis 6.4、sqlite 3.55、libcurl 8.24、ncurses 6.6
ROOT="$(cd "$(dirname "$0")/../../../.." && pwd)"
cd "$ROOT"

JOBS=4 THREAD_SAFETY=zts KEEP=1 \
  PHPRT="${PHPRT:-/home/z/.cargo/target/debug/phprt}" \
  BUILD_DIR=/home/z/testphp/build \
  DOWNLOAD_DIR=/home/z/testphp/downloads \
  OPT_DIR="${OPT_DIR:-/tmp/opencode/upgrade-zts-php-8.6/.phprt/opt}" \
  OFFLINE=1 NO_REFRESH=1 \
  ROOT_BASE=/tmp/opencode/zts-matrix \
  tests/ci/php-ext-matrix.sh --isolate \
  --series "7.4 8.0 8.1 8.2 8.3 8.4 8.5 8.6" \
  apcu redis sqlite3 pdo_sqlite curl readline

for s in 7.4 8.0 8.1 8.2 8.3 8.4 8.5 8.6; do
  ENTRY="/tmp/opencode/zts-matrix/php-$s/myphp-$s"
  "$ENTRY" -r 'if (!PHP_ZTS) { fwrite(STDERR, "not ZTS\n"); exit(1); }'
  echo "php@$s ZTS OK"
done
