#!/bin/sh
# OWASP CRS + modsecurity.conf-recommended 安装模板
#
# phprt 只负责编译模块，不管理规则数据。把这份脚本抄到服务器上改好路径再跑，
# 或按里面的步骤手工做。CRS 升级时改 CRS_VERSION 重跑。
# MS_SRC 指向解压后的 libmodsecurity 源码包根目录（modsecurity-v3.0.19），
# 从里面取上游 modsecurity.conf-recommended 和 unicode.mapping。

set -eu

CRS_VERSION=4.32.0
DEST=/etc/nginx/modsecurity
MS_SRC="${MS_SRC:-/path/to/modsecurity-v3.0.19}"

[ -d "$MS_SRC" ] || { echo "MS_SRC 不存在: $MS_SRC" >&2; exit 1; }

mkdir -p "$DEST/crs"

tmp="$(mktemp -d)"
trap 'rm -rf "$tmp"' 0 1 2 15
curl -fsSL -o "$tmp/crs.tar.gz" \
    "https://github.com/coreruleset/coreruleset/archive/refs/tags/v${CRS_VERSION}.tar.gz"
tar xzf "$tmp/crs.tar.gz" -C "$tmp"
cp "$tmp/coreruleset-${CRS_VERSION}/crs-setup.conf.example" "$DEST/crs/"
# 覆盖旧 rules/（重跑升级时不留下 rules/rules）；整个目录都要拷，.conf 引用同目录 .data
rm -rf "$DEST/crs/rules"
cp -R "$tmp/coreruleset-${CRS_VERSION}/rules" "$DEST/crs/rules"

cp "$MS_SRC/modsecurity.conf-recommended" "$DEST/modsecurity.conf"
cp "$MS_SRC/unicode.mapping" "$DEST/unicode.mapping"

# 推荐配置默认 DetectionOnly（只记录不拦）；要拦截改成 On。
# 只想观察先别改，看 error_log 里的规则命中日志。
sed -i 's/^SecRuleEngine DetectionOnly/SecRuleEngine On/' "$DEST/modsecurity.conf"

echo "已安装 CRS ${CRS_VERSION} 到 ${DEST}"
echo "nginx.conf 里写：modsecurity_rules_file ${DEST}/crs.conf（内容见 crs.conf.example）"
