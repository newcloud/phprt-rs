#!/usr/bin/env bash
# Clang（无 LTO）构建 PHP 8.5 full-ext 静态 CLI 与 GreatSQL 8.4，并做运行检查。
# GreatSQL 的 C++ 单元占内存大，限制 --parallel 8 防 OOM（31G 内存、24 核）。
set -euo pipefail
REPO="$(cd "$(dirname "${BASH_SOURCE[0]}")/../../../.." && pwd)"
cd "$REPO"
cargo run -- install php-full-ext@8.5 --static --reset --sapi cli --parallel 8 \
    --toolchain clang --no-lto --no-lto-build-environment --ui plain
./.phprt/php-full-ext-8.5.14/bin/php -m | grep -E '^(fastchart|mongodb|opentelemetry|parallel|swoole|uuid)$'
cargo run -- install greatsql@8.4 --reset --parallel 8 \
    --toolchain clang --no-lto --no-lto-build-environment --ui plain
B=./.phprt/greatsql-8.4.4-5/bin
D=$(mktemp -d)
"$B/mysqld" --no-defaults --initialize-insecure --datadir="$D"
"$B/mysqld" --no-defaults --datadir="$D" --socket="$D/s.sock" --port=33999 --mysqlx=OFF &
sleep 8
"$B/mysql" --no-defaults -uroot -S "$D/s.sock" -e 'select version(), 1+1;'
"$B/mysqladmin" --no-defaults -uroot -S "$D/s.sock" shutdown
wait
