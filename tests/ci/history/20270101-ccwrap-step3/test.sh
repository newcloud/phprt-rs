#!/bin/bash
# 第 3 步：snappy（cmake）、libtirpc（autoconf）走 wrapper，cgif（meson）走环境变量；都是 shared，完整重建。
P=${1:-/home/z/.cargo/target/debug/phprt}
for spec in "snappy@1.3" "libtirpc@1.3" "cgif@0.5" "libzip@1.12"; do
  n=${spec%@*}; R=/home/z/testphp/build/cw3-$n; rm -rf $R; mkdir -p $R; cd $R
  strace -f -qq -e trace=execve -e signal=none -o execve.strace "$P" --resources /home/z/testphp/phprtv3 \
    --download-dir /home/z/testphp/downloads install --type=runtime-lib $spec --lib-variant shared --ui plain > out.txt 2>&1
  rc=$?
  so=$(find .phprt/opt -name "lib*.so.*" -type f | head -1)
  echo "== $n rc=$rc wrapper=$(grep -c 'ccwrap/gcc/g[c+][c+]".* = 0$' execve.strace) $(tail -1 out.txt | sed 's/^ *//')"
  echo "   $(basename "$so"): $(readelf -d "$so" | grep -oE '(RPATH|RUNPATH).*' )"
done
