#!/usr/bin/env bash
# 验证 --toolchain clang 时依赖与产品使用 llvm binutils 组、Strip 用 llvm-strip。
set -euo pipefail
REPO="$(cd "$(dirname "${BASH_SOURCE[0]}")/../../../.." && pwd)"
cd "$REPO"
cargo test --test compiler_policy
cargo run -- install nginx@1.31 --reset --toolchain clang --no-lto --no-lto-build-environment --ui plain
./.phprt/nginx-1.31.11/sbin/nginx -V 2>&1 | grep 'built by clang'
file ./.phprt/nginx-1.31.11/sbin/nginx | grep stripped
python3 - <<'PY'
import json, glob
s = json.load(open('.phprt/nginx-1.31/state.json'))
assert s['compiler']['binutils'] == 'llvm', s['compiler']
assert s['strip']['product']['tool'] == 'llvm', s['strip']
for path in glob.glob('.phprt/opt/openssl-*/build.json'):
    d = json.load(open(path))
    if d.get('env', {}).get('CC') == 'clang':
        assert d['env']['AR'] == 'llvm-ar' and d['strip']['tool'] == 'llvm', d
        break
else:
    raise SystemExit('没有找到 clang 构建的 openssl build.json')
PY
