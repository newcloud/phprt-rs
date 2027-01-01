#!/bin/bash
# libvips 8.19 runtime-lib shared 完整重建：① 默认走 wrapper；② Platform Bundle 关掉 wrapper 走环境变量。
# 各用新根目录。看构建结果、每个节点走哪条路、产物 ldd 是否都解析到 opt、耗时。
P=${1:-/home/z/.cargo/target/debug/phprt}; RES=/home/z/testphp/phprtv3; DL=/home/z/testphp/downloads
ENVRES=/home/z/testphp/build/cw-vips-res-env; rm -rf $ENVRES; mkdir -p $ENVRES
ln -s $RES/packages $ENVRES/packages; cp -r $RES/bundles $ENVRES/bundles
sed -i 's/^\[toolchain.lto\]/[toolchain.ccwrap]\nenabled = false\n\n[toolchain.lto]/' $ENVRES/bundles/platform/fedora43.toml
for mode in wrapper env; do
  res=$RES; [ $mode = env ] && res=$ENVRES
  R=/home/z/testphp/build/cw-vips-$mode; rm -rf $R; mkdir -p $R; cd $R
  s=$(date +%s)
  "$P" --resources $res --download-dir $DL install --type=runtime-lib libvips@8.19 --lib-variant shared --ui plain --log-batch vips-$mode > out.txt 2>&1
  echo "== $mode rc=$? $(( $(date +%s)-s ))s $(grep -o '编译完成.*' out.txt | tail -1)"
  "$P" --resources $res plan --type=runtime-lib libvips@8.19 --lib-variant shared --json 2>/dev/null > plan.json
  echo "   $(grep -c '违规' out.txt) 条检查行，违规合计 $(grep -oE '[0-9]+ 条违规' out.txt | awk '{s+=$1} END{print s+0}')"
  bad=0; n=0
  for so in $(find .phprt/opt -name "*.so*" -type f); do
    n=$((n+1)); miss=$(ldd $so 2>/dev/null | grep -E "not found" | wc -l)
    sys=$(ldd $so 2>/dev/null | grep "=>" | grep -vE "\.phprt/opt|/lib64/(libc|libm|libpthread|libdl|librt|libgcc_s|libstdc\+\+|ld-linux)" | grep -vE "=> /lib64/(libz|libbz2)?\b" | awk '{print $3}' | sort -u | tr '\n' ' ')
    [ $miss -gt 0 ] && { bad=$((bad+1)); echo "   MISSING $so"; }
    [ -n "$sys" ] && echo "   SYS $(basename $so): $sys"
  done
  echo "   共享库 $n 个，有缺失的 $bad 个"
  V=$(find .phprt/opt -path '*libvips-*' -name 'vips' -type f | head -1); [ -n "$V" ] && echo "   vips: $($V --version 2>&1 | head -1)"
done
