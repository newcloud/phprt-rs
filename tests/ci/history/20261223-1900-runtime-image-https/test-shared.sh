#!/usr/bin/env bash
# 2026-12-23 最小运行镜像共享模式 openssl.so / curl.so 验证（一次性记录）。
set -euo pipefail
ROOT=${ROOT:-/home/z/testphp/phprtv3}
NET_ROOT=${NET_ROOT:-/home/z/.cache/phprt-net-shared}
P=${P:-/home/z/.cache/phprt-v3-target/debug/phprt}
SCRIPT="$ROOT/tests/ci/history/20261223-1900-runtime-image-https/net-smoke.php"

"$P" --root "$NET_ROOT" --resources "$ROOT" build php@8.5 --tag php:8.5.13-net-shared
podman load -i "$NET_ROOT/.phprt/images/php-8.5.13-net-shared/image.tar"

echo '--- modules ---'
podman run --rm php:8.5.13-net-shared -m | grep -E '^(openssl|curl)$'
echo '--- ini / extension_dir ---'
podman run --rm php:8.5.13-net-shared -r \
  'echo ini_get("extension_dir"), "\n", php_ini_scanned_files();'
echo '--- HTTPS / certificate smoke ---'
podman run --rm --security-opt label=disable -v "$SCRIPT:/net-smoke.php:ro" \
  php:8.5.13-net-shared /net-smoke.php

echo '--- shared extension manifest files ---'
python3 - <<PY
import json
m = json.load(open('$NET_ROOT/.phprt/images/php-8.5.13-net-shared/manifest.json'))
for f in m['files']:
    p = f['path']
    if any(x in p for x in ('openssl.so', 'curl.so', '20-openssl.ini', '20-curl.ini', 'libssl', 'libcrypto', 'libcurl', 'cert.pem')):
        print(p, f['source'], f['sha256'][:12], ','.join(f['needed_by']))
PY
