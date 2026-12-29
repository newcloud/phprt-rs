#!/bin/sh
# openssl feature:[apps] 的 bin/openssl 在 shared / static 两种 variant 下怎么链接。
# 借 lib:libssh 带出 openssl（当时 lib: 不允许 --dep 根库自己）。
set -u
ROOT=${1:-/home/z/.cache/ossl-apps}
REPO=$(cd "$(dirname "$0")/../../../.." && pwd)
P=${PHPRT:-/home/z/.cargo/target/debug/phprt}
mkdir -p "$ROOT"; cd "$ROOT"
printf 'download_dir = "/home/z/testphp/downloads"\n' > phprt.toml
"$P" --resources "$REPO" install --no-refresh lib:libssh --dep 'openssl=version:3.5,feature:[apps]' --ui plain
"$P" --resources "$REPO" install --no-refresh 'lib:libssh=variant:static' --dep 'openssl=version:3.5,feature:[apps]' --ui plain
for d in .phprt/opt/openssl-*; do readelf -d $d/bin/openssl | grep -E "NEEDED|RPATH"; env -u LD_LIBRARY_PATH ldd $d/bin/openssl; done
