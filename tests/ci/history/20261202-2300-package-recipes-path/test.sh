#!/usr/bin/env bash
# 复现预编译包在项目目录外运行时找不到 recipes 的问题，并验证修复。
# 用法：先准备好一个解压后的包目录（含 phprt + recipes/），再传包目录。
set -u
PKG=${1:?用法: test.sh <解压后的包目录>}
cd /tmp || exit 1
echo "=== 旧包（v0.1.0/v0.1.1）==="
"$PKG/phprt" list nginx@1.31 2>&1 | head -5
echo "=== 修复后的二进制（拷进同一个包目录）==="
cp /home/z/.cargo/target/release/phprt "$PKG/phprt"
"$PKG/phprt" list nginx@1.31 2>&1 | head -5
"$PKG/phprt" plan nginx@1.31 2>&1 | head -6
