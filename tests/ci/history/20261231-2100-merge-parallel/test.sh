#!/bin/bash
# 主线分层并发验收：在独立根目录完整重建（每次删 opt、产品树、构建目录）。
# 用法：test.sh <产品@系列> <标签> [phprt 其它参数...]
set -u
P=${PHPRT:-/home/z/.cargo/target/debug/phprt}
R=/home/z/testphp/build/merge-$2
product=$1; shift 2
rm -rf "$R"; mkdir -p "$R"; cd "$R"
s=$(date +%s.%N)
$P --resources /home/z/testphp/phprtv3 --download-dir /home/z/testphp/downloads \
  install "$product" --ui plain "$@" > install.out 2>&1
rc=$?
e=$(date +%s.%N)
echo "product=$product rc=$rc seconds=$(echo "$e - $s" | bc) $(grep -o '编译完成.*' install.out | tail -1)"
grep -m1 "编译并安装" install.out
