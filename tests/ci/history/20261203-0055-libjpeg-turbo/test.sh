#!/usr/bin/env bash
# 验证 jpeg 槽改名后的解析层行为：provider-only 槽、bundle 默认、--dep 写法和错误。
# 不下载、不编译；真实构建结果见同目录 note.md。
set -u
REPO=$(cd "$(dirname "$0")/../../../.." && pwd)
cd "$REPO" || exit 1
cargo build -q || exit 1

phprt() {
  cargo run -q -- "$@"
}

fail() {
  echo "FAIL: $*" >&2
  exit 1
}

plan() {
  phprt plan "$@"
}

check_contains() {
  local out=$1 needle=$2
  case "$out" in
    *"$needle"*) ;;
    *) fail "输出里没有「$needle」：\n$out" ;;
  esac
}

check_missing() {
  local out=$1 needle=$2
  case "$out" in
    *"$needle"*) fail "输出里不应出现「$needle」：\n$out" ;;
  esac
}

out=$(plan php@8.5) || fail "plan php@8.5 失败"
check_contains "$out" "dep:jpeg"
check_contains "$out" "package libjpeg-turbo"
check_missing "$out" "jpeg 自动使用唯一可用线"

out=$(plan php@7.4 --component gd) || fail "plan php@7.4 gd 失败"
check_contains "$out" "dep:jpeg"
check_contains "$out" "package libjpeg-turbo"
check_missing "$out" "jpeg 自动使用唯一可用线"

out=$(plan php@8.5 --component imagick) || fail "plan php@8.5 imagick 失败"
check_contains "$out" "dep:jpeg"
check_contains "$out" "package libjpeg-turbo"

for spec in 'jpeg=3.1' 'jpeg=libjpeg-turbo@3.1'; do
  out=$(plan php@8.5 --component 'gd=feature:[jpeg]' --dep "$spec") \
    || fail "--dep $spec 应该成功"
  check_contains "$out" "package libjpeg-turbo"
done

for spec in 'libjpeg-turbo=3.1' 'jpeg=libjpeg-turbo@3.2'; do
  err=$(plan php@8.5 --component 'gd=feature:[jpeg]' --dep "$spec" 2>&1) \
    && fail "--dep $spec 应该报错"
  case "$spec" in
    libjpeg-turbo=*) check_contains "$err" "provider 包" ;;
    jpeg=*) check_contains "$err" "不在 libjpeg-turbo 的 catalog" ;;
  esac
done

out=$(plan php@8.5 --json) || fail "plan --json 失败"
check_contains "$out" "deps/libjpeg-turbo-3.1.4.1"
check_missing "$out" "deps/jpeg-3.1.4.1"

echo "ok"
