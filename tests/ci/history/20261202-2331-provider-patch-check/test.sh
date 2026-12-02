#!/usr/bin/env bash
# 复现 provider 的包名被当成 catalog 组件、主线补丁检查报
# 「[catalog] zlib-ng-compat ✗ catalog 里没有这个组件」的问题，并验证修复。
# 用 recipes 副本和临时 root，不写仓库里的 catalog。
set -u
REPO=$(cd "$(dirname "$0")/../../../.." && pwd)
ROOT=$(mktemp -d /tmp/opencode/provider-patch-check.XXXXXX)
cp -a "$REPO/recipes" "$ROOT/recipes"
cd "$REPO" || exit 1

echo "=== 单元测试：provider 用 catalog 段做上游检查 ==="
cargo test -q --bin phprt patch_items

echo "=== 安装前的补丁检查：zlib 槽应检查 catalog 段 zlib-ng，而不是包名 zlib-ng-compat ==="
# --refresh 跳过询问；非交互也必须用 --refresh 才会查上游。
# --downloads 只下载不编译；下载缓存复用本机已有目录，避免重复下载。
timeout 90 cargo run -q -- \
  --recipes "$ROOT/recipes" --root "$ROOT/root" \
  --download-dir /home/z/testphp/downloads \
  install nginx@1.31 --refresh --downloads 2>&1 | sed -n '/\[catalog\]/p'

echo "=== catalog update 也能按段查询 ==="
timeout 90 cargo run -q -- catalog update --dry-run zlib-ng 2>&1 | tail -3

echo "临时目录: $ROOT"
