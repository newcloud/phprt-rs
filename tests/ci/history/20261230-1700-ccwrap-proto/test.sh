#!/bin/sh
# 在 worktree /home/z/testphp/phprtv3-ccwrap（分支 ccwrap-proto）里跑。
# libtirpc recipe 保持旧写法：configure 带 'CFLAGS=-O2 -std=gnu17'（会覆盖注入的 -flto）。
set -e
cd /home/z/testphp/phprtv3-ccwrap
B=/home/z/testphp/build/ccwrap
export PHPRT_CCWRAP=1 PHPRT_WRAP_LOG=$B/wrap.log
rm -f $B/wrap.log
for v in shared static; do
  cargo run -q -- --build-dir $B install --type=runtime-lib libtirpc@1.3 --lib-variant $v --lto --toolchain clang --ui plain
done
A=$(ls -d .phprt/opt/libtirpc-1.3.8-*/lib/libtirpc.a | head -1)
T=$(mktemp -d); (cd $T && ar x "$OLDPWD/$A" && readelf -S libtirpc_la-auth_none.o | grep llvm.lto); rm -rf $T
readelf -p .comment .phprt/opt/libtirpc-1.3.8-*/lib/libtirpc.so.3.0.0 | grep Linker
