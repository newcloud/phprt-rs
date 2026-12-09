#!/usr/bin/env bash
# 只读检查一个已安装产品的运行时布局（product-local / shared-opt 都适用）。
#
#   ./check.sh <安装树目录> [lib_dir]
#
# 例：./check.sh .phprt/nginx-1.29.8 lib/phprt
#
# 检查项：
#   - 入口产物（bin/*、sbin/*、modules/*.so、lib/php/extensions/*/*.so）的 RPATH；
#   - lib_dir 里的 SONAME 软链是否都有真实目标；
#   - 清空 LD_LIBRARY_PATH 后 ldd 是否还有 not found。
set -u
tree=${1:?用法: check.sh <安装树目录> [lib_dir]}
lib_dir=${2:-lib/phprt}
fail=0

entry() {
    local root=$1
    [ -d "$root/bin" ] && find "$root/bin" -maxdepth 1 -type f
    [ -d "$root/sbin" ] && find "$root/sbin" -maxdepth 1 -type f
    [ -d "$root/modules" ] && find "$root/modules" -maxdepth 1 -name '*.so'
    [ -d "$root/lib/php/extensions" ] && find "$root/lib/php/extensions" -name '*.so'
}

echo "== 入口产物 RPATH =="
while IFS= read -r file; do
    [ -z "$file" ] && continue
    readelf -h "$file" >/dev/null 2>&1 || continue
    rpath=$(readelf -d "$file" 2>/dev/null | grep -E 'RPATH|RUNPATH' || true)
    echo "$file: ${rpath:-（无 rpath）}"
done < <(entry "$tree")

echo
echo "== $lib_dir 软链完整性 =="
flat="$tree/$lib_dir"
if [ -d "$flat" ]; then
    while IFS= read -r file; do
        [ -L "$file" ] || continue
        if [ ! -e "$file" ]; then
            echo "断链: $file"
            fail=1
        fi
    done < <(find "$flat" -maxdepth 1 -type l)
    [ "$fail" = 0 ] && echo "全部软链可解析"
else
    echo "（不存在，shared-opt 下这是预期结果）"
fi

echo
echo "== ldd（清空 LD_LIBRARY_PATH）=="
missing=0
while IFS= read -r file; do
    [ -z "$file" ] && continue
    readelf -h "$file" >/dev/null 2>&1 || continue
    out=$(LD_LIBRARY_PATH= ldd "$file" 2>&1)
    echo "$out" | grep -q "not a dynamic executable\|不是动态可执行文件" && continue
    if echo "$out" | grep -q "not found"; then
        echo "--- $file"
        echo "$out" | grep "not found"
        missing=1
        fail=1
    fi
done < <(entry "$tree")
[ "$missing" = 0 ] && echo "没有 not found"

exit "$fail"
