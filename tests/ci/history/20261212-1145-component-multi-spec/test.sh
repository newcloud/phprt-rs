#!/bin/bash
# `--component` 一个参数里用 `;` 写多个组件，结果与重复传参一致；add 仍然只加一个。
# 只看 plan，不构建。
set -u
cd "$(dirname "$0")/../../../.." || exit 1

fail=0

run() { cargo run -q -- "$@"; }

echo "== 1. 单参数多组件 vs 重复参数 =="
run plan php@8.5 --component 'curl=mode:shared;gd=feature:[jpeg,webp]' > /tmp/opencode/multi_a.txt 2>&1
run plan php@8.5 --component 'curl=mode:shared' --component 'gd=feature:[jpeg,webp]' > /tmp/opencode/multi_b.txt 2>&1
if diff -u /tmp/opencode/multi_a.txt /tmp/opencode/multi_b.txt; then
  echo "OK 输出一致"
else
  echo "FAIL 输出不一致"
  fail=1
fi

echo "== 2. 组件带版本线也能写在同一条里 =="
if run plan php@8.5 --component 'swoole=version:6.2;gd=feature:[jpeg]' | grep -q 'component:swoole'; then
  echo "OK"
else
  echo "FAIL"
  fail=1
fi

echo "== 3. add 仍然只加一个组件 =="
out=$(run add php@8.5 'swoole=mode:shared;openssl=mode:shared' 2>&1)
if grep -q '一次只能指定一个组件' <<<"$out"; then
  echo "OK $out"
else
  echo "FAIL $out"
  fail=1
fi

exit "$fail"
