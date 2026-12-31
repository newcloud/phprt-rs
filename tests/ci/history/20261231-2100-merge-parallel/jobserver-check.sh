#!/bin/bash
# 构建期间每秒采样：make 进程环境里有没有 --jobserver-auth；整机同时在跑的编译器进程数。
# 用法：jobserver-check.sh <输出文件>（后台跑，构建结束后 kill）
out=$1; : > "$out"
while true; do
  makes=0; auth=0
  for p in $(pgrep -x make; pgrep -x gmake; pgrep -x ninja); do
    makes=$((makes+1))
    tr '\0' '\n' < /proc/$p/environ 2>/dev/null | grep -q -- '--jobserver-auth' && auth=$((auth+1))
  done
  cc=$(pgrep -cx 'cc1|cc1plus|lto1|rustc|ld|ld.bfd|ld.lld|collect2' 2>/dev/null)
  echo "$(date +%s) makes=$makes auth=$auth cc=$cc" >> "$out"
  sleep 1
done
