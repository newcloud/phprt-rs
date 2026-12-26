#!/usr/bin/env bash
# odbc / pdo_odbc 接入矩阵：
#  - 7.4～8.6 × 产品 shared / --static，组件 odbc + pdo_odbc（16 个用例）；
#  - 7.4 / 8.4 / 8.6 的 odbc + pdo_odbc 共享模块模式（odbc.so / pdo_odbc.so，3 个用例）。
# 烟测夹具：SQLite ODBC 驱动（sqliteodbc 0.99991，内嵌 SQLite 3.55.0）与
# MariaDB Connector/ODBC 3.2.11（fixture 的 libmariadb 3.4.12），后者连接本脚本启动的
# 临时 GreatSQL 8.4.4-5 实例（端口 33999）。
set -u
REPO=/home/z/testphp/phprtv3
PH=/home/z/.cargo/target/debug/phprt
ROOT=/tmp/opencode/odbc-root
LOG=/tmp/opencode/odbc-matrix.log
SMOKE_ODBC=$REPO/tests/php-ext/odbc.php
SMOKE_PDO=$REPO/tests/php-ext/pdo_odbc.php
SQLITE_DRV=/tmp/opencode/sqliteodbc-src/.libs/libsqlite3odbc.so
MARIA_DRV=/tmp/opencode/mariadb-odbc-b/driver/libmaodbc.so
TEST_CFG=/tmp/opencode/odbc-test
GS_BASE=$REPO/.phprt/greatsql-8.4.4-5
GS_DATA=/tmp/opencode/odbc-greatsql-data
GS_PORT=33999
SQLITE_DIRECT='Driver=SQLite3;Database=:memory:'
MARIA_DIRECT="Driver=MariaDB;Server=127.0.0.1;Port=$GS_PORT;Database=odbc_smoke;User=root"
: > "$LOG"

for f in "$SQLITE_DRV" "$MARIA_DRV" "$GS_BASE/bin/mysqld"; do
  [ -e "$f" ] || { echo "missing fixture: $f" >>"$LOG"; exit 2; }
done

cleanup() {
  "$GS_BASE/bin/mysqladmin" --no-defaults -uroot -S "$GS_DATA/s.sock" shutdown >>"$LOG" 2>&1 || true
}
trap cleanup EXIT

prepare_root() {
  rm -rf "$ROOT"; mkdir -p "$ROOT"
  ln -s "$REPO/packages" "$ROOT/packages"
  ln -s "$REPO/bundles" "$ROOT/bundles"
  cat >"$ROOT/phprt.toml" <<EOC
download_dir = "/home/z/testphp/downloads"
local_build_dir = "/home/z/testphp/build"
opt_dir = "/home/z/testphp/phprtv3/.phprt/opt"
parallel = 8
EOC
}
php_tree() {
  find "$ROOT/.phprt" -maxdepth 1 -type d -name 'php-*.*.*' ! -name '*-backup-*' | sort | tail -1
}
# 准备临时 GreatSQL 实例与两个驱动的 odbcinst.ini / odbc.ini
mkdir -p "$TEST_CFG"
rm -rf "$GS_DATA"; mkdir -p "$GS_DATA"
"$GS_BASE/bin/mysqld" --no-defaults --initialize-insecure --basedir="$GS_BASE" --datadir="$GS_DATA" >>"$LOG" 2>&1 || exit 2
(setsid nohup "$GS_BASE/bin/mysqld" --no-defaults --basedir="$GS_BASE" --datadir="$GS_DATA" \
  --socket="$GS_DATA/s.sock" --port="$GS_PORT" --bind-address=127.0.0.1 --mysqlx=OFF \
  --mysql-native-password=ON --pid-file="$GS_DATA/pid" --log-error="$GS_DATA/error.log" >>"$LOG" 2>&1 &)
for _ in $(seq 1 60); do [ -S "$GS_DATA/s.sock" ] && break; sleep 1; done
"$GS_BASE/bin/mysql" --no-defaults -uroot -S "$GS_DATA/s.sock" -e 'CREATE DATABASE IF NOT EXISTS odbc_smoke' >>"$LOG" 2>&1 || exit 2
cat >"$TEST_CFG/odbcinst.ini" <<EOC
[SQLite3]
Description=SQLite3 ODBC Driver
Driver=$SQLITE_DRV
Setup=$SQLITE_DRV
Threading=2

[MariaDB]
Description=MariaDB Connector/ODBC
Driver=$MARIA_DRV
Threading=2
EOC
cat >"$TEST_CFG/odbc.ini" <<EOC
[sqlite3dsn]
Driver=SQLite3
Database=:memory:

[greatsql]
Driver=MariaDB
Server=127.0.0.1
Port=$GS_PORT
User=root
Password=
Database=odbc_smoke
EOC
export ODBCSYSINI="$TEST_CFG" ODBCINI="$TEST_CFG/odbc.ini"

audit_components() {
  local v="$1" json="$ROOT/audit.json"
  "$PH" --root "$ROOT" audit "php@$v" --json >"$json" 2>/dev/null || true
  python3 - "$json" <<'PY' >>"$LOG" 2>&1
import json, sys
try:
    d = json.load(open(sys.argv[1]))
except Exception as e:
    print("AUDIT-BAD-JSON", e); raise SystemExit(1)
ok = True
for cid in ("component:odbc", "component:pdo_odbc"):
    cs = [c for c in d.get("components", []) if c.get("id") == cid]
    if len(cs) != 1 or not cs[0].get("audited"):
        print("AUDIT-MISSING", cid); ok = False; continue
    c = cs[0]
    missing = [o for o in c.get("options", []) if o.get("state") == "missing"]
    if missing or c.get("stale"):
        print("AUDIT-BAD", cid, missing, c.get("stale")); ok = False
    else:
        print("AUDIT-OK", cid, len(c.get("options", [])))
raise SystemExit(0 if ok else 1)
PY
}

resolves_tree_libodbc() {
  local ldd_text="$1" tree="$2" got want
  got=$(printf '%s\n' "$ldd_text" | awk '/libodbc\.so\.2 =>/ { print $3; exit }')
  want="$tree/lib/phprt/libodbc.so.2"
  [ -n "$got" ] && [ -e "$got" ] && [ "$(readlink -f "$got")" = "$(readlink -f "$want")" ]
}

run_case() {
  local name="$1" series="$2" product_mode="$3" shared_mods="$4"
  echo "== START $name $(date -Is)" >>"$LOG"
  prepare_root
  local before; before=$(wc -l <"$LOG")
  local args=(php@"$series" --disable-default-component all --component odbc --component pdo_odbc)
  [ "$shared_mods" = yes ] && args=(php@"$series" --disable-default-component all --component odbc=mode:shared --component pdo_odbc=mode:shared)
  [ "$product_mode" = static ] && args+=(--static)
  if ! timeout 2400 "$PH" --root "$ROOT" install "${args[@]}" --sapi cli --thread-safety nts \
      --no-lto --no-refresh --offline --parallel 8 >>"$LOG" 2>&1; then
    echo "== RESULT FAIL-INSTALL $name" >>"$LOG"; return 0
  fi
  local tree php warn bad=""
  tree=$(php_tree); php="$tree/bin/php"
  warn=$(tail -n +"$before" "$LOG" | grep -c '警告:' || true)
  echo "TREE $name $tree" >>"$LOG"
  "$php" -v >>"$LOG" 2>&1
  "$php" -m >>"$LOG" 2>&1
  "$php" --ri odbc >>"$LOG" 2>&1
  "$php" --ri pdo_odbc >>"$LOG" 2>&1
  ldd "$php" >>"$LOG" 2>&1

  "$php" -m | grep -qx odbc || bad+=" no-odbc-module"
  "$php" -m | grep -qx PDO_ODBC || bad+=" no-pdo-odbc-module"
  "$php" --ri odbc | grep -q 'ODBC Support => enabled' || bad+=" odbc-disabled"
  "$php" --ri pdo_odbc | grep -q 'PDO Driver for ODBC (unixODBC) => enabled' || bad+=" pdo-odbc-not-unixodbc"
  # 7.4～8.4 的 shared 独立构建从已安装的 main/build-defs.h 取 PHP_ODBC_TYPE，
  # PHP 本体构建时未选 odbc，所以 --ri 的 ODBC library 显示为空；功能仍走树内 unixODBC。
  if [ "$shared_mods" != yes ]; then
    "$php" --ri odbc | grep -q 'ODBC library => unixODBC' || bad+=" odbc-not-unixodbc"
  fi

  if [ "$shared_mods" = yes ]; then
    local so_odbc so_pdo
    so_odbc=$(find "$tree/lib/php/extensions" -name odbc.so | head -1)
    so_pdo=$(find "$tree/lib/php/extensions" -name pdo_odbc.so | head -1)
    [ -n "$so_odbc" ] || bad+=" no-odbc-so"
    [ -n "$so_pdo" ] || bad+=" no-pdo-odbc-so"
    [ -f "$tree/etc/conf.d/20-odbc.ini" ] || bad+=" no-odbc-ini"
    [ -f "$tree/etc/conf.d/20-pdo_odbc.ini" ] || bad+=" no-pdo-odbc-ini"
    if [ -n "$so_odbc" ]; then
      ldd "$so_odbc" >>"$LOG" 2>&1
      resolves_tree_libodbc "$(ldd "$so_odbc")" "$tree" || bad+=" odbc-so-not-tree-lib"
    fi
    if [ -n "$so_pdo" ]; then
      ldd "$so_pdo" >>"$LOG" 2>&1
      resolves_tree_libodbc "$(ldd "$so_pdo")" "$tree" || bad+=" pdo-so-not-tree-lib"
    fi
  elif [ "$product_mode" = static ]; then
    ldd "$php" | grep -q 'libodbc' && bad+=" static-links-libodbc"
  else
    resolves_tree_libodbc "$(ldd "$php")" "$tree" || bad+=" php-not-tree-libodbc"
  fi

  if ! "$php" -d error_reporting=-1 "$SMOKE_ODBC" "$SQLITE_DIRECT" 'sqlite3dsn' "$MARIA_DIRECT" 'greatsql' >>"$LOG" 2>&1; then
    bad+=" odbc-smoke-fail"
  fi
  if ! "$php" -d error_reporting=-1 "$SMOKE_PDO" "$SQLITE_DIRECT" 'sqlite3dsn' "$MARIA_DIRECT" 'greatsql' >>"$LOG" 2>&1; then
    bad+=" pdo-odbc-smoke-fail"
  fi
  if ! audit_components "$series"; then
    bad+=" audit-fail"
  fi

  if [ -z "$bad" ]; then
    echo "== RESULT PASS $name warn=$warn" >>"$LOG"
  else
    echo "== RESULT FAIL $name warn=$warn bad=[$bad]" >>"$LOG"
  fi
}

for v in 7.4 8.0 8.1 8.2 8.3 8.4 8.5 8.6; do
  run_case "$v-shared" "$v" shared no
  run_case "$v-static" "$v" static no
done
for v in 7.4 8.4 8.6; do
  run_case "$v-shared-mod" "$v" shared yes
done
echo "ALL DONE $(date -Is)" >>"$LOG"
