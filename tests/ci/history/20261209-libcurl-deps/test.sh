#!/usr/bin/env bash
# 2026-12-09 libcurl 依赖开关 / zlib 声明依赖 / CA 路径的落地验证。
# 需要已缓存全部源码（--offline）；会反复重装 php@8.5 和 php@7.4。
set -euo pipefail
cd "$(dirname "$0")/../../.."

CURL_LOG="build/deps/src/libcurl/curl-8.23.0/config.log"
CURL_H="build/deps/src/libcurl/curl-8.23.0/lib/curl_config.h"

echo "== 1. 默认集合（ssl / nghttp2 / zlib / libidn2）=="
cargo run -q -- install php@8.5 --offline --reinstall
grep -E "^  (SSL|SSH|zlib|GSS-API|IDN|LDAP|LDAPS|PSL|brotli|HTTP2):" "$CURL_LOG"
./myphp-8.5 -r '$c=curl_init("https://curl.se/");curl_setopt($c,CURLOPT_RETURNTRANSFER,1);curl_setopt($c,CURLOPT_TIMEOUT,20);var_dump(curl_exec($c)!==false);'
ldd .phprt/php-8.5*/bin/php | grep -E 'libcurl|libz\.so'

echo "== 2. zlib 负向：显式 [-zlib] 后必须 --without-zlib =="
cargo run -q -- install php@8.5 --offline --reinstall --component 'curl=dep:libcurl[-zlib]'
grep -E '^  zlib:' "$CURL_LOG" | grep -q '(no' || { echo "zlib 没有关掉"; exit 1; }
[ "$(grep -c '^#define HAVE_LIBZ' "$CURL_H")" = 0 ] || { echo "HAVE_LIBZ 还在"; exit 1; }

echo "== 3. full 段全开 =="
cargo run -q -- install php@8.5 --offline --reinstall \
  --component 'curl=dep:libcurl[brotli,libpsl,libssh,ldap,gssapi]'
grep -E "^  (SSH|LDAP|LDAPS|PSL|GSS-API|brotli):" "$CURL_LOG"
./myphp-8.5 -r 'var_dump(curl_version()["version"]);'

echo "== 4. 静态 + 最小闭包：zlib 必须来自树内 zlib-ng =="
cargo run -q -- install php@8.5 --offline --reinstall --static --disable-default-component zlib
readelf -d .phprt/php-8.5*/bin/php | grep NEEDED
strings .phprt/php-8.5*/bin/php | grep 'zlib-ng' | head -1
./myphp-8.5 -r 'var_dump(curl_version()["libz_version"]);'

echo "== 5. 7.88 线（php@7.4）的 full 段 =="
cargo run -q -- install php@7.4 --offline --reinstall \
  --component 'curl=dep:libcurl[brotli,libpsl,libssh,ldap,gssapi]'
grep -E "^  (SSL|SSH|zlib|GSS-API|IDN|LDAP|LDAPS|PSL|HTTP2):" \
  build/deps/src/libcurl/curl-7.88.1/config.log

echo "== 6. CA 不烘死宿主路径 =="
grep -E 'CURL_CA_(BUNDLE|PATH|FALLBACK)' "$CURL_H"
bad=0
for f in .phprt/opt/libcurl-*/lib/libcurl.so.4; do
  [ -e "$f" ] || continue
  if strings "$f" | grep -qE '^/etc/(ssl|pki)'; then
    echo "CA 路径还烘在产物里: $f"
    bad=1
    break
  fi
done
[ "$bad" = 0 ] || exit 1
echo "ok"
