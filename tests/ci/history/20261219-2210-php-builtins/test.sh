#!/usr/bin/env bash
# 一次性验证：gmp / tidy / pgsql / pdo_pgsql / readline 在 PHP 7.4~8.6 的 plan，
# 以及已安装树上的 shared/add 结果（8.6、7.4 全量，8.5 的 pdo_pgsql）。
set -euo pipefail
cd "$(dirname "${BASH_SOURCE[0]}")/../../../.."

phprt() { cargo run --quiet -- "$@"; }
fail() { echo "FAIL: $*" >&2; exit 1; }

# 1. 所有系列、所有组件都能求解并带出对应依赖和 configure 开关。
for series in 7.4 8.0 8.1 8.2 8.3 8.4 8.5 8.6; do
  for spec in \
    "gmp dep:gmp --with-gmp=" \
    "tidy dep:tidy --with-tidy=" \
    "pgsql dep:libpq --with-pgsql=" \
    "pdo_pgsql dep:libpq --with-pdo-pgsql=" \
    "readline dep:editline --with-libedit"; do
    read -r component dep flag <<<"$spec"
    out="/tmp/opencode/php-builtins-$series-$component.plan"
    phprt plan "php@$series" --component "$component" >"$out"
    grep -q "$dep " "$out" || fail "php@$series $component 缺少 $dep"
    grep -q -- "$flag" "$out" || fail "php@$series $component 缺少 $flag"
  done
done

# 2. 真实 shared 安装验证（7.4 / 8.6 已加入这些组件）。
check_shared() {
  local series="$1" php="./myphp-$1"
  "$php" -m | grep -qx gmp || fail "$series 缺少 gmp"
  "$php" -m | grep -qx tidy || fail "$series 缺少 tidy"
  "$php" -m | grep -qx pgsql || fail "$series 缺少 pgsql"
  "$php" -m | grep -qx pdo_pgsql || fail "$series 缺少 pdo_pgsql"
  "$php" -m | grep -qx readline || fail "$series 缺少 readline"
  "$php" -r '
    if (gmp_strval(gmp_add("2", "3")) !== "5"
        || !function_exists("tidy_parse_string")
        || !function_exists("pg_connect")
        || !in_array("pgsql", PDO::getAvailableDrivers(), true)
        || !function_exists("readline")) {
        exit(1);
    }
  ' || fail "$series 扩展运行检查失败"
}
check_shared 7.4
check_shared 8.6

./myphp-8.5 -r 'exit(in_array("pgsql", PDO::getAvailableDrivers(), true) ? 0 : 1);' \
  || fail "8.5 缺少 pdo_pgsql"

echo "PHP 7.4~8.6 plan + 7.4/8.6 shared + 8.5 pdo_pgsql OK"
