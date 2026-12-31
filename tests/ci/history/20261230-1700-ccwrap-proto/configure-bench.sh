#!/bin/bash
# 用法: run.sh plain|wrap  轮次
set -e
. /home/z/testphp/build/cfgbench/env.sh
cd /home/z/testphp/build/cfgbench/src
mode=$1
unset PHPRT_WRAP_AUDIT
if [ "$mode" = plain ]; then
  export CC=clang CFLAGS="-O2 -flto=thin -ffat-lto-objects" LDFLAGS="$LDFLAGS_BASE -flto=thin -ffat-lto-objects -fuse-ld=lld"
  export PATH=/usr/bin:/bin
else
  export CC=clang CFLAGS="-O2" LDFLAGS="$LDFLAGS_BASE"
  export PHPRT_WRAP_CC=/usr/bin/clang PHPRT_WRAP_CXX=/usr/bin/clang++
  export PHPRT_WRAP_COMPILE="-flto=thin -ffat-lto-objects" PHPRT_WRAP_LINK="-flto=thin -ffat-lto-objects -fuse-ld=lld"
  export PATH=/home/z/testphp/build/ccwrap/ccwrap:/usr/bin:/bin
fi
rm -f config.cache
s=$(date +%s.%N)
eval ./configure $(cat /home/z/testphp/build/cfgbench/args) > /home/z/testphp/build/cfgbench/cfg-$mode-$2.log 2>&1
e=$(date +%s.%N)
echo "$mode $2 $(echo "$e - $s" | bc)"
