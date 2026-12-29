#!/bin/sh
# 使用方式示例：读 config.env，把指定场景的 *.example 模板渲染为实际配置。
#
# 这不是自动部署脚本：
#   - 只做占位符替换和文件复制到 $DEST/<场景>/
#   - 不执行 install-crs.sh，不测试配置，不 reload/重启 nginx，不管理服务
#   - 渲染完打印标准命令，由使用者按自己的发布流程执行
#
# 用法：
#   sh deploy.sh <场景名> [config.env]
# 不传 config.env 时默认读脚本同目录的 config.env（由 config.env.example 复制而来）。
set -eu

SCENARIO="${1:-}"
if [ -z "$SCENARIO" ]; then
    echo "用法: sh deploy.sh <场景名> [config.env]" >&2
    echo "场景: minimal crs-baseline crs-observe crs-tuning crs-threshold crs-pl crs-sampling crs-response api-rest crs-plugin" >&2
    exit 1
fi

HERE="$(CDPATH= cd -- "$(dirname -- "$0")" && pwd)"
CONFIG="${2:-$HERE/config.env}"
[ -f "$CONFIG" ] || {
    echo "找不到配置文件: $CONFIG（先 cp config.env.example config.env 并修改）" >&2
    exit 1
}
SRC="$HERE/scenarios/$SCENARIO"
[ -d "$SRC" ] || { echo "没有这个场景: $SCENARIO" >&2; exit 1; }

# config.env 是 KEY=VALUE 形式，直接 source。
# shellcheck disable=SC1090
set -a
. "$CONFIG"
set +a

REQUIRED_KEYS="DEST PORT BACKEND_PORT SERVER_NAME UPSTREAM ROOT MODE PL DETECTION_PL
INBOUND_THRESHOLD OUTBOUND_THRESHOLD SAMPLING_PERCENTAGE SKIP_RESPONSE_ANALYSIS
AUDIT_LOG ERROR_LOG TMP_DIR CRS_DIR"
for key in $REQUIRED_KEYS; do
    eval "val=\${$key:-}"
    [ -n "$val" ] || { echo "配置缺少 $key: $CONFIG" >&2; exit 1; }
done

OUT="$DEST/$SCENARIO"
mkdir -p "$OUT"

# 渲染所有 *.example：去掉 .example 后缀，替换 @KEY@ 占位符。
find "$SRC" -type f -name '*.example' | while IFS= read -r rel; do
    rel="${rel#"$SRC"/}"
    dst="$OUT/${rel%.example}"
    mkdir -p "$(dirname -- "$dst")"
    cp "$SRC/$rel" "$dst"
    for key in $REQUIRED_KEYS SCENARIO; do
        if [ "$key" = "SCENARIO" ]; then
            val="$SCENARIO"
        else
            eval "val=\${$key}"
        fi
        # 转义 sed 替换串里的 \ & | 三个特殊字符
        esc="$(printf '%s' "$val" | sed -e 's/[\\&|]/\\&/g')"
        sed -i "s|@${key}@|${esc}|g" "$dst"
    done
    if grep -q '@[A-Z][A-Z0-9_]*@' "$dst"; then
        echo "渲染后仍有未替换占位符: $dst" >&2
        exit 1
    fi
done

echo "已渲染场景 $SCENARIO 到 $OUT"
echo "下一步（按你的环境执行，deploy.sh 不自动做）："
echo "  # 首次安装或升级 CRS 与 modsecurity.conf（只做一次；升级保留已有 900/999 排除文件）"
echo "  DEST=$DEST MODE=$MODE MS_SRC=/path/to/modsecurity-v3.0.19 sh $HERE/install-crs.sh"
echo "  # 确认配置（load_module 路径按你的 nginx 安装前缀；static 编译请删掉该行）"
echo "  nginx -t -c $OUT/nginx.conf"
echo "  # 确认无误后自行 reload/重启服务，例如：nginx -s reload"
echo "  # 生产只保留前端 server 块，把 proxy_pass 换成真实上游并删除本机测试后端"
