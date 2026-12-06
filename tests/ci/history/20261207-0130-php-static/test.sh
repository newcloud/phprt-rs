#!/usr/bin/env bash
# 一次性验证：PHP 8.5 --static 全链路（依赖静态构建 + pkg-config 包装 + PHP 静态链接）。
# 用法：tests/ci/history/20261207-0130-php-static/test.sh [项目根]
# 默认用 /tmp/opencode/phprt-static-test；已装过会走 UpToDate，不会重编。
set -euo pipefail

ROOT=${1:-/tmp/opencode/phprt-static-test}
REPO=$(cd "$(dirname "$0")/../../../.." && pwd)
BIN=${PHPRT_BIN:-$REPO/target/debug/phprt}
[ -x "$BIN" ] || BIN=/home/z/.cargo/target/debug/phprt

pass=0
fail() { echo "FAIL: $*" >&2; pass=1; }
ok() { echo "ok: $*"; }

if [ ! -x "$ROOT/.phprt/php-8.5.13/bin/php" ]; then
  mkdir -p "$ROOT"
  "$BIN" --root "$ROOT" --recipes "$REPO/recipes" \
    --download-dir /home/z/testphp/downloads \
    --build-dir "$ROOT/build" \
    install php@8.5 --static --no-refresh
fi

PHP=$ROOT/.phprt/php-8.5.13/bin/php

# 依赖只应装出 .a，前缀里不能残留 .so。
for dep in openssl libcurl libxml2 sqlite libsodium zlib libzip; do
  dir=$(echo "$ROOT"/.phprt/php-8.5.13/deps/"$dep"-*)
  if compgen -G "$dir/lib/*.a" >/dev/null; then
    ok "$dep 有静态库"
  else
    fail "$dep 没有 .a"
  fi
  if compgen -G "$dir/lib/*.so*" >/dev/null; then
    fail "$dep 前缀里残留 .so"
  fi
done

# 生成的 pkg-config 包装脚本必须存在且可执行。
wrapper=$ROOT/build/build-php@8.5/pkgconfig/pkg-config
[ -x "$wrapper" ] && ok "pkg-config 包装脚本存在" || fail "缺 $wrapper"

# PHP 二进制不应再动态链接这些静态依赖。
ldd "$PHP" > "$ROOT/ldd.txt"
for lib in libssl libcrypto libcurl libxml2 libsqlite3 libsodium libz; do
  grep -q "$lib" "$ROOT/ldd.txt" && fail "PHP 仍动态链接 $lib"
done
ok "PHP 不再动态链接静态依赖"

# 运行与 HTTPS 请求。
"$PHP" -r 'echo OPENSSL_VERSION_TEXT, "\n", curl_version()["version"], "\n";' >/dev/null
"$PHP" -r '$c=curl_init("https://example.com"); curl_setopt($c,CURLOPT_RETURNTRANSFER,1); curl_setopt($c,CURLOPT_NOBODY,1); if (curl_exec($c)===false) exit(1);'
ok "PHP 运行与 HTTPS curl 请求通过"

# state 记录。
python3 - "$ROOT/.phprt/php-8.5/state.json" <<'PY'
import json, sys
d = json.load(open(sys.argv[1]))
assert d["version"] == 5, d["version"]
assert d.get("default_static") is True
for name in ["openssl", "libcurl", "libxml2", "sqlite", "zlib", "libzip"]:
    assert d["deps"][name]["build_type"] == "static", (name, d["deps"][name])
print("ok: state 记录 build_type / default_static")
PY

exit "$pass"
