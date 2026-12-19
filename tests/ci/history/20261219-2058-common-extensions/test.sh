#!/usr/bin/env bash
# 一次性验证：批量接入的常用 PIE 扩展（ast / mailparse / pcov / ds）。
# 不是固定 CI 入口；统一遍历各 PHP 系列按 compat 应支持的扩展。
set -euo pipefail
cd "$(dirname "${BASH_SOURCE[0]}")/../../../.."

phprt() { cargo run --quiet -- "$@"; }
fail() { echo "FAIL: $*" >&2; exit 1; }

for series in 7.4 8.0 8.1 8.2 8.3 8.4 8.5 8.6; do
  case "$series" in
    7.4|8.0|8.1) exts=(ast mailparse) ;;
    8.2|8.3|8.4|8.5) exts=(ast mailparse pcov ds) ;;
    8.6) exts=(ast mailparse) ;;
  esac

  if [ ! -x "./myphp-$series" ]; then
    phprt install "php@$series" --no-refresh
  fi

  declare -a args=()
  for ext in "${exts[@]}"; do
    phprt add "php@$series" "$ext" --no-refresh
  done

  echo "==== php@$series: ${exts[*]}"
  mods="$(./myphp-"$series" -m)"
  for ext in "${exts[@]}"; do
    grep -qx "$ext" <<<"$mods" || fail "php@$series -m 缺少 $ext"
  done

  ./myphp-"$series" -r '
    function must($name, $ok) { if (!$ok) { fwrite(STDERR, "FAIL: $name\n"); exit(1); } }
    must("ast", function_exists("ast\\parse_code") && class_exists("ast\\Node"));
    if (extension_loaded("ast")) {
      $node = ast\parse_code("<?php echo 1;", 110);
      must("ast.parse", $node instanceof ast\Node);
    }
    must("mailparse", function_exists("mailparse_msg_create") && function_exists("mailparse_msg_parse"));
    $m = mailparse_msg_create();
    must("mailparse.parse", mailparse_msg_parse($m, "Subject: Test\r\n\r\nbody") !== false);
    if (extension_loaded("pcov")) {
      must("pcov", function_exists("pcov\\start") && function_exists("pcov\\stop"));
    }
    if (extension_loaded("ds")) {
      must("ds", class_exists("Ds\\Seq"));
      $seq = new Ds\Seq([1, 2, 3]);
      must("ds.count", count($seq) === 3);
    }
    echo PHP_VERSION, " OK\n";
  '
done

# 至少覆盖一次 remove -> add 生命周期（8.6 上的 ast）。
phprt remove php@8.6 ast --force --no-refresh
if ./myphp-8.6 -m | grep -qx ast; then fail "remove ast 后仍加载"; fi
phprt add php@8.6 ast --no-refresh
./myphp-8.6 -m | grep -qx ast || fail "re-add ast 后未加载"
echo "remove/add OK"
