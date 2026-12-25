#!/usr/bin/env bash
set -u
REPO=/home/z/testphp/phprtv3
PH=/home/z/.cargo/target/debug/phprt
ROOT=/tmp/opencode/mysqli-zlib-root
LOG=/tmp/opencode/mysqli-zlib-test.log
: > "$LOG"
prepare_root() {
  rm -rf "$ROOT"
  mkdir -p "$ROOT"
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
  find "$ROOT/.phprt" -maxdepth 1 -type d -name 'php-*' ! -name '*-backup-*' | sort | tail -1
}
run_case() {
  local name="$1"; shift
  echo "== START $name $(date -Is)" >>"$LOG"
  prepare_root
  if ! timeout 1800 "$PH" --root "$ROOT" install "$@" --sapi cli --thread-safety nts --no-lto --no-refresh --offline --parallel 8 >>"$LOG" 2>&1; then
    echo "== FAIL $name $(date -Is)" >>"$LOG"
    return 1
  fi
  local tree; tree="$(php_tree)"
  echo "TREE $name $tree" >>"$LOG"
  if grep -q '警告:' "$LOG"; then
    echo "== WARN-PRESENT $name" >>"$LOG"
  else
    echo "== NO-WARN $name" >>"$LOG"
  fi
  ldd "$tree/bin/php" >>"$LOG" 2>&1
  if ldd "$tree/bin/php" | grep -q "$tree/lib/phprt/libz.so.1\|phprt/libz\.so\.1"; then
    echo "== TREE-ZLIB $name" >>"$LOG"
  else
    echo "== NO-TREE-ZLIB $name" >>"$LOG"
  fi
  "$tree/bin/php" -v >>"$LOG" 2>&1
  echo "== END $name $(date -Is)" >>"$LOG"
}
set -e
run_case combined-8.2-shared php@8.2 --disable-default-component all --component xz --component fastchart --component mysqlnd_ed25519 --component mysqlnd_parsec
run_case pdo-mysql-8.6-shared php@8.6 --disable-default-component all --component pdo_mysql
run_case pdo-mysql-7.4-static php@7.4 --disable-default-component all --component pdo_mysql --static
echo "ALL DONE $(date -Is)" >>"$LOG"
