#!/bin/sh
# OWASP CRS + modsecurity.conf-recommended 安装模板
#
# phprt 只负责编译模块和引擎库，不管理规则数据。把这份脚本抄到服务器上改好
# 环境变量再跑，或按里面的步骤手工做。
#
# 按 OWASP CRS 官方 Extended Install：
#   - crs-setup.conf.example -> crs-setup.conf（首次生成；升级保留已有文件，
#     新版本默认值需手动合并 crs-setup.conf.example）
#   - rules/ 整个目录复制（rules 里有 .data 数据文件）
#   - plugins/ 整个目录复制（plugins 里有 empty-*.conf 占位），升级时保留
#     用户放进该目录的自定义插件文件
#   - REQUEST-900-EXCLUSION-RULES-BEFORE-CRS.conf.example 和
#     RESPONSE-999-EXCLUSION-RULES-AFTER-CRS.conf.example 改名为 .conf；
#     已存在的本地排除文件在升级时保留
#   - modsecurity.conf-recommended -> modsecurity.conf，MODE 决定 SecRuleEngine
#   - unicode.mapping 复制到 DEST，并把 SecUnicodeMapFile 改成绝对路径
#
# 环境变量：
#   DEST      安装目录，默认 /etc/nginx/modsecurity
#   MODE      SecRuleEngine 值：DetectionOnly（默认）| On | Off
#   MS_SRC    解压后的 libmodsecurity 源码目录（含 modsecurity.conf-recommended
#             和 unicode.mapping），必填
#   CRS_SRC   已解压的 CRS 源码目录（如 coreruleset-4.32.0）；不设则从 GitHub 下载
#   CRS_VERSION 下载的 CRS 版本，默认 4.32.0
set -eu

CRS_VERSION="${CRS_VERSION:-4.32.0}"
DEST="${DEST:-/etc/nginx/modsecurity}"
MODE="${MODE:-DetectionOnly}"
MS_SRC="${MS_SRC:?请设置 MS_SRC 指向解压后的 libmodsecurity 源码目录}"
CRS_SRC="${CRS_SRC:-}"

case "$MODE" in
    On|DetectionOnly|Off) ;;
    *) echo "MODE 只能是 On / DetectionOnly / Off: $MODE" >&2; exit 1 ;;
esac

[ -d "$MS_SRC" ] || { echo "MS_SRC 不存在: $MS_SRC" >&2; exit 1; }
[ -f "$MS_SRC/modsecurity.conf-recommended" ] || {
    echo "MS_SRC 里缺少 modsecurity.conf-recommended: $MS_SRC" >&2; exit 1
}
[ -f "$MS_SRC/unicode.mapping" ] || {
    echo "MS_SRC 里缺少 unicode.mapping: $MS_SRC" >&2; exit 1
}

tmp="$(mktemp -d)"
trap 'rm -rf "$tmp"' 0 1 2 15

if [ -n "$CRS_SRC" ]; then
    [ -f "$CRS_SRC/crs-setup.conf.example" ] || {
        echo "CRS_SRC 不是 CRS 源码目录: $CRS_SRC" >&2; exit 1
    }
    crs_root="$CRS_SRC"
else
    curl -fsSL -o "$tmp/crs.tar.gz" \
        "https://github.com/coreruleset/coreruleset/archive/refs/tags/v${CRS_VERSION}.tar.gz"
    tar xzf "$tmp/crs.tar.gz" -C "$tmp"
    crs_root="$tmp/coreruleset-${CRS_VERSION}"
fi

mkdir -p "$DEST/crs"

# 保留本地排除文件（升级不覆盖）；首次安装时下面会从 .example 生成。
for f in \
    REQUEST-900-EXCLUSION-RULES-BEFORE-CRS.conf \
    RESPONSE-999-EXCLUSION-RULES-AFTER-CRS.conf
do
    if [ -f "$DEST/crs/rules/$f" ]; then
        cp "$DEST/crs/rules/$f" "$tmp/$f.saved"
    fi
done

rm -rf "$DEST/crs/rules"
cp -R "$crs_root/rules" "$DEST/crs/rules"
# plugins 目录不整体删除：覆盖 CRS 自带文件（empty-*.conf 等），保留自定义插件。
mkdir -p "$DEST/crs/plugins"
cp -R "$crs_root/plugins/." "$DEST/crs/plugins/"
if [ -f "$DEST/crs/crs-setup.conf" ]; then
    echo "保留已有 $DEST/crs/crs-setup.conf（新版本默认值请手动合并 $crs_root/crs-setup.conf.example）"
else
    cp "$crs_root/crs-setup.conf.example" "$DEST/crs/crs-setup.conf"
fi

for f in \
    REQUEST-900-EXCLUSION-RULES-BEFORE-CRS.conf \
    RESPONSE-999-EXCLUSION-RULES-AFTER-CRS.conf
do
    if [ -f "$tmp/$f.saved" ]; then
        cp "$tmp/$f.saved" "$DEST/crs/rules/$f"
    else
        cp "$DEST/crs/rules/$f.example" "$DEST/crs/rules/$f"
    fi
done

cp "$MS_SRC/modsecurity.conf-recommended" "$DEST/modsecurity.conf"
cp "$MS_SRC/unicode.mapping" "$DEST/unicode.mapping"

# recommended 默认 DetectionOnly；MODE=On 才拦截。MODE=Off 完全关闭引擎。
sed -i "s|^SecRuleEngine .*|SecRuleEngine $MODE|" "$DEST/modsecurity.conf"
# 相对路径 unicode.mapping 依赖启动目录，改成绝对路径避免 nginx -t 找不到。
sed -i "s|^SecUnicodeMapFile unicode.mapping|SecUnicodeMapFile $DEST/unicode.mapping|" \
    "$DEST/modsecurity.conf"

echo "已安装 CRS 到 ${DEST}（SecRuleEngine ${MODE}）"
echo "接下来：按场景配置 config.env，运行 deploy.sh <场景> [config.env]，再执行它打印的 nginx -t / reload 命令"
