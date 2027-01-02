#!/usr/bin/env bash
# libnuma / selinux / systemd 系统集成 feature 烟测（pgsql@18 / pgsql@19）。
# 需要先安装带对应 feature 的树，例如：
#   phprt install pgsql@18 --feature libnuma,selinux,systemd --reinstall
# pgsql@19 用 TREE=.phprt/pgsql-19.0 运行。
set -euo pipefail

ROOT=${1:-/home/z/testphp/phprtv3}
TREE=${TREE:-$ROOT/.phprt/pgsql-18.7}

TREE="$TREE" bash "$ROOT/packages/product/pgsql/share/numa-test.sh" "$ROOT"
TREE="$TREE" bash "$ROOT/packages/product/pgsql/share/selinux-test.sh" "$ROOT"
TREE="$TREE" bash "$ROOT/packages/product/pgsql/share/systemd-test.sh" "$ROOT"
