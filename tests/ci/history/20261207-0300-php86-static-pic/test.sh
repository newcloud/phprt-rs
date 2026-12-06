#!/usr/bin/env bash
# 记录 2026-12-07 修复 --static 下静态库缺 -fPIC 的验证过程。
set -euo pipefail

cd /home/z/testphp/phprtv3
cargo run -q -- install php@8.6 --static

php=.phprt/php-8.6.0/bin/php
"$php" -v
"$php" -m | grep -E '^(curl|libxml|openssl|sodium|sqlite3|zlib|zip)$'

# 9 个依赖都只应留下静态库。
for dep in openssl libcurl libffi libxml2 oniguruma sqlite libsodium zlib libzip; do
    dir=$(find .phprt/php-8.6.0/deps -maxdepth 1 -type d -name "$dep-*" | head -1)
    test -n "$dir"
    if ls "$dir/lib" | grep -q '\.so$'; then
        echo "$dep 仍有 .so" >&2
        exit 1
    fi
    ls "$dir/lib" | grep '\.a$'
done

# 静态依赖不能出现在 php 的 NEEDED 里。
if ldd "$php" | grep -Eq 'ssl|crypto|curl|xml2|sqlite|sodium|libz|ffi|onig'; then
    echo 'php 仍在动态链接静态依赖' >&2
    exit 1
fi

# embed SAPI 的 libphp.so 也必须能由静态依赖链出来。
test -f .phprt/php-8.6.0/lib/libphp.so
readelf -d .phprt/php-8.6.0/lib/libphp.so | grep NEEDED
