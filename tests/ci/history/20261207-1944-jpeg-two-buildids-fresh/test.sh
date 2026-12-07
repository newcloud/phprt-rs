#!/usr/bin/env bash
# 全新根里验证：不同 feature 集合把 libjpeg-turbo 编成两个 build_id，
# 其它依赖仍只有一个条目。
#
# 实际执行时 root 分两步建立：
#   1) install php@8.6 --sapi cli 'gd=mode:shared,dep:jpeg[simd]'
#      —— 完整方案列表不会套 [component_presets]，gd.features 是空的，
#         dep:jpeg 只打开集成、不把 jpeg 拉进闭包，所以这一步没有 jpeg。
#   2) remove gd 后 add（走 preset，feature jpeg 的 needs 拉进 dep:jpeg），
#      再 add --force 切到 -simd。
set -euo pipefail

ROOT=/tmp/opencode/jpeg-fresh
PHPRT=/home/z/.cargo/target/release/phprt
RECIPES=/home/z/testphp/phprtv3/recipes
DL=/tmp/opencode/dep-neutral-dl

run() {
    "$PHPRT" --root "$ROOT" --recipes "$RECIPES" --download-dir "$DL" "$@"
}

rm -rf "$ROOT"
run install php@8.6 --sapi cli 'gd=mode:shared,dep:jpeg[simd]'
run remove php@8.6 gd
run add php@8.6 'gd=mode:shared,dep:jpeg[simd]'
run add php@8.6 'gd=mode:shared,dep:jpeg[-simd]' --force

python3 - "$ROOT" <<'PY'
import glob, hashlib, json, os, sys

root = sys.argv[1]
entries = glob.glob(f"{root}/.phprt/opt/libjpeg-turbo-3.1.4.1/*/build.json")
assert len(entries) == 2, entries

flags = {}
for path in entries:
    raw = open(path, "rb").read()
    bid = os.path.basename(os.path.dirname(path))
    assert hashlib.sha256(raw).hexdigest() == bid, path
    record = json.loads(raw)
    flag = next(c for c in record["commands"] if "WITH_SIMD" in c)
    flags[bid] = flag
bodies = list(flags.values())
assert any("WITH_SIMD=ON" in b and "REQUIRE_SIMD=ON" in b for b in bodies), bodies
assert any("WITH_SIMD=OFF" in b for b in bodies), bodies

# 其它依赖不受 feature 影响：每个只有一个 build_id。
for name in ("freetype-2.13.3", "libpng-1.6.59", "webp-1.6.0", "zlib-ng-compat-2.3.3"):
    found = os.listdir(f"{root}/.phprt/opt/{name}")
    assert len(found) == 1, (name, found)

state = json.load(open(f"{root}/.phprt/php-8.6/state.json"))
assert state["deps"]["jpeg"]["features"] == ["-simd"], state["deps"]["jpeg"]

deps = json.load(open(f"{root}/.phprt/php-8.6.0/.phprt-deps.json"))
assert deps["jpeg"]["build_id"] in flags, deps["jpeg"]
print("libjpeg 条目：", flags)
print("php 引用：", deps["jpeg"]["build_id"])
PY

PHP=$ROOT/.phprt/php-8.6.0/bin/php
"$PHP" -m | grep -qx gd
"$PHP" -r 'exit(function_exists("imagecreatefromjpeg") ? 0 : 1);'
test "$(stat -c %s "$ROOT/.phprt/php-8.6.0/lib/phprt/libjpeg.so.62.4.0")" = 719064

echo OK
