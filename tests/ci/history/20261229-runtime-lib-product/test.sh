#!/bin/sh
# --runtime-lib 和产品一起装：product-local / shared-opt、add / remove、show / scheme、dlopen。
set -u
REPO=$(cd "$(dirname "$0")/../../../.." && pwd)
P=${PHPRT:-/home/z/.cargo/target/debug/phprt}
export PATH=$HOME/.cargo/bin:$HOME/.local/bin:$PATH
run() { "$P" --resources "$REPO" "$@" --ui plain; }
dl() {  # $1 = rpath 目录
  printf '#include <dlfcn.h>\n#include <stdio.h>\nint main(){void*h=dlopen("libvips.so.42",RTLD_NOW);if(!h){puts(dlerror());return 1;}int(*i)(const char*)=dlsym(h,"vips_init");const char*(*v)(void)=dlsym(h,"vips_version_string");i("x");puts(v());return 0;}\n' > /tmp/opencode/dl.c
  gcc -o /tmp/opencode/dl /tmp/opencode/dl.c -Wl,--disable-new-dtags,-rpath,"$1" && /tmp/opencode/dl
}
B=/home/z/.cache/rtl-b; mkdir -p $B; cd $B
printf 'download_dir = "/home/z/testphp/downloads"\n' > phprt.toml
run install --no-refresh php@8.5 --sapi cli --disable-default-component all --runtime-lib libvips@8.19
ls .phprt/php-8.5.14/lib/phprt; dl "$PWD/.phprt/php-8.5.14/lib/phprt"
"$P" --resources "$REPO" scheme php@8.5
run install --no-refresh php@8.5                                  # 预期：已安装、没有改动
run remove --no-refresh php@8.5 --runtime-lib libvips; ls .phprt/php-8.5.14/lib/phprt   # 预期：空
run add --no-refresh php@8.5 --runtime-lib lmdb@0.9; ls .phprt/php-8.5.14/lib/phprt     # 预期：liblmdb.so
"$P" --resources "$REPO" show php@8.5 | tail -2
S=/home/z/.cache/rtl-so; mkdir -p $S; cd $S
printf 'download_dir = "/home/z/testphp/downloads"\ndependency_layout = "shared-opt"\n' > phprt.toml
run install --no-refresh php@8.5 --sapi cli --disable-default-component all --static --runtime-lib libvips@8.19
readelf -d .phprt/php-8.5.14/bin/php | grep -E "RPATH|NEEDED"
dl "$(readelf -d .phprt/php-8.5.14/bin/php | sed -n 's/.*rpath: \[\(.*\)\]/\1/p')"
"$P" --resources "$REPO" show php@8.5 | tail -2
run remove --no-refresh php@8.5 --runtime-lib libvips           # 预期：注意 shared-opt 只更新方案
