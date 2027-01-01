#!/bin/bash
# 最小复现：PATH 前置含 gcc/ 子目录的目录，make 4.3 找 gcc 命中目录报 EACCES；make 4.4 跳过。
M43=${M43:-/tmp/opencode/js/make43/bin/make}; W=$(mktemp -d)
mkdir -p $W/wrap/gcc $W/src; ln -s /usr/bin/gcc $W/wrap/gcc/gcc
echo 'int main(){return 0;}' > $W/src/a.c; printf 'a.o: a.c\n\tgcc -c a.c -o a.o\n' > $W/src/Makefile
cd $W/src; for m in make $M43; do rm -f a.o; PATH=$W/wrap:$W/wrap/gcc:$PATH $m -s >/dev/null 2>err; echo "$($m --version | head -1): a.o=$([ -f a.o ] && echo 有 || echo 无) $(head -1 err)"; done
rm -rf $W
