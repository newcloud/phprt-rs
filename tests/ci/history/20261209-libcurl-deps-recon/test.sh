#!/usr/bin/env bash
# 2026-12-09 libcurl 依赖开关 / CA 路径的核对脚本（只读，不改任何构建）。
# 需要：Fedora 源码包已解压到 $SRC，curl 7.88.1 / 8.23.0 tarball 在 $DL。
set -euo pipefail

SRC="${SRC:-/home/z/testphp/source/curl-8.15.0-12.fc43.src}"
DL="${DL:-/home/z/testphp/downloads/libcurl}"
WORK="${WORK:-/tmp/opencode/recon}"

echo "== 1. Fedora spec 的 configure 段 =="
sed -n '332,400p' "$SRC/curl.spec"

echo "== 2. 7.88 / 8.23 的选项名 =="
for v in 7.88.1 8.23.0; do
  d="$WORK/curl-$v"
  rm -rf "$d"; mkdir -p "$d"
  tar xf "$DL/curl-$v.tar.xz" -C "$d" --strip-components=1
  echo "--- $v"
  (cd "$d" && ./configure --help 2>/dev/null | grep -E \
    'zlib|brotli|zstd|libpsl|libssh|gssapi|ldap|libidn|ca-bundle|ca-path|ca-fallback')
done

echo "== 3. 7.88 上 --with-libpsl=PATH / --with-ldap=PATH 的真实行为 =="
cd "$WORK" && rm -rf c7test && mkdir c7test && cd c7test
../curl-7.88.1/configure --without-ssl --disable-shared \
  --with-libpsl=/tmp/nope --with-ldap=/tmp/nope -q 2>&1 \
  | grep -iE 'unrecognized|libpsl' || true

echo "== 4. 现有产物烘死的 CA 路径 =="
grep -n 'default CA cert bundle' -A3 \
  /home/z/testphp/build/deps/src/libcurl/curl-8.23.0/config.log || true
grep -n 'CURL_CA_BUNDLE\|CURL_CA_PATH' \
  /home/z/testphp/build/deps/src/libcurl/curl-8.23.0/lib/curl_config.h || true
for f in /home/z/testphp/phprtv3/.phprt/opt/libcurl-*/lib/libcurl.so.4.*; do
  strings "$f" | grep -E '^/etc/(ssl|pki)' | sort -u || true
done

echo "== 5. zlib 是从构建机捡的 =="
grep -n 'ac_cv_header_zlib_h\|ZLIB_LIBS' \
  /home/z/testphp/build/deps/src/libcurl/curl-8.23.0/config.log | head -5 || true

echo "== 6. PHP ini 的 \${VAR} 展开与 CA 指向 =="
cd /home/z/testphp/phprtv3
printf '[PHP]\ninclude_path = ${MY_TEST_VAR}/lib\n' > /tmp/opencode/recon/t2.ini
MY_TEST_VAR=/tmp/abc ./myphp-8.6 -n -c /tmp/opencode/recon/t2.ini \
  -r 'var_dump(ini_get("include_path"));'
./myphp-8.6 -r 'var_dump(ini_get("curl.cainfo"), getenv("SSL_CERT_FILE"));'
env -u SSL_CERT_FILE PHPRC=.phprt/php-8.6.0/etc/php.ini \
  PHP_INI_SCAN_DIR=.phprt/php-8.6.0/etc/conf.d \
  .phprt/php-8.6.0/bin/php -r 'var_dump(ini_get("curl.cainfo"));'
