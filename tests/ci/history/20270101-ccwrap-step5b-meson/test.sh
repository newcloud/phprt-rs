#!/bin/bash
# 第 5 步：meson 节点两条路径，同一根目录先后跑。
# ① 默认（Platform Bundle 不写 [toolchain.ccwrap]）：走 wrapper，用带 keep_rpath 的自建 meson。
# ② 复制一份资源目录，Platform Bundle 加 [toolchain.ccwrap] enabled = false：走环境变量，
#    用不带补丁的 meson（宿主优先）。
P=${1:-/home/z/.cargo/target/debug/phprt}; RES=/home/z/testphp/phprtv3; DL=/home/z/testphp/downloads
R=/home/z/testphp/build/cw5-meson; rm -rf $R; mkdir -p $R; cd $R
ENVRES=$R/res-env; mkdir -p $ENVRES; ln -s $RES/packages $ENVRES/packages; cp -r $RES/bundles $ENVRES/bundles
sed -i 's/^\[toolchain.lto\]/[toolchain.ccwrap]\nenabled = false\n\n[toolchain.lto]/' $ENVRES/bundles/platform/fedora43.toml
run() { # 标签 资源目录
  local tag=$1 res=$2
  for spec in cgif@0.5 glib@2.86; do
    n=${spec%@*}
    strace -f -qq -e trace=execve -e signal=none -o $R/$tag-$n.strace "$P" --resources $res --download-dir $DL \
      install --type=runtime-lib $spec --lib-variant shared --ui plain > $R/$tag-$n.out 2>&1
    rc=$?
    so=$(grep -oE "/[^ ]*/opt/$n[^ /]*" $R/$tag-$n.out | tail -1)
    so=$(find "$so" -name "lib*.so.*" -type f | sort | head -1)
    wrap=$(grep -c 'ccwrap/gcc/gcc".* = 0$' $R/$tag-$n.strace)
    meson=$(grep -oE 'execve\("[^"]*/meson"' $R/$tag-$n.strace | sort -u | sed 's/execve("//; s/"$//' | tr '\n' ' ')
    echo "== $tag $n rc=$rc wrapper=$wrap meson=$meson"
    echo "   $(basename "$so"): $(readelf -d "$so" | grep -oE '(RPATH|RUNPATH).*')"
    grep -h "注意" $R/$tag-$n.out | head -2
  done
}
run wrapper $RES
run env $ENVRES
echo "tools: $(ls .phprt/build/tools | tr '\n' ' ')"
for d in .phprt/build/tools/meson-*/; do echo "$d patched=$(grep -c 'phprt: rpath' $d/lib/meson/mesonbuild/scripts/depfixer.py)"; done
