#!/bin/bash
# 第 2 步验收：宿主和 OCI 各完整重建一次 php@8.5 gd，检查批次目录里的 steps.tsv / system.tsv。
P=/tmp/opencode/phprt-stats; RES=/home/z/testphp/phprtv3; DL=/home/z/testphp/downloads
for mode in host oci; do
  R=/home/z/testphp/build/stats-$mode; rm -rf $R; mkdir -p $R; cd $R
  extra=""; [ $mode = oci ] && extra="--image docker.m.daocloud.io/library/debian:13 --instance merge-oci-dev"
  s=$(date +%s); $P --resources $RES --download-dir $DL install php@8.5 --component gd --ui plain --log-batch gd-$mode $extra > install.out 2>&1
  echo "== $mode rc=$? $(( $(date +%s)-s ))s $(grep -o '编译完成.*' install.out | tail -1)"
  L=$R/.phprt/build/logs/gd-$mode; ls $L | grep -v '\.log$'
  [ -f $L/steps.tsv ] && { echo "steps lines=$(($(wc -l < $L/steps.tsv)-1)) nodes=$(tail -n +2 $L/steps.tsv | cut -f1 | sort -u | wc -l) nonzero_exit=$(tail -n +2 $L/steps.tsv | awk -F'\t' '$8!=0' | wc -l)"; head -1 $L/steps.tsv; sort -t$'\t' -k4 -n -r $L/steps.tsv | head -3; }
  [ -f $L/system.tsv ] && { echo "system lines=$(($(wc -l < $L/system.tsv)-1))"; awk -F'\t' 'NR>1{if($2>c)c=$2;if($3>m)m=$3;if($4>n)n=$4} END{print "max cpu="c"% mem="m"MB nodes="n}' $L/system.tsv; }
done
