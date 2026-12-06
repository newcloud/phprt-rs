#!/usr/bin/env bash
# 验证 FrankenPHP 能自动识别并链接 static embed（libphp.a）的 PHP 树。
set -euo pipefail

cd /home/z/testphp/phprtv3
php_tree=.phprt/php-8.6.0

# 前提：这棵 PHP 树是 ZTS + --sapi cli,embed-static，只有 libphp.a。
test -f "$php_tree/lib/libphp.a"
test ! -f "$php_tree/lib/libphp.so"
"$php_tree/bin/php" -i | grep -q 'Thread Safety => enabled'

cargo run -q -- install frankenphp@1.14 --php-path="$php_tree"

frankenphp=.phprt/frankenphp-1.14.0/bin/frankenphp
test -x "$frankenphp"

# libphp 应该在编译期静态链进 frankenphp，运行时不再依赖 libphp.so。
if ldd "$frankenphp" | grep -q 'libphp'; then
    echo 'frankenphp 仍在动态链接 libphp' >&2
    exit 1
fi

"$frankenphp" php-cli -v | grep -E '^PHP 8\.6\.0 .*\(ZTS\)'
"$frankenphp" php-cli -r 'echo PHP_VERSION, " ", PHP_ZTS ? "ZTS" : "NTS", "\n";' | grep -q '8.6.0 ZTS'

# watcher / brotli 仍按当前 profile 动态链接，从 lib/phprt 解析。
ldd "$frankenphp" | grep -q 'libwatcher-c.so'
