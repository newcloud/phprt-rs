#!/bin/bash
# 验证 protobuf 24.4 + abseil 的 managed 来源：mysqld 的 libprotobuf 和它
# DT_NEEDED 的 libabsl_* 都从 .phprt/opt 解析，tirpc 仍从 opt 解析。
set -u
cd "$(dirname "$0")/../../../.." || exit 1

fail=0
tree=.phprt/greatsql-8.4.4-5
plugin="$tree/lib/plugin/group_replication.so"

echo "== 1. mysqld / mysql --version =="
"$tree/bin/mysqld" --version || fail=1
"$tree/bin/mysql" --version || fail=1

echo "== 2. protoc 版本 =="
# 从 mysqld 实际链接的这份 protobuf 前缀里取 protoc；opt 里可能还留着旧线。
# opt 里的 dep 二进制不带闭包 rpath（和 icu / libde265 一样），跑的时候按
# 构建期的做法补 LD_LIBRARY_PATH。
libs=$(ldd "$tree/bin/mysqld")
pb=$(sed -n 's|.* => \(/.*/\.phprt/opt/libprotobuf-[^/]*\)/lib/.*|\1|p' <<<"$libs" | head -1)
ab=$(sed -n 's|.* => \(/.*/\.phprt/opt/abseil-[^/]*\)/lib/.*|\1|p' <<<"$libs" | head -1)
protoc="${pb:-.phprt/opt/libprotobuf-none}/bin/protoc"
version=$(LD_LIBRARY_PATH="$pb/lib:$ab/lib" "$protoc" --version 2>/dev/null || true)
echo "$protoc: $version"
case "$version" in
  "libprotoc 24.4"*) ;;
  *) echo "FAIL protoc 不是 24.4: $version"; fail=1 ;;
esac

echo "== 3. scheme 往返 =="
out=$(cargo run -q -- scheme greatsql@8.4)
echo "$out"
case "$out" in
  *"libprotobuf=source:managed"*) ;;
  *) echo "FAIL scheme 没带 libprotobuf managed"; fail=1 ;;
esac
case "$out" in
  *"tirpc=source:managed"*) ;;
  *) echo "FAIL scheme 没带 tirpc managed"; fail=1 ;;
esac

echo "== 4. protobuf 24.4 + abseil 来自 opt =="
libs=$(ldd "$tree/bin/mysqld")
line=$(grep 'libprotobuf' <<<"$libs" || true)
case "$line" in
  *"libprotobuf-lite.so.24.4.0"*"/.phprt/opt/libprotobuf-"*) echo "OK  $line" ;;
  *) echo "FAIL libprotobuf: $line"; fail=1 ;;
esac
absl=$(grep -c 'libabsl_.* => .*/.phprt/opt/abseil-' <<<"$libs")
echo "absl 解析到 opt/abseil 的条数: $absl"
if [ "$absl" -lt 30 ]; then
  echo "FAIL absl 条数过少（应和 protobuf 24 的依赖团一致）"
  grep 'libabsl_' <<<"$libs" | head
  fail=1
fi
if grep 'libabsl_' <<<"$libs" | grep -qv '/.phprt/opt/abseil-'; then
  echo "FAIL 有 libabsl 没解析到 opt/abseil"
  grep 'libabsl_' <<<"$libs" | grep -v '/.phprt/opt/abseil-'
  fail=1
fi
# 宿主装着 protobuf 3.19；-lprotobuf 如果没给 -L 就会静默链上它。
if grep -q 'libprotobuf\.so\.30' <<<"$libs"; then
  echo "FAIL mysqld 链到了宿主的 libprotobuf.so.30"
  grep 'libprotobuf\.so\.30' <<<"$libs"
  fail=1
fi

echo "== 5. libtirpc 来自 opt =="
line=$(ldd "$plugin" 2>/dev/null | grep 'libtirpc\.so' || true)
case "$line" in
  *"/.phprt/opt/libtirpc-"*) echo "OK  $line" ;;
  *) echo "FAIL libtirpc: $line"; fail=1 ;;
esac

exit "$fail"
