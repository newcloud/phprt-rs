#!/usr/bin/env bash
set -euo pipefail
ROOT=/tmp/opencode/php-lto-test
REPO=/home/z/testphp/phprtv3
mkdir -p "$ROOT"
cat > "$ROOT/phprt.toml" <<'TOML'
resources = "/home/z/testphp/phprtv3"
local_build_dir = "/home/z/testphp/build"
opt_dir = "/home/z/testphp/phprtv3/.phprt/opt"
download_dir = "/home/z/testphp/downloads"
enable_github_proxy_download = "enable"
goproxy_enable = "enable"
goproxy = "https://goproxy.cn,direct"
dependency_layout = "product-local"
TOML
cd "$REPO"
for v in 7.4 8.4 8.5 8.6; do
  cargo run --quiet -- --root "$ROOT" --parallel 16 install "php@$v" \
    --lto --sapi cli --disable-default-component all --offline
  tree=$(ls -d "$ROOT"/.phprt/php-"$v".* | head -1)
  "$tree/bin/php" -v
  ! readelf -S "$tree/bin/php" | grep -q '\.gnu\.lto'
done
