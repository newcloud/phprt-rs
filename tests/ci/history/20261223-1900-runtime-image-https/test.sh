#!/usr/bin/env bash
# 2026-12-23 最小运行镜像 HTTPS / CA 证书读取验证（一次性记录）。
set -euo pipefail
ROOT=${ROOT:-/home/z/testphp/phprtv3}
NET_ROOT=${NET_ROOT:-/home/z/.cache/phprt-net-test}
P=${P:-/home/z/.cache/phprt-v3-target/debug/phprt}
SCRIPT="$ROOT/tests/ci/history/20261223-1900-runtime-image-https/net-smoke.php"

"$P" --root "$NET_ROOT" --resources "$ROOT" build php@8.5 --tag php:8.5.13-net
podman load -i "$NET_ROOT/.phprt/images/php-8.5.13-net/image.tar"

echo '--- modules ---'
podman run --rm php:8.5.13-net -m | grep -E '^(openssl|curl)$'
echo '--- default network ---'
podman run --rm --security-opt label=disable -v "$SCRIPT:/net-smoke.php:ro" \
  php:8.5.13-net /net-smoke.php
echo '--- host network ---'
podman run --rm --network host --security-opt label=disable -v "$SCRIPT:/net-smoke.php:ro" \
  php:8.5.13-net /net-smoke.php

echo '--- manifest cert / openssl / curl files ---'
python3 - <<PY
import json
m = json.load(open('$NET_ROOT/.phprt/images/php-8.5.13-net/manifest.json'))
for f in m['files']:
    p = f['path']
    if any(x in p for x in ('cert.pem', 'openssl', 'curl', 'libssl', 'libcrypto', 'ca-cert')):
        print(p, f['source'], f['sha256'][:12], ','.join(f['needed_by']))
PY
