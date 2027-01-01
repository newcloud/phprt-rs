#!/bin/bash
# 第 2 步：libtirpc 1.3 static --lto 完整重建，strace 看编译器调用是否经过 wrapper、LTO 参数是否加上。
P=${1:-/home/z/.cargo/target/debug/phprt}; R=/home/z/testphp/build/cw2-tirpc
rm -rf $R; mkdir -p $R; cd $R
strace -f -qq -e trace=execve -e signal=none -o $R/execve.strace "$P" --resources /home/z/testphp/phprtv3 \
  --download-dir /home/z/testphp/downloads install --type=runtime-lib libtirpc@1.3 --lib-variant static --lto --ui plain > out.txt 2>&1
echo "rc=$?"
echo "wrapper 调用: $(grep -c 'execve("[^"]*ccwrap/gcc/gcc".* = 0$' execve.strace)"
echo "LTO 段: $(readelf -S $(find .phprt/opt -name libtirpc.a) | grep -c gnu.lto)"
