#!/bin/bash
# 一次性可行性验证（2026-12-27）：nginx 1.31.11 能否用 --add-dynamic-module
# 编出 geoip2 3.4 与 naxsi master(a59462b)。
#
# 结论：两者都通过；见 note.md。
set -u
O=/home/z/testphp/phprtv3/.phprt/opt
MM=$O/libmaxminddb-1.14.1-8f5409a9          # shared 变体（static 变体没有 .so）
SRC=/tmp/opencode/ngx-src/nginx-1.31.11     # 解压自 downloads/nginx/nginx-1.31.11.tar.gz
CC_OPT="-I$O/openssl-3.5.10-cbdc1f2c/include -I$O/pcre2-10.49-b0fc387f/include -I$O/zlib-ng-compat-2.3.3-31133cc1/include"
LD_OPT="-L$O/openssl-3.5.10-cbdc1f2c/lib -L$O/pcre2-10.49-b0fc387f/lib -L$O/zlib-ng-compat-2.3.3-31133cc1/lib"

build() {
  local name=$1 mod=$2
  local dir=/tmp/opencode/build-$name
  rm -rf "$dir"
  cp -r "$SRC" "$dir" || return 1
  cd "$dir" || return 1
  echo "== $name configure =="
  ./configure --prefix=/tmp/opencode/p-$name \
    --with-cc-opt="$CC_OPT" --with-ld-opt="$LD_OPT" \
    --add-dynamic-module="$mod" > conf.log 2>&1
  local rc=$?
  echo "configure rc=$rc"
  [ $rc -ne 0 ] && tail -20 conf.log && return 1
  echo "== $name make modules =="
  make modules -j4 > make.log 2>&1
  rc=$?
  echo "make rc=$rc"
  [ $rc -ne 0 ] && grep -E 'error:|Error' make.log | head -20 && return 1
  ls -la objs/*.so 2>/dev/null
}

export CPATH="$MM/include" LIBRARY_PATH="$MM/lib"
build geoip2 /tmp/opencode/mods/ngx_http_geoip2_module-3.4
unset CPATH LIBRARY_PATH
build naxsi /tmp/opencode/mods/naxsi-master/naxsi_src
