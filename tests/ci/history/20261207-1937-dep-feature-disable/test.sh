#!/usr/bin/env bash
# `dep:依赖[-feature]` 的验收：显式关闭 bundle 默认 feature、写进 state、
# 后续 plan 继续生效、显式开启能盖回来。
#
# 前提：/tmp/opencode/dep-neutral 已装好 php@8.6（gd 为 shared），
# 下载缓存 /tmp/opencode/dep-neutral-dl；libjpeg-turbo 已有 simd / 非 simd 两个条目。
set -euo pipefail

ROOT=/tmp/opencode/dep-neutral
PHPRT=/home/z/.cargo/target/release/phprt
RECIPES=/home/z/testphp/phprtv3/recipes
DL=/tmp/opencode/dep-neutral-dl
PHP=$ROOT/.phprt/php-8.6.0/bin/php
STATE=$ROOT/.phprt/php-8.6/state.json

plan_php() {
    "$PHPRT" --root "$ROOT" --recipes "$RECIPES" plan php@8.6 "$@"
}

# 1. 命令行显式关闭：plan 必须是 -DWITH_SIMD=OFF。
plan_php --component 'gd=dep:jpeg[-simd]' | grep -q -- '-DWITH_SIMD=OFF'

# 2. 先开一次，确认 state 记录 simd，plan 回到 ON。
"$PHPRT" --root "$ROOT" --recipes "$RECIPES" --download-dir "$DL" \
    add php@8.6 'gd=mode:shared,dep:jpeg[simd]' --force > /tmp/opencode/gd-feature-enable.log 2>&1
python3 - "$STATE" <<'PY'
import json, sys
state = json.load(open(sys.argv[1]))
assert state["deps"]["jpeg"]["features"] == ["simd"], state["deps"]["jpeg"]
PY
plan_php | grep -q -- '-DWITH_SIMD=ON'

# 3. 再显式关闭：state 里是 "-simd"，不带 CLI 的 plan 也继续 OFF。
"$PHPRT" --root "$ROOT" --recipes "$RECIPES" --download-dir "$DL" \
    add php@8.6 'gd=mode:shared,dep:jpeg[-simd]' --force > /tmp/opencode/gd-feature-disable.log 2>&1
python3 - "$STATE" <<'PY'
import json, sys
state = json.load(open(sys.argv[1]))
assert state["deps"]["jpeg"]["features"] == ["-simd"], state["deps"]["jpeg"]
PY
plan_php | grep -q -- '-DWITH_SIMD=OFF'

# 4. 两个 libjpeg-turbo 条目都在，当前 php 指向非 simd 那个。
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
assert any("WITH_SIMD=ON" in b and "REQUIRE_SIMD=ON" in b for b in bodies), bodies
assert any("WITH_SIMD=OFF" in b for b in bodies), bodies
deps = json.load(open(f"{root}/.phprt/php-8.6.0/.phprt-deps.json"))
assert deps["jpeg"]["build_id"] in flags, deps["jpeg"]
print("libjpeg 条目：", flags)
print("php 引用：", deps["jpeg"]["build_id"])
PY

# 5. gd 仍可用，JPEG 解码入口在。
"$PHP" -m | grep -qx gd
"$PHP" -r 'exit(function_exists("imagecreatefromjpeg") ? 0 : 1);'

echo OK
