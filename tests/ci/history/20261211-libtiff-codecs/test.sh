#!/bin/bash
# libtiff 压缩后端 feature 的临时验收脚本（2026-12-11）。
# 在临时根里装最小 PHP 8.6 + gd(tiff)，复用本仓库的 opt 依赖存储。
set -euo pipefail

REPO=/home/z/testphp/phprtv3
SCRATCH=/tmp/opencode/libtiff-verify
OPTDIR=$REPO/.phprt/opt
DOWNLOADS=/home/z/testphp/downloads
PHPRT=(cargo run -q --manifest-path "$REPO/Cargo.toml" --
  --root "$SCRATCH" --opt-dir "$OPTDIR" --download-dir "$DOWNLOADS"
  --recipes "$REPO/recipes")

DISABLE=(
  --sapi cli
  --disable-default-component openssl
  --disable-default-component curl
  --disable-default-component libxml
  --disable-default-component opcache
  --disable-default-component zlib
  --disable-default-component sqlite3
  --disable-default-component pdo_sqlite
  --disable-default-component mysqli
  --disable-default-component pdo_mysql
  --disable-default-component mbstring
  --disable-default-component zip
  --disable-default-component sodium
  --disable-default-component gettext
  --disable-default-component pcntl
  --disable-default-component sockets
  --disable-default-component shmop
  --disable-default-component sysvmsg
  --disable-default-component sysvsem
  --disable-default-component sysvshm
  --disable-default-component ffi
)

mkdir -p "$SCRATCH"

# 1) 默认集合（webp/zstd/lzma/jbig/lerc），shared
"${PHPRT[@]}" install php@8.6 "${DISABLE[@]}" --reinstall \
  --component 'gd=feature:[tiff]'

TIFF=$(ls -dt "$OPTDIR"/libtiff-* | head -1)
grep -E 'Libs.private|Requires.private' "$TIFF/lib/pkgconfig/libtiff-4.pc"
grep -E '_SUPPORT' "$TIFF/include/tiffconf.h"

# 2) 只开 libdeflate，其余后端显式关闭
"${PHPRT[@]}" install php@8.6 "${DISABLE[@]}" --reinstall \
  --component 'gd=feature:[tiff],dep:libtiff[libdeflate,-webp,-zstd,-lzma,-jbig,-lerc]'
TIFF=$(ls -dt "$OPTDIR"/libtiff-* | head -1)
grep -E 'Libs.private|Requires.private' "$TIFF/lib/pkgconfig/libtiff-4.pc"
readelf -d "$TIFF/lib/libtiff.so" | grep NEEDED

# 3) 全默认集合 + --static
"${PHPRT[@]}" install php@8.6 "${DISABLE[@]}" --static --reinstall \
  --component 'gd=feature:[tiff],dep:libtiff[webp,zstd,lzma,jbig,lerc,-libdeflate]'
ldd "$SCRATCH"/.phprt/php-8.6.0/bin/php
"$SCRATCH"/.phprt/php-8.6.0/bin/php -r 'var_dump(extension_loaded("gd"));'
