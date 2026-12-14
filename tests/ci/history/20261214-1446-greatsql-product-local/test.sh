#!/bin/bash
# 验证 dependency_layout = product-local 下的 GreatSQL 安装：依赖库复制进
# <tree>/lib/phprt，mysqld / 插件的 rpath 用 $ORIGIN 相对路径解析，不指向 opt。
set -u
cd "$(dirname "$0")/../../../.." || exit 1

fail=0
tree=.phprt/greatsql-8.4.4-5
plugin="$tree/lib/plugin/group_replication.so"

# ldd 打出来的是 `bin/../lib/phprt/...` 这种带 .. 的路径，统一取真实路径再比。
resolve() {
  local path=$1
  realpath -ms "$path"
}

echo "== 1. mysqld --version =="
"$tree/bin/mysqld" --version || fail=1

echo "== 2. lib/phprt 收的库 =="
for lib in libprotobuf-lite.so.24.4.0 libabsl_base.so.2308.0.0 libtirpc.so.3; do
  if [ -e "$tree/lib/phprt/$lib" ]; then
    echo "OK  lib/phprt/$lib"
  else
    echo "FAIL 缺 lib/phprt/$lib"; fail=1
  fi
done
echo "lib/phprt 文件数: $(ls "$tree/lib/phprt" | wc -l)"
absl_real=$(find "$tree/lib/phprt" -maxdepth 1 -type f -name 'libabsl_*.so.*' | wc -l)
echo "lib/phprt 的 absl 真实文件数: $absl_real"
if [ "$absl_real" -lt 80 ]; then
  echo "FAIL absl 真实文件数过少（abseil 20230802.1 应装 85 个）"; fail=1
fi

echo "== 3. rpath 是 \$ORIGIN 相对路径 =="
for elf in "$tree/bin/mysqld" "$plugin"; do
  rpath=$(readelf -d "$elf" | sed -n 's/.*(RPATH).*\[\(.*\)\]/\1/p')
  echo "$elf: ${rpath:-无}"
  case "$rpath" in
    *"$PWD"*) echo "FAIL rpath 含绝对路径"; fail=1 ;;
    *'$ORIGIN'*) ;;
    *) echo "FAIL rpath 不是 \$ORIGIN"; fail=1 ;;
  esac
done

echo "== 4. ldd 全部落在 lib/phprt =="
libs=$(ldd "$tree/bin/mysqld")
expected=$(resolve "$tree/lib/phprt")
line=$(grep 'libprotobuf-lite\.so' <<<"$libs" || true)
target=$(sed -n 's/.* => \([^ ]*\).*/\1/p' <<<"$line")
case "$(resolve "${target:-/nonexistent}")" in
  "$expected"/libprotobuf-lite.so.24.4.0) echo "OK  $line" ;;
  *) echo "FAIL libprotobuf: $line"; fail=1 ;;
esac
absl=$(grep -c 'libabsl_.* => .*/lib/phprt/' <<<"$libs")
echo "absl 条数: $absl"
if [ "$absl" -lt 30 ]; then
  echo "FAIL absl 条数过少"
  grep 'libabsl_' <<<"$libs" | head
  fail=1
fi
for target in $(sed -n 's/.* => \([^ ]*\).*/\1/p' <<<"$libs"); do
  real=$(resolve "$target")
  case "$real" in
    "$expected"/*) ;;
    /lib64/*|/lib/*|/usr/lib64/*|/usr/lib/*) ;;
    "$(resolve "$tree/lib/private")"/*) ;;  # OpenSSL 由产品自管
    *) echo "FAIL 解析到预期外目录: $real"; fail=1 ;;
  esac
done

echo "== 5. 插件 libtirpc 也从 lib/phprt 解析 =="
line=$(ldd "$plugin" 2>/dev/null | grep 'libtirpc\.so' || true)
target=$(sed -n 's/.* => \([^ ]*\).*/\1/p' <<<"$line")
case "$(resolve "${target:-/nonexistent}")" in
  "$expected"/libtirpc.so.3) echo "OK  $line" ;;
  *) echo "FAIL libtirpc: $line"; fail=1 ;;
esac

exit "$fail"
