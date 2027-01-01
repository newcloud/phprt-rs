#!/bin/bash
# 第 3 步：fifo 池。libvips runtime-lib shared 完整重建（含 meson 节点 cgif / glib / libvips）。
# 看：ninja 是否还打 Ignoring jobserver；make / ninja 是否拿到 fifo；运行结束 fifo 是否删掉；system.tsv 峰值。
P=${1:-/tmp/opencode/phprt-js3}; R=/home/z/testphp/build/js3-vips; rm -rf $R; mkdir -p $R; cd $R
s=$(date +%s)
"$P" --resources /home/z/testphp/phprtv3 --download-dir /home/z/testphp/downloads install --type=runtime-lib libvips@8.19 --lib-variant shared --ui plain --log-batch v > out.txt 2>&1
echo "rc=$? $(( $(date +%s)-s ))s $(grep -o '编译完成.*' out.txt | tail -1)"
B=.phprt/build/logs/v
echo "Ignoring jobserver: $(grep -l 'Ignoring jobserver' $B/*.log 2>/dev/null | wc -l) 个日志"
echo "ninja Jobserver mode detected: $(grep -l 'Jobserver mode detected' $B/*.log 2>/dev/null | xargs -n1 basename 2>/dev/null | tr '\n' ' ')"
echo "fifo 目录剩余: $(ls .phprt/build/jobserver 2>/dev/null | wc -l)"
awk -F'\t' 'NR>1{if($2+0>m)m=$2+0} END{print "cpu_busy 峰值 " m "%"}' $B/system.tsv
grep -E "glib|libvips" $B/steps.tsv | awk -F'\t' '$2=="build"||$2=="meson"{printf "   %s %s wall=%s cpu=%.1f\n",$1,$2,$4,$5+$6}'
