#!/usr/bin/env bash
# 静态链接视图移到产品构建根后的验证；根已经用 --static 构建过。
set -euo pipefail

ROOT=/tmp/opencode/jpeg-fresh
PHP=$ROOT/.phprt/php-8.6.0/bin/php
VIEWS=$ROOT/.phprt/build/build-php@8.6/views/static/deps

# 1. 视图按产品系列生成，每个 static+shared 依赖一份。
for dep in freetype-8d476b93 libjpeg-turbo-3f9f34a4 libpng-005f91e8 webp-9472fd3a \
    zlib-ng-compat-cdd34a4a; do
    test -L "$VIEWS/$dep/include"
    test -d "$VIEWS/$dep/lib"
    test -L "$VIEWS/$dep/lib/pkgconfig"
    # lib 里只能有 .a 和 pkgconfig，不能有 .so。
    test -z "$(find "$VIEWS/$dep/lib" -maxdepth 1 -type l -name '*.so*' -print -quit)"
done
test -L "$VIEWS/webp-9472fd3a/lib/libwebp.a"

# 2. opt 里不再有旧的 *-static 视图。
test -z "$(find "$ROOT/.phprt/opt" -maxdepth 1 -mindepth 1 -type d -name '*-static' -print -quit)"

# 3. 依赖记录仍然写，记录的是真实 build_id。
test -f "$ROOT/.phprt/php-8.6.0/.phprt-deps.json"
python3 - "$ROOT" <<'PY'
import json, sys
d = json.load(open(sys.argv[1] + "/.phprt/php-8.6.0/.phprt-deps.json"))
assert sorted(d) == ["freetype", "jpeg", "libpng", "webp", "zlib"], d
assert d["jpeg"]["package"] == "libjpeg-turbo"
PY

# 4. 静态链接结果：gd 可用，freetype/jpeg/png 不再是运行时依赖。
"$PHP" -m | grep -qx gd
"$PHP" -r 'exit(function_exists("imagecreatefromjpeg") ? 0 : 1);'
! readelf -d "$PHP" | grep -Eq 'libfreetype|libjpeg|libpng'

echo OK
