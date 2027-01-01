#!/usr/bin/env bash
# PHP pgsql / pdo_pgsql 连接 PostGIS 与 pgvector 烟测。
set -euo pipefail

ROOT=${1:-/home/z/testphp/phprtv3}
PHP_BIN=${PHP_BIN:?需要 PHP_BIN 指向启用 pgsql / pdo_pgsql 的 PHP}
bash "$ROOT/packages/product/pgsql/share/php-integration-test.sh" "$ROOT"
