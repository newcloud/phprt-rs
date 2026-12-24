#!/usr/bin/env bash
# Clang LTO 验证（Fedora 43 宿主，clang 21.1.8）：
# 1. 最小复现：同一单元里被取地址的 ifunc 让 Clang LTO 链接段错误（thin/full、bfd/lld 都会）；
# 2. nginx / PHP 8.5 CLI / GreatSQL 用 --toolchain clang 开 LTO 构建并运行。
set -uo pipefail
REPO="$(cd "$(dirname "${BASH_SOURCE[0]}")/../../../.." && pwd)"
HERE="$(cd "$(dirname "${BASH_SOURCE[0]}")" && pwd)"
T=$(mktemp -d)
clang -flto=thin -O2 -c "$HERE/ifunc-lto-crash.c" -o "$T/a.o"
if clang -flto=thin -O2 -Wl,--unresolved-symbols=ignore-all "$T/a.o" -o "$T/a.out" 2>/dev/null; then
    echo "ifunc 复现：本机 Clang 已不再崩溃（可考虑去掉 PHP 的 ax_cv_have_func_attribute_ifunc=no）"
else
    echo "ifunc 复现：链接崩溃（预期，仍需 PHP 的 ifunc 关闭）"
fi
set -e
cd "$REPO"
cargo run -- install nginx@1.31 --reset --parallel 8 --toolchain clang --ui plain
./.phprt/nginx-1.31.11/sbin/nginx -V 2>&1 | grep 'built by clang'
cargo run -- install php@8.5 --reset --parallel 8 --sapi cli --toolchain clang --lto --ui plain
./.phprt/php-8.5.14/bin/php -r 'echo mb_convert_encoding("\xff\xfeA\x00", "UTF-8", "UTF-16LE"), PHP_EOL;'
cargo run -- install greatsql@8.4 --reset --parallel 8 --toolchain clang --ui plain
./.phprt/greatsql-8.4.4-5/bin/mysqld --version
