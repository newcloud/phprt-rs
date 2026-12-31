#!/bin/bash
# OCI（debian:13）里验证分层并发：先用开发构建的 phprt，再用 scripts/package.sh 打出来的发行包。
# 每次新根目录、新实例，完整重建 php@8.5 --component gd。
set -u
REPO=/home/z/testphp/phprtv3
IMG=docker.m.daocloud.io/library/debian:13
DL=/home/z/testphp/downloads
run() { # <标签> <phprt> [--resources 目录]
  local tag=$1 bin=$2; shift 2
  local R=/home/z/testphp/build/oci-$tag inst=merge-oci-$tag
  "$bin" "$@" buildimages rm-instance "$inst" >/dev/null 2>&1
  rm -rf "$R"; mkdir -p "$R"; cd "$R"
  local s=$(date +%s.%N)
  "$bin" "$@" --download-dir $DL install php@8.5 --component gd --ui plain \
    --image $IMG --instance-name "$inst" > install.out 2>&1
  local rc=$? e=$(date +%s.%N)
  echo "== $tag rc=$rc seconds=$(echo "$e - $s" | bc) $(grep -o '编译完成.*' install.out | tail -1)"
  grep -m1 "编译并安装" install.out
  [ $rc != 0 ] && { tail -8 install.out; return; }
  ./myphp-8.5 -v | head -1
  echo "modules=$(./myphp-8.5 -m | grep -vc '^\[\|^$') gd=$(./myphp-8.5 -m | grep -c '^gd$')"
}
cd $REPO && cargo build -q && run dev /home/z/.cargo/target/debug/phprt --resources $REPO
[ "${1:-}" = dev ] && exit
cd $REPO && scripts/package.sh --output /home/z/testphp/build/oci-dist > /home/z/testphp/build/oci-package.out 2>&1
echo "package rc=$? $(ls /home/z/testphp/build/oci-dist/*.tar.gz 2>/dev/null | xargs -n1 basename)"
rm -rf /home/z/testphp/build/oci-pkgroot; mkdir -p /home/z/testphp/build/oci-pkgroot
tar -C /home/z/testphp/build/oci-pkgroot -xzf /home/z/testphp/build/oci-dist/phprt-*-x86_64-unknown-linux-gnu.tar.gz
B=$(ls -d /home/z/testphp/build/oci-pkgroot/phprt-*/)
ls "$B"
run pkg "$B/phprt"
