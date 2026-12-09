#!/usr/bin/env bash
# 验证 glibc 对 DT_RPATH / DT_RUNPATH 传递性的行为，用于
# docs/plan/DEPENDENCY-LAYOUT.md 第 6 节。
#
# 四个用例：
#   1. 入口 DT_RPATH + 中间库无 rpath  -> 传递依赖应解析（RPATH 传递）
#   2. 入口 DT_RUNPATH                -> 传递依赖应失败（RUNPATH 只对直接依赖）
#   3. 入口 DT_RPATH + 中间库 RUNPATH=/nonexistent -> 传递依赖应失败（父 RPATH 被截断）
#   4. 入口 DT_RPATH + 中间库 RUNPATH 指向正确目录 -> 应全解析（子库 RUNPATH 指对了合法）
set -u
D=$(mktemp -d /tmp/rpath-test-XXXX)
trap 'rm -rf "$D"' EXIT
cd "$D" || exit 1
mkdir -p libs libs_bad libs_ok

cat > z.c <<'EOF'
int z_fn(void){return 42;}
EOF
cat > y.c <<'EOF'
extern int z_fn(void); int y_fn(void){return z_fn();}
EOF
cat > a.c <<'EOF'
extern int y_fn(void); int main(void){return y_fn()==42?0:1;}
EOF

gcc -shared -fPIC z.c -o libs/libzzz.so
# 中间库无 rpath（用例 1/2 共用）
gcc -shared -fPIC y.c -L"$D/libs" -lzzz -o libs/libyyy.so
# 中间库 RUNPATH 指向不存在目录（用例 3）
gcc -shared -fPIC y.c -L"$D/libs" -lzzz -o libs_bad/libyyy.so -Wl,-rpath,/nonexistent
# 中间库 RUNPATH 指向正确目录（用例 4）
gcc -shared -fPIC y.c -L"$D/libs" -lzzz -o libs_ok/libyyy.so -Wl,-rpath,"$D/libs"

# 入口：RPATH（--disable-new-dtags 强制 RPATH）
gcc a.c -L"$D/libs" -lyyy -o a_rpath -Wl,--disable-new-dtags,-rpath,"$D/libs"
# 入口：RUNPATH（默认 new dtags）
gcc a.c -L"$D/libs" -lyyy -o a_runpath -Wl,-rpath,"$D/libs"
# 入口 RPATH 到 libs_bad；链接期用 -rpath-link 找到传递依赖 libzzz
gcc a.c -L"$D/libs_bad" -lyyy -o a_rpath_b_runpath \
    -Wl,--disable-new-dtags,-rpath,"$D/libs_bad" -Wl,-rpath-link,"$D/libs"
# 入口 RPATH 到 libs_ok（只够找到 libyyy，libzzz 靠中间库 RUNPATH）
gcc a.c -L"$D/libs_ok" -lyyy -o a_rpath_ok \
    -Wl,--disable-new-dtags,-rpath,"$D/libs_ok" -Wl,-rpath-link,"$D/libs"

echo "===== dtags ====="
for f in a_rpath a_runpath a_rpath_b_runpath a_rpath_ok libs/libyyy.so libs_bad/libyyy.so libs_ok/libyyy.so; do
  echo "--- $f ---"
  readelf -d "$f" 2>/dev/null | grep -E 'RPATH|RUNPATH|NEEDED|SONAME' | sed 's/^ *//'
done

echo
echo "===== 清空 LD_LIBRARY_PATH 后运行（0=成功）====="
run() {
  local name="$1" bin="$2" out code
  out=$(LD_LIBRARY_PATH= "$bin" 2>&1); code=$?
  echo "[$name] exit=$code"
  [ -n "$out" ] && echo "$out" | sed 's/^/    /'
}
run "1 a_rpath (RPATH)"            ./a_rpath
run "2 a_runpath (RUNPATH)"        ./a_runpath
run "3 a_rpath + b_runpath(bad)"   ./a_rpath_b_runpath
run "4 a_rpath + b_runpath(ok)"    ./a_rpath_ok
