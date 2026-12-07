#!/usr/bin/env bash
# 生成 libjpeg-turbo 的 simd / 非 simd 两个构建，并检查 opt 里有两条、php 引用非 simd 的。
#
# 前提：/tmp/opencode/dep-neutral 已装好 php@8.6，下载缓存 /tmp/opencode/dep-neutral-dl。
set -euo pipefail

ROOT=/tmp/opencode/dep-neutral
PHPRT=/home/z/.cargo/target/release/phprt
RECIPES=/home/z/testphp/phprtv3/recipes
TMPREC=/tmp/opencode/recipes-nosimd
DL=/tmp/opencode/dep-neutral-dl

# 1. 原始 recipes：x86_64 默认带 simd，add 一次。
"$PHPRT" --root "$ROOT" --recipes "$RECIPES" --download-dir "$DL" \
    add php@8.6 'gd=mode:shared,dep:jpeg[simd]'

# 2. 复制 recipes 并删掉全局 simd 默认，remove + add 生成非 simd 构建。
rm -rf "$TMPREC"
cp -a "$RECIPES" "$TMPREC"
python3 - "$TMPREC/bundles/defaults.toml" <<'PY'
import sys

path = sys.argv[1]
text = open(path).read()
block = """# libjpeg-turbo 的 SIMD 只在 x86_64 开启：需要 nasm，缺命令时全局默认只提示并跳过。
[target.'cfg(target_arch = "x86_64")'.dep_features]
libjpeg-turbo = ["simd"]
"""
assert block in text, "defaults.toml 里找不到 simd 默认块"
open(path, "w").write(text.replace(block, ""))
PY
"$PHPRT" --root "$ROOT" --recipes "$TMPREC" --download-dir "$DL" remove php@8.6 gd
"$PHPRT" --root "$ROOT" --recipes "$TMPREC" --download-dir "$DL" add php@8.6 'gd=mode:shared'

# 3. 两个条目、各自参数、当前引用。
python3 - "$ROOT" <<'PY'
import glob, json, os, sys

root = sys.argv[1]
entries = glob.glob(f"{root}/.phprt/opt/libjpeg-turbo-3.1.4.1/*/build.json")
assert len(entries) == 2, entries

flags = {}
for path in entries:
    record = json.load(open(path))
    item = next(c for c in record["commands"] if "WITH_SIMD" in c)
    flags[os.path.basename(os.path.dirname(path))] = item

bodies = list(flags.values())
assert any("WITH_SIMD=ON" in body and "REQUIRE_SIMD=ON" in body for body in bodies), bodies
assert any("WITH_SIMD=OFF" in body for body in bodies), bodies

deps = json.load(open(f"{root}/.phprt/php-8.6.0/.phprt-deps.json"))
assert deps["jpeg"]["build_id"] in flags, deps["jpeg"]
print("libjpeg 条目：", flags)
print("php 引用：", deps["jpeg"]["build_id"])
PY

test -x "$ROOT/.phprt/php-8.6.0/bin/php"
"$ROOT/.phprt/php-8.6.0/bin/php" -m | grep -qx gd
"$ROOT/.phprt/php-8.6.0/bin/php" -r 'exit(function_exists("imagecreatefromjpeg") ? 0 : 1);'
