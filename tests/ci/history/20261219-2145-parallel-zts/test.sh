#!/usr/bin/env bash
# 一次性验证：parallel 只支持 ZTS 的组件约束与 php-zts-embed 真实构建/加载。
set -euo pipefail
cd "$(dirname "${BASH_SOURCE[0]}")/../../../.."

phprt() { cargo run --quiet -- "$@"; }
fail() { echo "FAIL: $*" >&2; exit 1; }

# NTS 默认 bundle：求解阶段直接报错，且不改写 state。
state=".phprt/php-8.6/state.json"
before=""
if [[ -f "$state" ]]; then before="$(sha256sum "$state")"; fi
if phprt plan php@8.6 --component parallel >/tmp/opencode/parallel-plan.out 2>/tmp/opencode/parallel-plan.err; then
  fail "NTS 下 plan parallel 应该失败"
fi
grep -q 'error\[parallel-zts\]' /tmp/opencode/parallel-plan.err || fail "缺少 error[parallel-zts]"
grep -q 'nts' /tmp/opencode/parallel-plan.err || fail "错误里缺少当前线程模型 nts"
grep -q 'zts' /tmp/opencode/parallel-plan.err || fail "错误里缺少出路 zts"
if phprt add php@8.6 parallel --no-refresh >/tmp/opencode/parallel-add.out 2>/tmp/opencode/parallel-add.err; then
  fail "NTS 下 add parallel 应该失败"
fi
grep -q 'error\[parallel-zts\]' /tmp/opencode/parallel-add.err || fail "add 缺少 error[parallel-zts]"
if [[ -n "$before" ]]; then
  after="$(sha256sum "$state")"
  [[ "$before" == "$after" ]] || fail "add 失败后 state 发生变化"
fi

# ZTS：显式 --thread-safety 与 php-zts-embed 默认值都能求解。
phprt plan php@8.6 --thread-safety zts --component parallel >/tmp/opencode/parallel-zts.out
grep -q -- '--enable-zts' /tmp/opencode/parallel-zts.out || fail "缺少 --enable-zts"
grep -q -- '--enable-parallel' /tmp/opencode/parallel-zts.out || fail "缺少 --enable-parallel"
grep -q '\[parallel-zts\]' /tmp/opencode/parallel-zts.out || fail "plan constraints 缺少规则 id"
grep -q 'thread_safety:nts' /tmp/opencode/parallel-zts.out || fail "plan constraints 缺少 thread_safety"
phprt plan php-zts-embed@8.6 --component parallel >/tmp/opencode/parallel-zts-embed.out
grep -q -- '--enable-zts' /tmp/opencode/parallel-zts-embed.out || fail "zts-embed 缺少 --enable-zts"

# 真实构建（已安装时是增量 no-op）并执行 parallel runtime。
phprt add php-zts-embed@8.6 parallel --offline >/tmp/opencode/parallel-add-zts.out
./myphp-zts-8.6 -m | grep -qx parallel || fail "myphp-zts-8.6 -m 缺少 parallel"
./myphp-zts-8.6 -r '
  if (!ZEND_THREAD_SAFE || !extension_loaded("parallel") || !class_exists("Parallel\\Runtime")) {
      fwrite(STDERR, "parallel extension/ZTS check failed\n");
      exit(1);
  }
  $runtime = new Parallel\Runtime();
  $future = $runtime->run(function () { return 40 + 2; });
  if ($future->value() !== 42) {
      fwrite(STDERR, "parallel runtime result mismatch\n");
      exit(1);
  }
  $runtime->close();
  echo PHP_VERSION, " ZTS parallel OK\n";
'
