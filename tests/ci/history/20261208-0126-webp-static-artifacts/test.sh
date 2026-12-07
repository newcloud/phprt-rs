#!/usr/bin/env bash
# webp 的 static artifacts 补齐后，静态构建不再残留 libwebp*.so。
# 根 /tmp/opencode/jpeg-fresh 已用 `phprt add php@8.6 gd` 方式静态构建过。
set -euo pipefail

ROOT=/tmp/opencode/jpeg-fresh
PHP=$ROOT/.phprt/php-8.6.0/bin/php
VIEWS=$ROOT/.phprt/build/build-php@8.6/views/static/deps

# 1. 视图里有 webp 的四个静态库，全部指向同一个真实条目。
view=$(echo "$VIEWS"/webp-*)
test -d "$view"
for lib in libwebp.a libwebpdemux.a libwebpmux.a libsharpyuv.a; do
    test -L "$view/lib/$lib"
done
real=$(readlink "$view/lib/libwebp.a")
real=${real%/lib/libwebp.a}
for lib in libwebp.a libwebpdemux.a libwebpmux.a libsharpyuv.a; do
    test "$(readlink "$view/lib/$lib")" = "$real/lib/$lib"
done
test -e "$real/lib/libwebpdemux.a"

# 2. 视图仍然只暴露 .a。
test -z "$(find "$view/lib" -maxdepth 1 -name '*.so*' -print -quit)"

# 3. 产品本体不再需要 webp 的 .so；四个库都静态链进了 php。
needed=$(readelf -d "$PHP")
! grep -q 'libwebp' <<<"$needed"
loaded=$(ldd "$PHP")
! grep -q 'libwebp' <<<"$loaded"

# 4. gd 的 WebP 能力可用。
"$PHP" -m | grep -qx gd
"$PHP" -r 'exit(function_exists("imagecreatefromwebp") ? 0 : 1);'
info=$("$PHP" -i)
grep -q 'WebP Support => enabled' <<<"$info"

# 5. 实际跑一遍 GD 的 webp 读写（webp.php 自带断言）。
"$PHP" "$(dirname "$0")/webp.php"

echo OK
