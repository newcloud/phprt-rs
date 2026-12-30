#!/usr/bin/env bash
# --toolchain clang 默认用 lld（不写 --linker）：Fedora 43 OCI 构建镜像里
# 自动装 lld，静态 + ZTS + Clang ThinLTO 编 php-full-ext@8.5，且 PHP 源码不关 ZEND_ASSUME。
# 用法：tests/ci/history/20261230-1230-clang-lld-oci/test.sh
set -euo pipefail

REPO="$(cd "$(dirname "${BASH_SOURCE[0]}")/../../../.." && pwd)"
BIN="${BIN:-$(cargo metadata --no-deps --format-version 1 --manifest-path "$REPO/Cargo.toml" \
    | sed -n 's/.*"target_directory":"\([^"]*\)".*/\1/p')/release/phprt}"
DOWNLOADS="${DOWNLOADS:-/home/z/testphp/downloads}"
ROOT="${WORK_ROOT:-/home/z/testphp/build/clang-lld-oci}"
IMAGE="${IMAGE:-fedora43}"
INSTANCE="${INSTANCE:-clang-lld-f43}"

[ -x "$BIN" ] || { echo "FAIL: 找不到 release 二进制 $BIN" >&2; exit 1; }
if grep -q 'builtin_assume' "$REPO/packages/product/php-8.5/_profile.star"; then
    echo "FAIL: php-8.5/_profile.star 仍在关闭 ZEND_ASSUME" >&2; exit 1
fi

mkdir -p "$ROOT"
ln -sfn "$REPO/packages" "$ROOT/packages"
ln -sfn "$REPO/bundles" "$ROOT/bundles"
log="$ROOT/install.log"


"$BIN" --root "$ROOT" --download-dir "$DOWNLOADS" --build-dir "$ROOT/build" \
    install php-full-ext@8.5 --ui plain --static --toolchain clang --lto \
    --image "$IMAGE" --instance-name "$INSTANCE" >"$log" 2>&1 \
    || { tail -60 "$log" >&2; exit 1; }

# plan 不自动装包，放在 install（已装好 clang/lld）之后；实例沿用 state。
"$BIN" --root "$ROOT" --download-dir "$DOWNLOADS" --build-dir "$ROOT/build" \
    plan php-full-ext@8.5 --static --toolchain clang --lto --json >"$ROOT/plan.json"
python3 - "$ROOT/plan.json" <<'PY'
import json, sys
p = json.load(open(sys.argv[1]))
l = p["linker"]
assert l["value"] == "lld" and l["source"] == "toolchain" and l["strength"] == "requirement", l
assert p["lto"]["product"]["plugin"] == "lld", p["lto"]["product"]
PY

php="$(ls -d "$ROOT"/.phprt/php-full-ext-8.5.*/bin/php | head -1)"
"$php" -n -r 'exit(PHP_ZTS ? 0 : 1);'
"$php" -n -r 'foreach (["ldap_connect"] as $f) if (!function_exists($f)) exit(2);
  foreach (["ZipArchive","Vtiful\\Kernel\\Excel"] as $c) if (!class_exists($c)) exit(3);
  try { strlen(); } catch (ArgumentCountError $e) { exit(0); } exit(4);'
grep -q -- '-fuse-ld=lld' "$ROOT/build/logs/product-php-full-ext-8.5."*.log
echo "PASS: $("$php" -n -v | head -1)；linker=lld（toolchain）"
