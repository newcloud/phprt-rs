#!/usr/bin/env bash
# opt 条目改成扁平 `<包名>-<sha256 前 8 位>`（目录名不带版本）后的验收。
#
# 前置：/tmp/opencode/jpeg-fresh 已装好 php@8.6，gd 可以重加；
# 下载缓存 /tmp/opencode/dep-neutral-dl。
set -euo pipefail

ROOT=/tmp/opencode/jpeg-fresh
PHPRT=/home/z/.cargo/target/release/phprt
RECIPES=/home/z/testphp/phprtv3/recipes
DL=/tmp/opencode/dep-neutral-dl
PHP=$ROOT/.phprt/php-8.6.0/bin/php

# 1. 按迁移方案 B：直接清掉旧 opt。
#    同时清掉会写入绝对前缀的源码 / 组件构建目录，否则旧的 freetype2.pc
#    和 gd Makefile 会把旧布局的路径带回来（本次实测踩到过）。
rm -rf "$ROOT/.phprt/opt" \
    "$ROOT/.phprt/build/deps/src/freetype" \
    "$ROOT/.phprt/build/build-php@8.6/gd"

# 2. 重加 gd，依赖会按新布局重建。
"$PHPRT" --root "$ROOT" --recipes "$RECIPES" --download-dir "$DL" \
    add php@8.6 'gd=mode:shared,dep:jpeg[-simd]' --force \
    > /tmp/opencode/opt-flat-build.log 2>&1

# 3. 目录名 = package + sha256(build.json) 前 8 位；版本在 build.json 里。
python3 - "$ROOT" <<'PY'
import glob, hashlib, json, os, sys

root = sys.argv[1]
entries = glob.glob(f"{root}/.phprt/opt/*/build.json")
assert len(entries) == 5, entries
for path in entries:
    raw = open(path, "rb").read()
    data = json.loads(raw)
    name = os.path.basename(os.path.dirname(path))
    expect = f"{data['package']}-{hashlib.sha256(raw).hexdigest()[:8]}"
    assert name == expect, (name, expect)
    assert "-static" not in name
print("opt 条目：", sorted(os.path.basename(os.path.dirname(p)) for p in entries))
PY

# 4. 生成的 .pc 必须指向新条目，而不是旧的两级路径。
grep -q "^prefix=$ROOT/.phprt/opt/freetype-8d476b93$" \
    "$ROOT/.phprt/opt/freetype-8d476b93/lib/pkgconfig/freetype2.pc"

# 5. gd 可用。
"$PHP" -m | grep -qx gd
"$PHP" -r 'exit(function_exists("imagecreatefromjpeg") ? 0 : 1);'

# 6. gc 只删孤儿，保留关系文件引用的条目。
mkdir -p "$ROOT/.phprt/opt/zlib-deadbeef" \
    "$ROOT/.phprt/opt/zlib-deadbeef-static" \
    "$ROOT/.phprt/opt/libzip-only"
"$PHPRT" --root "$ROOT" --recipes "$RECIPES" opt gc \
    > /tmp/opencode/opt-flat-gc.log 2>&1
grep -q "删除 3 个条目，保留 5 个" /tmp/opencode/opt-flat-gc.log
test ! -e "$ROOT/.phprt/opt/zlib-deadbeef"
test ! -e "$ROOT/.phprt/opt/zlib-deadbeef-static"
test ! -e "$ROOT/.phprt/opt/libzip-only"

echo OK
