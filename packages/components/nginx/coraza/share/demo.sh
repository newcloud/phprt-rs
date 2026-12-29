#!/usr/bin/env bash
# Coraza nginx share 本地 demo：在 /tmp 下渲染示例配置，启动真实 nginx + Coraza，
# 用 curl 断言；不写仓库状态，不修改系统 nginx。
#
# 需要的外部材料（phprt 只编译模块和 libcoraza，不提供规则/配置文件）：
#   NGINX_TREE   已编好 coraza 的 nginx 安装树（dynamic 或 static 均可；
#                默认 /tmp/opencode/nginx-coraza-test/.phprt/nginx-1.31.11）
#   CRS_SRC      解压后的 OWASP CRS 4.x 源码目录（crs-setup.conf.example、rules/、plugins/）
#   CORAZA_CONF  Coraza 的 coraza.conf-recommended（来自 corazawaf/coraza 仓库，不是 libcoraza）
#
# 用法：
#   NGINX_TREE=... CRS_SRC=... CORAZA_CONF=... bash demo.sh
set -euo pipefail

HERE="$(cd "$(dirname "${BASH_SOURCE[0]}")" && pwd)"
NGINX_TREE="${NGINX_TREE:-/tmp/opencode/nginx-coraza-test/.phprt/nginx-1.31.11}"
CRS_SRC="${CRS_SRC:-/tmp/opencode/crs/coreruleset-4.32.0}"
CORAZA_CONF="${CORAZA_CONF:-/tmp/opencode/coraza-src/coraza.conf-recommended}"
WORK="${WORK:-/tmp/opencode/coraza-share-demo}"

[ -x "$NGINX_TREE/sbin/nginx" ] || { echo "缺少 $NGINX_TREE/sbin/nginx（设置 NGINX_TREE）" >&2; exit 1; }
[ -f "$NGINX_TREE/lib/phprt/libcoraza.so" ] || {
    echo "缺少 $NGINX_TREE/lib/phprt/libcoraza.so（安装树需要包含 coraza 组件）" >&2; exit 1
}
[ -f "$CRS_SRC/crs-setup.conf.example" ] || {
    echo "缺少 $CRS_SRC/crs-setup.conf.example（设置 CRS_SRC）" >&2; exit 1
}
[ -f "$CORAZA_CONF" ] || {
    echo "缺少 $CORAZA_CONF（设置 CORAZA_CONF 指向 coraza.conf-recommended）" >&2; exit 1
}

if [ -e "$WORK" ]; then
    chmod -R u+w "$WORK" 2>/dev/null || true
    rm -rf "$WORK"
fi
mkdir -p "$WORK"

PASS=0
FAIL=0
ok()  { PASS=$((PASS + 1)); printf 'PASS  %s\n' "$*"; }
bad() { FAIL=$((FAIL + 1)); printf 'FAIL  %s\n' "$*" >&2; }
expect_eq() { # 描述 期望 实际
    if [ "$2" = "$3" ]; then ok "$1 ($2)"; else bad "$1：期望 $2，实际 $3"; fi
}

# 动态模块存在就用 load_module；否则要求是 static 编入本体的 nginx。
if [ -f "$NGINX_TREE/modules/ngx_http_coraza_module.so" ]; then
    MODE_NAME=dynamic
    LOAD_MODULE="load_module $NGINX_TREE/modules/ngx_http_coraza_module.so;"
    if "$NGINX_TREE/sbin/nginx" -V 2>&1 | grep -q -- '--add-dynamic-module=.*/coraza'; then :; else
        echo "Warning: $NGINX_TREE 有 coraza 模块文件，但 nginx -V 没看到 --add-dynamic-module" >&2
    fi
else
    if "$NGINX_TREE/sbin/nginx" -V 2>&1 | grep -q -- '--add-module=.*/coraza'; then
        MODE_NAME=static
        LOAD_MODULE="# static build: Coraza compiled into nginx"
    else
        echo "无法判断 $NGINX_TREE 是 dynamic 还是 static Coraza 构建" >&2
        exit 1
    fi
fi
echo "== nginx tree: mode=$MODE_NAME"

replace() { # 文件 @KEY@ value
    local file="$1" key="$2" value="$3" esc
    esc="$(printf '%s' "$value" | sed -e 's/[\\&|]/\\&/g')"
    sed -i "s|@${key}@|${esc}|g" "$file"
}

render_nginx_conf() { # 目标 端口 规则文件 根目录 临时目录 错误日志
    local dst="$1" port="$2" rules="$3" root="$4" tmp="$5" err="$6"
    cp "$HERE/nginx.conf.example" "$dst"
    replace "$dst" LOAD_MODULE "$LOAD_MODULE"
    replace "$dst" PORT "$port"
    replace "$dst" SERVER_NAME "example.test"
    replace "$dst" RULES_FILE "$rules"
    replace "$dst" ROOT "$root"
    replace "$dst" TMP_DIR "$tmp"
    replace "$dst" ERROR_LOG "$err"
}

NGINX_PID=""
NGINX_CONF=""
RUN_DIR=""
cleanup() {
    if [ -n "$NGINX_PID" ] && [ -f "$NGINX_PID" ]; then
        "$NGINX_TREE/sbin/nginx" -p "$RUN_DIR" -c "$NGINX_CONF" -s stop 2>/dev/null || true
    fi
}
trap cleanup EXIT

start_nginx() { # 名称 配置目录 端口
    local name="$1" dir="$2" port="$3" i code
    NGINX_CONF="$dir/nginx.conf"
    RUN_DIR="$dir/run"
    mkdir -p "$RUN_DIR"
    printf 'ok\n' > "$dir/html/index.html"
    "$NGINX_TREE/sbin/nginx" -p "$RUN_DIR" -t -c "$NGINX_CONF" >"$dir/nginx-t.log" 2>&1 || {
        cat "$dir/nginx-t.log" >&2
        bad "$name: nginx -t 失败"
        return 1
    }
    "$NGINX_TREE/sbin/nginx" -p "$RUN_DIR" -c "$NGINX_CONF"
    NGINX_PID="$dir/run/tmp/nginx.pid"
    for i in $(seq 1 50); do
        code=$(curl -s -o /dev/null -w '%{http_code}' --max-time 1 \
            -H 'Host: example.test' "http://127.0.0.1:$port/" || true)
        [ "$code" = "200" ] && return 0
        sleep 0.1
    done
    echo "$name nginx 未就绪" >&2
    cat "$dir/error.log" >&2 || true
    return 1
}
stop_nginx() {
    if [ -n "$NGINX_PID" ] && [ -f "$NGINX_PID" ]; then
        "$NGINX_TREE/sbin/nginx" -p "$RUN_DIR" -c "$NGINX_CONF" -s stop 2>/dev/null || true
        local i
        for i in $(seq 1 50); do
            [ -f "$NGINX_PID" ] || break
            sleep 0.1
        done
    fi
    NGINX_PID=""
}
http_code() { # [curl 参数...]，默认带 Host
    curl -s -o /dev/null -w '%{http_code}' --max-time 5 \
        -H 'Host: example.test' "$@"
}
expect_contains() { # 描述 文件 字符串
    if grep -qF -- "$3" "$2" 2>/dev/null; then ok "$1"; else bad "$1：$2 缺少 '$3'"; fi
}
expect_not_contains() {
    if grep -qF -- "$3" "$2" 2>/dev/null; then bad "$1：$2 不应包含 '$3'"; else ok "$1"; fi
}

# ---------- 1. 最小自写规则（share/coraza.conf.example） ----------
echo "== minimal"
D="$WORK/minimal"
mkdir -p "$D/html" "$D/run"
cp "$HERE/coraza.conf.example" "$D/coraza.conf"
render_nginx_conf "$D/nginx.conf" 18580 "$D/coraza.conf" "$D/html" "$D/run/tmp" "$D/error.log"
mkdir -p "$D/run/tmp"
if start_nginx minimal "$D" 18580; then
    expect_eq "minimal 正常请求" 200 "$(http_code http://127.0.0.1:18580/)"
    expect_eq "minimal 命中自定义规则" 403 "$(http_code 'http://127.0.0.1:18580/?q=attack')"
    expect_contains "minimal 加载 libcoraza.so" "$D/error.log" \
        'coraza: libcoraza.so loaded via dynlib_open (libcoraza 1.9.0)'
    stop_nginx
fi

# ---------- 2. DetectionOnly + JSON 审计 ----------
echo "== detection"
D="$WORK/detection"
mkdir -p "$D/html" "$D/run/tmp"
cat > "$D/detect.conf" <<EOF
SecRuleEngine DetectionOnly
SecRequestBodyAccess On
SecAuditEngine RelevantOnly
SecAuditLog $D/audit.log
SecAuditLogFormat JSON
SecAuditLogParts ABIJDEFHZ
SecRule ARGS "@rx attack" "id:1001,phase:2,deny,status:403,log,msg:'coraza demo: attack parameter'"
EOF
render_nginx_conf "$D/nginx.conf" 18581 "$D/detect.conf" "$D/html" "$D/run/tmp" "$D/error.log"
if start_nginx detection "$D" 18581; then
    expect_eq "DetectionOnly 攻击返回 200" 200 "$(http_code 'http://127.0.0.1:18581/?q=attack')"
    if python3 - "$D/audit.log" <<'PY'
import json, sys
ids = set()
lines = 0
for line in open(sys.argv[1]):
    line = line.strip()
    if not line:
        continue
    obj = json.loads(line)
    lines += 1
    messages = list(obj.get("messages", []))
    messages.extend(obj.get("transaction", {}).get("messages", []))
    for m in messages:
        text = m.get("error_message", "")
        if '[id "1001"]' in text:
            ids.add("1001")
sys.exit(0 if lines > 0 and ids else 1)
PY
    then ok "DetectionOnly 审计日志是合法 JSON lines 且含规则 1001"; else bad "DetectionOnly 审计日志缺少规则 1001 或 JSON 非法"; fi
    stop_nginx
fi

# ---------- 3. OWASP CRS 4.x（share/coraza-crs.conf.example） ----------
echo "== crs"
D="$WORK/crs"
mkdir -p "$D/html" "$D/run/tmp" "$D/data"
cp "$CRS_SRC/crs-setup.conf.example" "$D/crs-setup.conf"
cp "$HERE/coraza-crs.conf.example" "$D/crs.conf"
replace "$D/crs.conf" CORAZA_CONF "$CORAZA_CONF"
replace "$D/crs.conf" DATA_DIR "$D/data"
replace "$D/crs.conf" AUDIT_LOG "$D/audit.log"
replace "$D/crs.conf" CRS_SETUP "$D/crs-setup.conf"
replace "$D/crs.conf" CRS_DIR "$CRS_SRC"
render_nginx_conf "$D/nginx.conf" 18582 "$D/crs.conf" "$D/html" "$D/run/tmp" "$D/error.log"
if start_nginx crs "$D" 18582; then
    expect_eq "crs 正常请求" 200 "$(http_code http://127.0.0.1:18582/)"
    expect_eq "crs SQLi" 403 "$(http_code 'http://127.0.0.1:18582/?id=1%27%20or%20%271%27=%271')"
    expect_eq "crs XSS" 403 "$(http_code 'http://127.0.0.1:18582/?q=%3Cscript%3Ealert(1)%3C%2Fscript%3E')"
    expect_eq "crs LFI" 403 "$(http_code 'http://127.0.0.1:18582/?file=..%2f..%2f..%2f..%2fetc%2fpasswd')"
    expect_eq "crs POST SQLi" 403 "$(http_code -X POST --data "user=admin'--" http://127.0.0.1:18582/)"
    expect_eq "crs sqlmap UA" 403 "$(http_code -A 'sqlmap/1.8' http://127.0.0.1:18582/)"
    expect_contains "crs error.log 有 libcoraza 加载日志" "$D/error.log" \
        'coraza: libcoraza.so loaded via dynlib_open (libcoraza 1.9.0)'
    if python3 - "$D/audit.log" <<'PY'
import json, sys
ids = set()
lines = 0
for line in open(sys.argv[1]):
    line = line.strip()
    if not line:
        continue
    obj = json.loads(line)
    lines += 1
    messages = list(obj.get("messages", []))
    messages.extend(obj.get("transaction", {}).get("messages", []))
    for m in messages:
        text = m.get("error_message", "")
        for rid in ("942100", "949110"):
            if f'[id "{rid}"]' in text:
                ids.add(rid)
sys.exit(0 if lines > 0 and {"942100", "949110"} <= ids else 1)
PY
    then ok "crs JSON 审计日志含规则 942100 / 949110"; else bad "crs JSON 审计日志缺少 942100 / 949110 或 JSON 非法"; fi
    stop_nginx
fi

echo
echo "== 汇总: PASS=$PASS FAIL=$FAIL"
[ "$FAIL" -eq 0 ]
