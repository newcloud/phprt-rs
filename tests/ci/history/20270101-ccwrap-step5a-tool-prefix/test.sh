#!/bin/bash
# 第 5 步（工具目录按签名分）：FrankenPHP 完整重建，go（预编译）→ xcaddy（用 go 构建）两个 store 工具。
P=${1:-/home/z/.cargo/target/debug/phprt}; RES=/home/z/testphp/phprtv3; DL=/home/z/testphp/downloads
R=/home/z/testphp/build/cw5-franken; rm -rf $R; mkdir -p $R; cd $R
s=$(date +%s); $P --resources $RES --download-dir $DL install php-zts-embed@8.6 --ui plain > php.out 2>&1
echo "php rc=$? $(( $(date +%s)-s ))s"
T=$(ls -d .phprt/php-zts-embed-8.6.*/ | head -1)
s=$(date +%s); $P --resources $RES --download-dir $DL install frankenphp@1.14 --php-path=$T --ui plain > fp.out 2>&1
echo "frankenphp rc=$? $(( $(date +%s)-s ))s $(grep -o '编译完成.*' fp.out | tail -1)"
ls .phprt/build/tools
for d in .phprt/build/tools/*-*/; do echo "$d $(cut -c1-8 $d/.phprt-installed 2>/dev/null)"; done
F=$(find .phprt -name frankenphp -type f -perm -u+x | head -1); echo "bin=$F"
