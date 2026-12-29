#!/bin/bash
# 构建矩阵：同一份 php@8.5 + ffi + gd + libvips，只改编译器 / LTO / 静态。
P="/home/z/.cargo/target/debug/phprt --resources /home/z/testphp/phprtv3"
B="php@8.5 --component ffi --component gd --runtime-lib libvips@8.19 --no-refresh --ui plain"
r(){ d=$1; shift; (cd $d && $P install "$@" > log-install 2>&1; echo "$d exit $?" >> ../summary.txt); }
printf "gcc-nolto exit 0\ngcc-lto exit 0\nclang-nolto exit 0\nclang-lto exit 0\n" > summary.txt
#r gcc-nolto   $B --no-lto --no-lto-build-environment
#r gcc-lto     $B --lto --lto-build-environment
#r clang-nolto $B --platform-bundle fedora43clang --no-lto --no-lto-build-environment
#r clang-lto   $B --platform-bundle fedora43clang --lto --lto-build-environment
# --static：bin/php 静态；和 libvips 共用的 libffi / pcre2 / zlib 必须 shared（不加 gd，gd 的依赖都和 libvips 共用）
r gcc-lto-static php@8.5 --component ffi --runtime-lib libvips@8.19=deps-variant:static --static --lto --lto-build-environment --dep libffi=variant:shared --dep pcre2=variant:shared --dep zlib=variant:shared --disable-default-component zip --no-refresh --ui plain
echo DONE >> summary.txt
