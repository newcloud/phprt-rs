#!/bin/sh
# --type=runtime-lib 单独构建依赖库的实测：版本来源、--static 意图、安装后检查。
# 用法：sh test.sh [项目根，默认 /home/z/.cache/libtest-a]
set -u
ROOT=${1:-/home/z/.cache/rtl-a}
REPO=$(cd "$(dirname "$0")/../../../.." && pwd)
P=${PHPRT:-/home/z/.cargo/target/debug/phprt}
export PATH=$HOME/.cargo/bin:$HOME/.local/bin:$PATH
mkdir -p "$ROOT"
[ -f "$ROOT/phprt.toml" ] || printf 'download_dir = "/home/z/testphp/downloads"\n' > "$ROOT/phprt.toml"
cd "$ROOT"
run() { echo "== $*"; "$P" --resources "$REPO" "$@" --ui plain 2>&1 | sed -n '/安装后检查/,$p;/^error/p'; }
"$P" --resources "$REPO" plan --type=runtime-lib lmdb 2>&1 | tail -1   # 预期报错：Platform 无 lmdb 主线
run install --no-refresh --type=runtime-lib lmdb@0.9                  # 预期通过
run install --no-refresh --type=runtime-lib lmdb@1.0                  # 预期检查 1 失败（无 RPATH）
run install --no-refresh --type=runtime-lib libtirpc@1.3
run install --no-refresh --type=runtime-lib zstd --static             # Platform 主线 1.6
run install --no-refresh --type=runtime-lib openssl@3.5 --static --dep 'openssl=variant:shared,feature:[apps]'
run install --no-refresh --type=runtime-lib lmdb@0.9 --lto --strip    # 根库用产品作用域
