#!/bin/bash
# 第 6 步：wrapper 审计。net-snmp 5.9（runtime-lib shared）在复制的资源目录里去掉 --without-nl，
# configure 会探到宿主 /usr/include/libnl3；看 ccwrap-leak.log 是否记下。再用 ccwrap_audit = false 跑一次，看不写日志。
P=${1:-/home/z/.cargo/target/debug/phprt}; RES=/home/z/testphp/phprtv3; DL=/home/z/testphp/downloads
T=/home/z/testphp/build/cw6-audit; rm -rf $T; mkdir -p $T
NR=$T/res; mkdir -p $NR; cp -r $RES/packages $NR/packages; ln -s $RES/bundles $NR/bundles
sed -i '/"--without-nl",/d' $NR/packages/dep/net-snmp/net-snmp.star
for mode in on off; do
  R=$T/$mode; mkdir -p $R; cd $R
  [ $mode = off ] && echo 'ccwrap_audit = false' > phprt.toml
  "$P" --resources $NR --download-dir $DL install --type=runtime-lib net-snmp@5.9 --lib-variant shared --dep openssl=3.5 --ui plain --log-batch a > out.txt 2>&1; rc=$?
  B=$(find .phprt/build/logs -maxdepth 1 -name 'a*' -type d | head -1)
  echo "== audit=$mode rc=$rc calls=$(wc -l < $B/ccwrap.log 2>/dev/null || echo 无) leaks=$(wc -l < $B/ccwrap-leak.log 2>/dev/null || echo 无)"
  [ -f $B/ccwrap-leak.log ] && cut -f1,2 $B/ccwrap-leak.log | sort | uniq -c | sort -rn | head -8
done
