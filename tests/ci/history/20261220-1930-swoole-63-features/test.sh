#!/usr/bin/env bash
# Swoole 6.3 线 feature 化：依赖、configure 开关、thread 需要 ZTS。
set -euo pipefail
cd "$(dirname "${BASH_SOURCE[0]}")/../../../.."

phprt() { cargo run --quiet -- "$@"; }
fail() { echo "FAIL: $*" >&2; exit 1; }

# 1. 每个 feature 单独可求解，对应依赖和上游开关出现在 plan 里。
for spec in \
  "nghttp2 dep:nghttp2 --with-nghttp2-dir=" \
  "sockets - --enable-sockets" \
  "mysqlnd - --enable-mysqlnd" \
  "sqlite dep:sqlite --enable-swoole-sqlite" \
  "pgsql dep:libpq --enable-swoole-pgsql=" \
  "ssh2 dep:libssh2 --with-swoole-ssh2=" \
  "ftp - --enable-swoole-ftp" \
  "brotli dep:libbrotli --enable-brotli" \
  "zstd dep:libzstd --enable-zstd" \
  "iouring dep:liburing --enable-iouring" \
  "uring-socket dep:liburing --enable-uring-socket" \
  "coro-time - --enable-swoole-coro-time"; do
  read -r feature dep flag <<<"$spec"
  out="/tmp/opencode/swoole-63-$feature.plan"
  phprt plan php@8.5 --component "swoole=version:6.3,feature:[$feature]" >"$out"
  if [ "$dep" != "-" ]; then
    grep -q "${dep#dep:}" "$out" || fail "$feature 缺少 $dep"
  fi
  grep -q -- "$flag" "$out" || fail "$feature 缺少 $flag"
done

# 未选 nghttp2 时不带外部 nghttp2 开关。
if phprt plan php@8.5 --component 'swoole=version:6.3' | grep -q -- '--with-nghttp2-dir='; then
  fail "未选 nghttp2 feature 却传了 --with-nghttp2-dir"
fi

# 2. thread 在 NTS 报错，在 ZTS 通过并带 --enable-swoole-thread。
if phprt plan php@8.5 --component 'swoole=version:6.3,feature:[thread]' >/tmp/opencode/swoole-63-thread-nts.out 2>&1; then
  fail "NTS 不应允许 swoole thread"
fi
grep -q 'thread_safety=zts' /tmp/opencode/swoole-63-thread-nts.out || fail "NTS 报错缺少 thread_safety=zts"
phprt plan php@8.5 --thread-safety zts --component 'swoole=version:6.3,feature:[thread]' | grep -q -- '--enable-swoole-thread'

# 3. 组合全部非 thread feature 可求解。
phprt plan php@8.5 --component 'swoole=version:6.3,feature:[nghttp2,sockets,mysqlnd,sqlite,pgsql,ssh2,ftp,brotli,zstd,iouring,uring-socket,coro-time]' >/dev/null

echo "ALL PASS: swoole 6.3 features"
