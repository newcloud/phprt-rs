#!/bin/bash
# 第 4 步：libvips runtime-lib shared 完整重建，两种池各一次。
# ① 宿主 make 4.4.1 → fifo 池：ninja 接池，meson 编译步骤标签是 build（进编译闸门）。
# ② PATH 前置 make 4.3 → 管道池：ninja 不接，phprt 替它拿份额，meson compile 追加 -j<份额>，不再有 Ignoring jobserver。
P=${1:-/tmp/opencode/phprt-js4}; M43=/tmp/opencode/js/make43/bin
for mode in fifo pipe; do
  R=/home/z/testphp/build/js4-$mode; rm -rf $R; mkdir -p $R; cd $R
  path=$PATH; [ $mode = pipe ] && path=$M43:$PATH
  s=$(date +%s)
  PATH=$path "$P" --resources /home/z/testphp/phprtv3 --download-dir /home/z/testphp/downloads install --type=runtime-lib libvips@8.19 --lib-variant shared --ui plain --log-batch v > out.txt 2>&1
  rc=$?; B=.phprt/build/logs/v
  echo "== $mode rc=$rc $(( $(date +%s)-s ))s make=$(PATH=$path make --version | head -1) $(grep -o '编译完成.*' out.txt | tail -1)"
  echo "   Ignoring jobserver: $(grep -l 'Ignoring jobserver' $B/*.log 2>/dev/null | wc -l) 个日志；Jobserver mode detected: $(grep -l 'Jobserver mode detected' $B/*.log 2>/dev/null | wc -l) 个"
  echo "   meson compile 命令: $(grep -h '^\$ meson compile' $B/dep-glib*.log | head -1 | sed 's#/home[^ ]*#…#g')"
  echo "   meson 编译步骤标签: $(awk -F'\t' '$1 ~ /glib|libvips|cgif/ {print $2}' $B/steps.tsv | sort | uniq -c | tr -s ' ' | tr '\n' ',')"
  echo "   fifo 剩余: $(ls .phprt/build/jobserver 2>/dev/null | wc -l)"
done
