#!/usr/bin/env bash
# 2026-12-23 Debian 13 OCI 构建 PHP 最小镜像 + HTTPS 验证（一次性记录）。
set -euo pipefail
ROOT=${ROOT:-/home/z/testphp/phprtv3}
NET_ROOT=${NET_ROOT:-/home/z/.cache/phprt-debian13-net}
P=${P:-/home/z/.cache/phprt-v3-target/debug/phprt}
SCRIPT="$ROOT/tests/ci/history/20261223-1900-runtime-image-https/net-smoke.php"

"$P" --root "$NET_ROOT" --resources "$ROOT" build php@8.5 --tag php:8.5.13-debian13-net
podman load -i "$NET_ROOT/.phprt/images/php-8.5.13-debian13-net/image.tar"

echo '--- loader ---'
podman run --rm --entrypoint /usr/lib/x86_64-linux-gnu/ld-linux-x86-64.so.2 \
  php:8.5.13-debian13-net --version | head -1

echo '--- modules / cert ---'
podman run --rm php:8.5.13-debian13-net -m | grep -E '^(openssl|curl)$'
podman run --rm php:8.5.13-debian13-net -r \
  'echo ini_get("extension_dir"), "\n"; var_dump(filesize("/opt/php-8.5.13/etc/ssl/cert.pem"));'

echo '--- HTTPS / certificate smoke ---'
podman run --rm --security-opt label=disable -v "$SCRIPT:/net-smoke.php:ro" \
  php:8.5.13-debian13-net /net-smoke.php

echo '--- manifest base ---'
python3 - <<PY
import json
m = json.load(open('$NET_ROOT/.phprt/images/php-8.5.13-debian13-net/manifest.json'))
print('base:', m['base'])
print('files:', len(m['files']))
for f in m['files']:
    if f['source'] == 'base' or 'cert.pem' in f['path']:
        print(f['path'], f['source'], f['sha256'][:12])
PY
