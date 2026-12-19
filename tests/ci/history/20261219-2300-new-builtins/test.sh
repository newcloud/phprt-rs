#!/usr/bin/env bash
# 一次性验证：bz2 / ldap / ftp / soap / snmp / xsl（含 dom）在 PHP 7.4~8.6 的 plan，
# 以及已安装树上的实际结果（7.4 全 shared；8.6 新组件 static 编入 + xsl shared）。
set -euo pipefail
cd "$(dirname "${BASH_SOURCE[0]}")/../../../.."

phprt() { cargo run --quiet -- "$@"; }
fail() { echo "FAIL: $*" >&2; exit 1; }

# 1. 所有系列、所有组件都能求解并带出对应依赖和 configure 开关。
for series in 7.4 8.0 8.1 8.2 8.3 8.4 8.5 8.6; do
  for spec in \
    "bz2 dep:bzip2 --with-bz2=" \
    "ldap dep:openldap --with-ldap=" \
    "ftp - --enable-ftp" \
    "soap - --enable-soap" \
    "snmp dep:net-snmp --with-snmp=" \
    "xsl dep:libxslt --with-xsl"; do
    read -r component dep flag <<<"$spec"
    extra=()
    [ "$component" = "xsl" ] && extra=(--component dom)
    out="/tmp/opencode/php-new-builtins-$series-$component.plan"
    phprt plan "php@$series" --component "$component" "${extra[@]}" >"$out"
    if [ "$dep" != "-" ]; then
      grep -q "$dep " "$out" || fail "php@$series $component 缺少 $dep"
    fi
    grep -q -- "$flag" "$out" || fail "php@$series $component 缺少 $flag"
    if [ "$component" = "xsl" ]; then
      grep -q -- "--enable-dom" "$out" || fail "php@$series xsl 方案缺少 dom"
    fi
  done
done

# 2. 真实安装验证（7.4 全 shared；8.6 除 xsl 外静态编入，xsl 为 shared）。
check_installed() {
  local series="$1" php="./myphp-$1"
  for module in bz2 ldap ftp soap snmp dom xsl; do
    "$php" -m | grep -qx "$module" || fail "$series 缺少 $module"
  done
  if [ "$series" = "8.6" ]; then
    for module in bz2 ldap ftp soap snmp dom; do
      "$php" -n -m | grep -qx "$module" || fail "$series 缺少静态 $module"
    done
    "$php" -n -m | grep -qx xsl && fail "$series 的 xsl 应为 shared"
  fi
  "$php" -r '
    if (!function_exists("bzcompress")
        || bzdecompress(bzcompress("hello")) !== "hello"
        || !function_exists("ldap_connect")
        || !function_exists("ldap_escape")
        || !function_exists("ftp_connect")
        || !class_exists("SoapClient")
        || !function_exists("snmpget")
        || !class_exists("DOMDocument")
        || !class_exists("XSLTProcessor")) {
        exit(1);
    }
    $doc = new DOMDocument();
    $doc->loadXML("<root/>");
    $xsl = new DOMDocument();
    $xsl->loadXML(
        "<xsl:stylesheet version=\"1.0\" xmlns:xsl=\"http://www.w3.org/1999/XSL/Transform\">"
        . "<xsl:template match=\"/\"><out>ok</out></xsl:template></xsl:stylesheet>"
    );
    $proc = new XSLTProcessor();
    $proc->importStylesheet($xsl);
    if (trim($proc->transformToXML($doc)) === "") {
        exit(2);
    }
    if (strpos($proc->transformToXML($doc), "<out>ok</out>") === false) {
        exit(3);
    }
  ' || fail "$series 扩展运行检查失败"
}
check_installed 7.4
check_installed 8.6

echo "PHP 7.4~8.6 plan + 7.4 shared / 8.6 static+xsl (bz2/ldap/ftp/soap/snmp/dom/xsl) OK"
