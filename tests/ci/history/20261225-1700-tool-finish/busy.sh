#!/bin/sh
# 持续运行共享的 patchelf，模拟另一个安装正在改 rpath。
end=$(($(date +%s)+$1))
while [ $(date +%s) -lt $end ]; do /home/z/testphp/build/tools/patchelf-0.19.3/bin/patchelf --version >/dev/null; done
