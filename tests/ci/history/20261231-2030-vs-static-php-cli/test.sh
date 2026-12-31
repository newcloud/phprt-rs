#!/bin/bash
# 同一组扩展（my-static-php/craft.yml，只编 cli）：static-php-cli vs phprt，下载缓存都已就绪，只计编译。
D=/home/z/testphp/build/spc-craft
P=/tmp/opencode/phprt-merge
RES=/home/z/testphp/phprtv3
DL=/home/z/testphp/downloads
C="apcu,bcmath,calendar,ctype,curl,dba,dom,exif,gd,iconv,mbstring,mysqli,opcache,openssl,pcntl,pdo,pdo_mysql,pdo_sqlite,phar,posix,readline,redis,session,simplexml,sockets,sodium,sqlite3,tokenizer,xml,xmlreader,xmlwriter,xsl,zip,zlib"
OFF="--disable-default-component gettext --disable-default-component ffi --disable-default-component shmop --disable-default-component sysvmsg --disable-default-component sysvsem --disable-default-component sysvshm"
comp=""; for c in ${C//,/ }; do comp="$comp --component $c"; done
mods() { [ -x "$1" ] && echo "modules=$("$1" -m 2>/dev/null | grep -vc '^\[\|^$') gd=$("$1" -m 2>/dev/null | grep -c '^gd$') redis=$("$1" -m 2>/dev/null | grep -c '^redis$')"; }

echo "== spc craft"
cd $D; rm -rf buildroot source log
s=$(date +%s.%N); ./spc craft > spc.out 2>&1; rc=$?; e=$(date +%s.%N)
echo "rc=$rc seconds=$(echo "$e - $s" | bc) $(mods $D/buildroot/bin/php)"
grep -ciE "downloading|download.*artifact" spc.out | sed 's/^/download-lines=/'

for mode in shared static; do
  R=$D/phprt-$mode; rm -rf $R; mkdir -p $R; cd $R
  extra=""; [ $mode = static ] && extra="--static"
  $P --resources $RES --download-dir $DL install php@8.5 --ui plain $comp $OFF $extra --downloads > dl.out 2>&1
  echo "== phprt $mode (downloads rc=$?)"
  rm -rf .phprt/build .phprt/opt
  s=$(date +%s.%N)
  $P --resources $RES --download-dir $DL install php@8.5 --ui plain $comp $OFF $extra > install.out 2>&1; rc=$?
  e=$(date +%s.%N)
  echo "rc=$rc seconds=$(echo "$e - $s" | bc) $(grep -o '编译完成.*' install.out | tail -1) $(mods "$(ls $R/.phprt/php-8.5.*/bin/php 2>/dev/null | head -1)")"
  [ $rc != 0 ] && tail -5 install.out
done
