#!/usr/bin/env bash
# 验证依赖复用判定同时作用于下载、解压、编译三段，且 --downloads 不参与判定。
#
# 前提：/tmp/opencode/phprt-full 里已经装过 php@8.5 / php@8.6，opt 条目完整。
set -euo pipefail

cd /home/z/testphp/phprtv3
ROOT=/tmp/opencode/phprt-full
RECIPES=/home/z/testphp/phprtv3/recipes
PHPRT=/home/z/.cargo/target/release/phprt

run() { "$PHPRT" --root "$ROOT" --recipes "$RECIPES" "$@"; }

# 1. 强制重编产品：三段都应复用 9 个依赖，dep 日志不变。
before=$(stat -c '%Y' "$ROOT"/.phprt/build/logs/dep-*.log | sort | md5sum)
run install php@8.6 --static --reinstall > /tmp/opencode/reuse-check.log 2>&1
grep -q '下载完成: .*复用 9 个' /tmp/opencode/reuse-check.log
grep -q '解压完成: .*复用 9 个' /tmp/opencode/reuse-check.log
grep -q '编译完成: .*复用 9 个' /tmp/opencode/reuse-check.log
grep -q '复用（跳过下载）' /tmp/opencode/reuse-check.log
grep -q '复用（跳过解压）' /tmp/opencode/reuse-check.log
grep -q '已复用' /tmp/opencode/reuse-check.log
after=$(stat -c '%Y' "$ROOT"/.phprt/build/logs/dep-*.log | sort | md5sum)
test "$before" = "$after"

# 2. --downloads 不跳过：依赖压缩包必须重新下载，输出里没有复用，不写 state。
state_before=$(md5sum "$ROOT/.phprt/php-8.6/state.json")
run install php@8.6 --downloads > /tmp/opencode/reuse-downloads.log 2>&1
grep -q '下载完成: 9 个，已存在 2 个，复用 0 个' /tmp/opencode/reuse-downloads.log
! grep -q '复用（跳过下载）' /tmp/opencode/reuse-downloads.log
state_after=$(md5sum "$ROOT/.phprt/php-8.6/state.json")
test "$state_before" = "$state_after"

# 3. 清掉依赖压缩包后 --downloads --offline 必须失败。
for dir in libcurl libffi libsodium libxml2 libzip oniguruma openssl sqlite zlib-ng; do
    rm -rf "$ROOT/.phprt/downloads/$dir"
done
if run install php@8.6 --downloads --offline > /tmp/opencode/reuse-offline.log 2>&1; then
    echo '--downloads --offline 在缓存为空时不该成功' >&2
    exit 1
fi
grep -q '离线模式，缓存里没有这个文件' /tmp/opencode/reuse-offline.log

# 4. 静态链接没有依赖的 .so。
readelf -d "$ROOT/.phprt/php-8.6.0/bin/php" | grep NEEDED > /tmp/opencode/reuse-needed.txt
! grep -qE 'libssl|libcurl|libzip|libxml2|libsqlite' /tmp/opencode/reuse-needed.txt
