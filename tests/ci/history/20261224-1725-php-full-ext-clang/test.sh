#!/usr/bin/env bash
# 验证 Clang 下 PHP 8.5 full-ext 静态安装：GCC 专用告警参数和 opentelemetry -Werror 的适配。
set -euo pipefail
REPO="$(cd "$(dirname "${BASH_SOURCE[0]}")/../../../.." && pwd)"
cd "$REPO"
cargo run -- install php-full-ext@8.5 --static --reset --sapi cli \
    --toolchain clang --no-lto --no-lto-build-environment
./.phprt/php-full-ext-8.5.14/bin/php -v
./.phprt/php-full-ext-8.5.14/bin/php -m | grep -E '^(fastchart|mongodb|opentelemetry|parallel|swoole|uuid)$'
python3 - <<'PY'
import json
s = json.load(open('.phprt/php-full-ext-8.5/state.json'))
assert s['compiler']['family'] == 'clang', s.get('compiler')
PY
