#!/usr/bin/env bash
# G0：7.4～8.6 外部扩展 static / shared 双模式与默认线收口。
#   - 非变体 php@<系列> bundle：默认 shared 与 STATIC=1 静态折叠两条路径；
#   - parallel 只支持 ZTS：在 php@8.6 上用 --thread-safety zts 分别验证 shared / static。
set -euo pipefail
cd "$(dirname "${BASH_SOURCE[0]}")/../../../.."

ALL_COMPONENTS=(
  amqp apcu ast brotli deepclone dio ds ev excimer igbinary imagick inotify
  mailparse memcached mongodb msgpack opentelemetry parallel pcov protobuf
  rdkafka redis spx ssh2 swoole xdebug xhprof yaml zstd
)
NTS_COMPONENTS=()
for comp in "${ALL_COMPONENTS[@]}"; do
  [ "$comp" = parallel ] || NTS_COMPONENTS+=("$comp")
done
SERIES="${SERIES:-7.4 8.0 8.1 8.2 8.3 8.4 8.5 8.6}"

# 默认 shared 路径。
tests/ci/php-ext-matrix.sh --series "$SERIES" "${NTS_COMPONENTS[@]}"

# 非变体 php bundle 的静态路径。
STATIC=1 tests/ci/php-ext-matrix.sh --series "$SERIES" "${NTS_COMPONENTS[@]}"

# parallel：ZTS 专用，shared / static 两种模式各自在 8.6 上验证。
THREAD_SAFETY=zts tests/ci/php-ext-matrix.sh --series 8.6 parallel
THREAD_SAFETY=zts STATIC=1 tests/ci/php-ext-matrix.sh --series 8.6 parallel
