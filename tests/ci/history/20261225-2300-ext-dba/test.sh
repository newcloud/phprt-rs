#!/usr/bin/env bash
# dba 接入矩阵：7.4～8.6 × (产品 shared / --static) × lmdb (0.9 / 1.0)，
# 六个 handler 全开；另测 dba=mode:shared 与只用 Bundle 默认 feature 的用例。
set -u
REPO=/home/z/testphp/phprtv3
PH=/home/z/.cargo/target/debug/phprt
ROOT=/tmp/opencode/dba-root
LOG=/tmp/opencode/dba-matrix.log
SMOKE=$REPO/tests/php-ext/dba.php
ALL='cdb,inifile,flatfile,db4,qdbm,lmdb'
: > "$LOG"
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
php_tree() { find "$ROOT/.phprt" -maxdepth 1 -type d -name 'php-*.*.*' ! -name '*-backup-*' | sort | tail -1; }
# run_case <名字> <要测的 handler 空格分隔> <install 参数...>
run_case() {
  local name="$1" handlers="$2"; shift 2
  echo "== START $name $(date -Is)" >>"$LOG"
  prepare_root
  local before; before=$(wc -l <"$LOG")
  if ! timeout 2400 "$PH" --root "$ROOT" install "$@" --sapi cli --thread-safety nts --no-lto --no-refresh --offline --parallel 8 >>"$LOG" 2>&1; then
    echo "== RESULT FAIL-INSTALL $name" >>"$LOG"; return 0
  fi
  local tree php; tree="$(php_tree)"; php="$tree/bin/php"
  local warn; warn=$(tail -n +"$before" "$LOG" | grep -c '警告:' || true)
  "$php" --ri dba >>"$LOG" 2>&1
  ldd "$php" >>"$LOG" 2>&1
  find "$tree" -name dba.so -exec ldd {} \; >>"$LOG" 2>&1
  local bad; bad=$( { ldd "$php"; find "$tree" -name dba.so -exec ldd {} \; ; } | grep -E 'libdb|lmdb|qdbm' | grep -v "$tree/" || true)
  if "$php" -d error_reporting=-1 "$SMOKE" $handlers >>"$LOG" 2>&1 && [ -z "$bad" ]; then
    echo "== RESULT PASS $name warn=$warn" >>"$LOG"
  else
    echo "== RESULT FAIL $name warn=$warn bad=[$bad]" >>"$LOG"
  fi
}
H6="cdb inifile flatfile db4 qdbm lmdb"
for v in 7.4 8.0 8.1 8.2 8.3 8.4 8.5 8.6; do
  for l in 0.9 1.0; do
    run_case "$v-shared-lmdb$l" "$H6" php@$v --disable-default-component all --component "dba=feature:[$ALL]" --dep lmdb=$l
    run_case "$v-static-lmdb$l" "$H6" php@$v --disable-default-component all --component "dba=feature:[$ALL]" --dep lmdb=$l --static
  done
done
for v in 7.4 8.5 8.6; do
  run_case "$v-dbaso-lmdb1.0" "$H6" php@$v --disable-default-component all --component "dba=mode:shared,feature:[$ALL]" --dep lmdb=1.0
done
run_case "8.5-bundle-default" "cdb inifile flatfile" php@8.5 --disable-default-component all --component dba
echo "ALL DONE $(date -Is)" >>"$LOG"
