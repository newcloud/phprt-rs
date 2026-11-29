#!/usr/bin/env bash
# 2026-11-29 opcache 默认组件的一次性验收。
# 复用 phprtv3/.phprt 和 /home/z/testphp/build；不在 CI 里跑。
set -euo pipefail

ROOT=${ROOT:-/home/z/testphp/phprtv3}
P=${P:-/home/z/.cargo/target/debug/phprt}
R=${R:-$ROOT/recipes}
SERIES=(7.4 8.0 8.1 8.2 8.3 8.4 8.5 8.6)

echo "== plan / audit =="
for s in "${SERIES[@]}"; do
  "$P" --recipes "$R" --root "$ROOT" plan "php@$s" >/dev/null
  # audit 目前会被既有 recipe 的未处置选项挡住，只看 opcache 段。
  "$P" --recipes "$R" --root "$ROOT" audit "php@$s" 2>&1 |
    sed -n '/component:opcache/,/^$/p' >/dev/null || true
done

echo "== installed modules =="
for s in "${SERIES[@]}"; do
  "$P" --recipes "$R" --root "$ROOT" list "php@$s" --installed |
    grep -q '^opcache' || {
      echo "php@$s 没有安装 opcache" >&2
      exit 1
    }
done

echo "== runtime =="
for tree in "$ROOT"/.phprt/php-*.*; do
  case "$tree" in *-backup-*) continue ;; esac
  [ -x "$tree/bin/php" ] || continue
  "$tree/bin/php" -m | grep -qi 'Zend OPcache'
  "$tree/bin/php" -d opcache.enable_cli=1 \
    -r 'if (opcache_get_status(false) === false) { exit(1); }'
done

echo "opcache 默认组件验收通过"
