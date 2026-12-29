#!/usr/bin/env bash
# 本地自测/演示脚本：逐场景渲染配置、启动真实 nginx + ModSecurity、curl 断言。
#
# 只在 /tmp 下工作（默认 /tmp/opencode/modsecurity-share-demo），不写仓库 CI 记录。
# 依赖外部准备好的三样东西（phprt 只编译，不负责这些）：
#   NGINX_TREE  已编好 nginx 模块的安装树，含 sbin/nginx 和
#               modules/ngx_http_modsecurity_module.so
#   MS_SRC      解压后的 libmodsecurity 源码目录（modsecurity.conf-recommended、
#               unicode.mapping）
#   CRS_SRC     解压后的 OWASP CRS 4.32.0 源码目录（crs-setup.conf.example 等）
#
# 用法：
#   NGINX_TREE=/tmp/opencode/nginx-modsec-test/.phprt/nginx-1.31.11 \
#   MS_SRC=/tmp/opencode/ms-intro/modsecurity-v3.0.19 \
#   CRS_SRC=/tmp/opencode/crs/coreruleset-4.32.0 \
#   bash demo.sh
set -euo pipefail

HERE="$(cd "$(dirname "${BASH_SOURCE[0]}")" && pwd)"
NGINX_TREE="${NGINX_TREE:-/tmp/opencode/nginx-modsec-test/.phprt/nginx-1.31.11}"
MS_SRC="${MS_SRC:-/tmp/opencode/ms-intro/modsecurity-v3.0.19}"
CRS_SRC="${CRS_SRC:-/tmp/opencode/crs/coreruleset-4.32.0}"
WORK="${WORK:-/tmp/opencode/modsecurity-share-demo}"

[ -x "$NGINX_TREE/sbin/nginx" ] || { echo "缺少 $NGINX_TREE/sbin/nginx（设置 NGINX_TREE）" >&2; exit 1; }
[ -f "$NGINX_TREE/modules/ngx_http_modsecurity_module.so" ] || {
    echo "缺少 $NGINX_TREE/modules/ngx_http_modsecurity_module.so" >&2; exit 1
}
[ -f "$MS_SRC/modsecurity.conf-recommended" ] || { echo "缺少 $MS_SRC/modsecurity.conf-recommended（设置 MS_SRC）" >&2; exit 1; }
[ -f "$CRS_SRC/crs-setup.conf.example" ] || { echo "缺少 $CRS_SRC/crs-setup.conf.example（设置 CRS_SRC）" >&2; exit 1; }

rm -rf "$WORK"
mkdir -p "$WORK/base"

PASS=0
FAIL=0
ok()  { PASS=$((PASS + 1)); printf 'PASS  %s\n' "$*"; }
bad() { FAIL=$((FAIL + 1)); printf 'FAIL  %s\n' "$*" >&2; }

NGINX_CONF=""
RUN=""
cleanup() {
    if [ -n "${NGINX_CONF:-}" ] && [ -n "${RUN:-}" ] && [ -f "$RUN/tmp/nginx.pid" ]; then
        "$NGINX_TREE/sbin/nginx" -p "$NGINX_TREE" -c "$NGINX_CONF" -s stop 2>/dev/null || true
    fi
}
trap cleanup EXIT

# ---------- 断言辅助 ----------
expect_eq() { # 描述 期望 实际
    if [ "$2" = "$3" ]; then ok "$1 ($2)"; else bad "$1：期望 $2，实际 $3"; fi
}
expect_contains() { # 描述 文件 固定字符串
    if grep -qF -- "$3" "$2" 2>/dev/null; then ok "$1"; else bad "$1：$2 缺少 '$3'"; fi
}
expect_not_contains() { # 描述 文件 固定字符串
    if grep -qF -- "$3" "$2" 2>/dev/null; then bad "$1：$2 不应包含 '$3'"; else ok "$1"; fi
}
expect_file() { # 描述 路径
    if [ -f "$2" ]; then ok "$1"; else bad "$1：缺少文件 $2"; fi
}
expect_valid_json_lines() { # 描述 审计日志
    if python3 - "$2" <<'PY'
import json, sys
n = 0
for line in open(sys.argv[1]):
    line = line.strip()
    if not line:
        continue
    json.loads(line)
    n += 1
sys.exit(0 if n > 0 else 1)
PY
    then ok "$1"; else bad "$1：$2 不是合法 JSON lines"; fi
}
expect_audit_id() { # 描述 审计日志 规则ID
    if python3 - "$2" "$3" <<'PY'
import json, sys
path, want = sys.argv[1], sys.argv[2]
found = []
for line in open(path):
    line = line.strip()
    if not line:
        continue
    obj = json.loads(line)
    tr = obj.get("transaction", obj)
    for m in tr.get("messages", []):
        d = m.get("details", {})
        rid = d.get("ruleId") or d.get("id")
        if rid is not None:
            found.append(str(rid))
sys.exit(0 if want in found else 1)
PY
    then ok "$1"; else bad "$1：$2 中没有 ruleId=$3"; fi
}
set_cfg() { # config.env KEY VALUE
    local key=$1 value=$2
    sed -i "s|^${key}=.*|${key}=${value}|" "$CONF"
}

# ---------- install-crs.sh 检查 ----------
echo "== install-crs.sh"
DEST="$WORK/base" MODE=DetectionOnly MS_SRC="$MS_SRC" CRS_SRC="$CRS_SRC" \
    sh "$HERE/install-crs.sh" >"$WORK/install.log"
expect_file "base modsecurity.conf" "$WORK/base/modsecurity.conf"
expect_file "base unicode.mapping" "$WORK/base/unicode.mapping"
expect_file "crs-setup.conf" "$WORK/base/crs/crs-setup.conf"
expect_file "CRS rules 已复制" "$WORK/base/crs/rules/REQUEST-949-BLOCKING-EVALUATION.conf"
expect_file "CRS .data 已复制" "$WORK/base/crs/rules/lfi-os-files.data"
expect_file "CRS 900 排除文件（去 .example）" "$WORK/base/crs/rules/REQUEST-900-EXCLUSION-RULES-BEFORE-CRS.conf"
expect_file "CRS 999 排除文件（去 .example）" "$WORK/base/crs/rules/RESPONSE-999-EXCLUSION-RULES-AFTER-CRS.conf"
expect_file "CRS plugins empty-config" "$WORK/base/crs/plugins/empty-config.conf"
expect_file "CRS plugins empty-before" "$WORK/base/crs/plugins/empty-before.conf"
expect_file "CRS plugins empty-after" "$WORK/base/crs/plugins/empty-after.conf"
expect_contains "MODE=DetectionOnly 写入 modsecurity.conf" "$WORK/base/modsecurity.conf" "SecRuleEngine DetectionOnly"
expect_contains "unicode.mapping 改为绝对路径" "$WORK/base/modsecurity.conf" "SecUnicodeMapFile $WORK/base/unicode.mapping"

# 升级保留已有排除文件
CHK="$WORK/install-check"
DEST="$CHK" MODE=DetectionOnly MS_SRC="$MS_SRC" CRS_SRC="$CRS_SRC" \
    sh "$HERE/install-crs.sh" >/dev/null
printf '# keep-me-900\n' >> "$CHK/crs/rules/REQUEST-900-EXCLUSION-RULES-BEFORE-CRS.conf"
printf '# keep-me-999\n' >> "$CHK/crs/rules/RESPONSE-999-EXCLUSION-RULES-AFTER-CRS.conf"
printf '# keep-plugin\n' > "$CHK/crs/plugins/custom-config.conf"
printf '# keep-setup\n' >> "$CHK/crs/crs-setup.conf"
DEST="$CHK" MODE=On MS_SRC="$MS_SRC" CRS_SRC="$CRS_SRC" \
    sh "$HERE/install-crs.sh" >/dev/null
expect_contains "升级保留 900 排除文件" "$CHK/crs/rules/REQUEST-900-EXCLUSION-RULES-BEFORE-CRS.conf" "# keep-me-900"
expect_contains "升级保留 999 排除文件" "$CHK/crs/rules/RESPONSE-999-EXCLUSION-RULES-AFTER-CRS.conf" "# keep-me-999"
expect_contains "升级保留自定义插件" "$CHK/crs/plugins/custom-config.conf" "# keep-plugin"
expect_contains "升级保留已有 crs-setup.conf" "$CHK/crs/crs-setup.conf" "# keep-setup"
expect_contains "MODE=On 覆盖 SecRuleEngine" "$CHK/modsecurity.conf" "SecRuleEngine On"

# ---------- 运行辅助 ----------
start_run() { # 名称 场景 端口 MODE [额外 KEY=VALUE...]
    local name=$1 scenario=$2 port=$3 mode=$4
    shift 4
    RUN="$WORK/runs/$name"
    rm -rf "$RUN"
    mkdir -p "$RUN/tmp" "$RUN/root"
    printf 'ok\n' > "$RUN/root/index.html"
    printf 'console.log("ok");\n' > "$RUN/root/app.js"
    CONF="$RUN/config.env"
    cp "$HERE/config.env.example" "$CONF"
    set_cfg DEST "$WORK/base"
    set_cfg CRS_DIR "$WORK/base/crs"
    set_cfg PORT "$port"
    set_cfg BACKEND_PORT "$((port + 200))"
    set_cfg SERVER_NAME "example.test"
    set_cfg UPSTREAM "127.0.0.1"
    set_cfg ROOT "$RUN/root"
    set_cfg MODE "$mode"
    set_cfg PL 1
    set_cfg DETECTION_PL 1
    set_cfg INBOUND_THRESHOLD 5
    set_cfg OUTBOUND_THRESHOLD 4
    set_cfg SAMPLING_PERCENTAGE 100
    set_cfg SKIP_RESPONSE_ANALYSIS 0
    set_cfg AUDIT_LOG "$RUN/audit.log"
    set_cfg ERROR_LOG "$RUN/error.log"
    set_cfg TMP_DIR "$RUN/tmp"
    local kv k v
    for kv in "$@"; do
        k="${kv%%=*}"
        v="${kv#*=}"
        set_cfg "$k" "$v"
    done
    SCENARIO="$scenario"
    PORT="$port"
    BASE_URL="http://127.0.0.1:$PORT"
    sh "$HERE/deploy.sh" "$scenario" "$CONF" >"$RUN/deploy.log"
    NGINX_CONF="$WORK/base/$scenario/nginx.conf"
    if ! "$NGINX_TREE/sbin/nginx" -p "$NGINX_TREE" -t -c "$NGINX_CONF" >"$RUN/nginx-t.log" 2>&1; then
        cat "$RUN/nginx-t.log" >&2
        bad "$name: nginx -t 失败"
        return 1
    fi
    "$NGINX_TREE/sbin/nginx" -p "$NGINX_TREE" -c "$NGINX_CONF"
    local i code
    for i in $(seq 1 50); do
        code=$(curl -s -o /dev/null -w '%{http_code}' --max-time 1 \
            -H 'Host: example.test' "$BASE_URL/healthz" || true)
        if [ "$code" = "200" ]; then
            return 0
        fi
        sleep 0.1
    done
    echo "nginx 未就绪: $name" >&2
    cat "$RUN/error.log" >&2 || true
    return 1
}
stop_run() {
    "$NGINX_TREE/sbin/nginx" -p "$NGINX_TREE" -c "$NGINX_CONF" -s stop 2>/dev/null || true
    local i
    for i in $(seq 1 50); do
        [ -f "$RUN/tmp/nginx.pid" ] || break
        sleep 0.1
    done
    NGINX_CONF=""
}
http_code() { # [curl 参数...]，默认带 Host: example.test
    curl -s -o /dev/null -w '%{http_code}' --max-time 5 \
        -H 'Host: example.test' "$@"
}
HTTP_PORT="${HTTP_PORT:-19000}"
next_port() { HTTP_PORT=$((HTTP_PORT + 10)); }

# ---------- 1. minimal ----------
echo "== minimal"
next_port
start_run minimal minimal "$HTTP_PORT" On
expect_eq "minimal 正常请求" 200 "$(http_code "$BASE_URL/")"
expect_eq "minimal 命中自定义规则" 403 "$(http_code "$BASE_URL/?q=attack")"
expect_contains "minimal error.log 有规则 1001" "$RUN/error.log" '[id "1001"]'
stop_run

# ---------- 2. crs-baseline ----------
echo "== crs-baseline"
next_port
start_run baseline crs-baseline "$HTTP_PORT" On
expect_eq "baseline 正常请求" 200 "$(http_code "$BASE_URL/")"
expect_eq "baseline SQLi" 403 "$(http_code "$BASE_URL/?id=1%27%20or%20%271%27=%271")"
expect_contains "baseline error.log 有 942100" "$RUN/error.log" '[id "942100"]'
expect_contains "baseline error.log 有 949110" "$RUN/error.log" '[id "949110"]'
expect_valid_json_lines "baseline 审计日志是合法 JSON lines" "$RUN/audit.log"
expect_audit_id "baseline 审计日志含 942100" "$RUN/audit.log" 942100
expect_eq "baseline XSS" 403 "$(http_code "$BASE_URL/?q=%3Cscript%3Ealert(1)%3C%2Fscript%3E")"
expect_eq "baseline LFI" 403 "$(http_code "$BASE_URL/?file=..%2f..%2f..%2f..%2fetc%2fpasswd")"
expect_eq "baseline POST SQLi" 403 "$(http_code -X POST --data "user=admin'--" "$BASE_URL/")"
expect_eq "baseline sqlmap UA" 403 "$(http_code -A 'sqlmap/1.8' "$BASE_URL/")"
expect_eq "baseline 默认方法策略拦 PUT（911100）" 403 \
    "$(http_code -X PUT -H 'Content-Type: application/json' --data '{"name":"ok"}' "$BASE_URL/")"
expect_contains "baseline PUT 命中 911100" "$RUN/error.log" '[id "911100"]'
expect_eq "baseline 静态文件" 200 "$(http_code "$BASE_URL/static/app.js")"
expect_eq "baseline 静态文件带攻击参数不被 WAF 拦" 200 \
    "$(http_code "$BASE_URL/static/app.js?q=%3Cscript%3Ealert(1)%3C%2Fscript%3E")"
expect_eq "baseline healthz" 200 "$(http_code "$BASE_URL/healthz")"
expect_eq "baseline healthz 带攻击参数不被 WAF 拦" 200 \
    "$(http_code "$BASE_URL/healthz?q=%3Cscript%3Ealert(1)%3C%2Fscript%3E")"
# Host 为 IP：CRS 920350 命中但分数不足，返回 200
expect_eq "baseline Host=IP 正常请求" 200 \
    "$(curl -s -o /dev/null -w '%{http_code}' --max-time 5 "$BASE_URL/")"
expect_contains "baseline Host=IP 命中 920350" "$RUN/error.log" '[id "920350"]'
stop_run

# 可配置验证：同场景换 PORT + MODE=DetectionOnly
next_port
start_run baseline-detect crs-baseline "$HTTP_PORT" DetectionOnly
expect_eq "baseline 覆盖 MODE=DetectionOnly 后 SQLi 返回 200" 200 \
    "$(http_code "$BASE_URL/?id=1%27%20or%20%271%27=%271")"
expect_contains "DetectionOnly 仍有 942100 日志" "$RUN/error.log" '[id "942100"]'
expect_contains "DetectionOnly 仍有 949110 日志" "$RUN/error.log" '[id "949110"]'
expect_audit_id "DetectionOnly 审计日志含 942100" "$RUN/audit.log" 942100
expect_eq "换 PORT 后正常请求" 200 "$(http_code "$BASE_URL/")"
stop_run

# ---------- 3. crs-observe ----------
echo "== crs-observe"
next_port
start_run observe crs-observe "$HTTP_PORT" DetectionOnly
expect_eq "observe 正常请求" 200 "$(http_code "$BASE_URL/")"
expect_not_contains "observe 正常请求无 949110" "$RUN/error.log" '[id "949110"]'
expect_not_contains "observe 正常请求无 942100" "$RUN/error.log" '[id "942100"]'
expect_eq "observe SQLi 不拦返回 200" 200 \
    "$(http_code "$BASE_URL/?id=1%27%20or%20%271%27=%271")"
expect_contains "observe 日志有检测规则 942100" "$RUN/error.log" '[id "942100"]'
expect_contains "observe 日志有 949110" "$RUN/error.log" '[id "949110"]'
stop_run

# ---------- 4. crs-tuning ----------
echo "== crs-tuning"
next_port
start_run tuning crs-tuning "$HTTP_PORT" On
expect_eq "tuning /editor/save 富文本 XSS 放行" 200 \
    "$(http_code -X POST --data 'content=%3Cscript%3Ealert(1)%3C%2Fscript%3E' "$BASE_URL/editor/save")"
expect_eq "tuning /comment 同样载荷仍拦" 403 \
    "$(http_code -X POST --data 'content=%3Cscript%3Ealert(1)%3C%2Fscript%3E' "$BASE_URL/comment")"
expect_eq "tuning Host=IP 正常请求" 200 \
    "$(curl -s -o /dev/null -w '%{http_code}' --max-time 5 "$BASE_URL/")"
expect_not_contains "tuning 不含已移除的 920350" "$RUN/error.log" '[id "920350"]'
expect_eq "tuning 其他攻击仍拦（SQLi）" 403 \
    "$(http_code "$BASE_URL/?id=1%27%20or%20%271%27=%271")"
expect_contains "tuning SQLi 日志 942100" "$RUN/error.log" '[id "942100"]'
stop_run

# ---------- 5. crs-threshold ----------
echo "== crs-threshold"
next_port
start_run threshold-100 crs-threshold "$HTTP_PORT" On INBOUND_THRESHOLD=100
expect_eq "threshold=100 时 SQLi 返回 200" 200 \
    "$(http_code "$BASE_URL/?id=1%27%20or%20%271%27=%271")"
expect_contains "threshold=100 日志有检测规则 942100" "$RUN/error.log" '[id "942100"]'
expect_not_contains "threshold=100 无 949110" "$RUN/error.log" '[id "949110"]'
stop_run
next_port
start_run threshold-5 crs-threshold "$HTTP_PORT" On INBOUND_THRESHOLD=5
expect_eq "threshold=5 时 SQLi 返回 403" 403 \
    "$(http_code "$BASE_URL/?id=1%27%20or%20%271%27=%271")"
expect_contains "threshold=5 日志有 949110" "$RUN/error.log" '[id "949110"]'
stop_run

# ---------- 6. crs-pl ----------
# PL2 专属 payload：<a href=x> 只命中 PL2 规则（941150/941320）
PL2_PAYLOAD='/?q=%3Ca%20href%3Dx%3E'
echo "== crs-pl"
next_port
start_run pl-detect2 crs-pl "$HTTP_PORT" On PL=1 DETECTION_PL=2
expect_eq "PL1 blocking / PL2 detection 时 payload 返回 200" 200 "$(http_code "$BASE_URL$PL2_PAYLOAD")"
expect_contains "PL2 检测规则 941150 已记录" "$RUN/error.log" '[id "941150"]'
expect_contains "PL2 检测规则 941320 已记录" "$RUN/error.log" '[id "941320"]'
expect_not_contains "PL2 detection 不计分，无 949110" "$RUN/error.log" '[id "949110"]'
stop_run
next_port
start_run pl-block2 crs-pl "$HTTP_PORT" On PL=2 DETECTION_PL=2
expect_eq "PL2 blocking 时同一 payload 返回 403" 403 "$(http_code "$BASE_URL$PL2_PAYLOAD")"
expect_contains "PL2 blocking 命中 941320" "$RUN/error.log" '[id "941320"]'
expect_contains "PL2 blocking 命中 949110" "$RUN/error.log" '[id "949110"]'
stop_run

# ---------- 7. crs-sampling ----------
echo "== crs-sampling"
next_port
start_run sampling-0 crs-sampling "$HTTP_PORT" On SAMPLING_PERCENTAGE=0
expect_eq "sampling=0 时 SQLi 返回 200" 200 \
    "$(http_code "$BASE_URL/?id=1%27%20or%20%271%27=%271")"
expect_not_contains "sampling=0 无 CRS 检测规则日志" "$RUN/error.log" '[id "942100"]'
expect_not_contains "sampling=0 无 949110" "$RUN/error.log" '[id "949110"]'
stop_run
next_port
start_run sampling-100 crs-sampling "$HTTP_PORT" On SAMPLING_PERCENTAGE=100
expect_eq "sampling=100 时 SQLi 返回 403" 403 \
    "$(http_code "$BASE_URL/?id=1%27%20or%20%271%27=%271")"
expect_contains "sampling=100 命中 942100" "$RUN/error.log" '[id "942100"]'
expect_contains "sampling=100 命中 949110" "$RUN/error.log" '[id "949110"]'
stop_run

# ---------- 8. crs-response ----------
echo "== crs-response"
next_port
start_run response-check crs-response "$HTTP_PORT" On SKIP_RESPONSE_ANALYSIS=0
LEAK_OUT="$RUN/leak.out"
if code=$(curl -s -S -o "$LEAK_OUT" -w '%{http_code}' --max-time 5 \
    -H 'Host: example.test' "$BASE_URL/leak" 2>"$RUN/leak.err"); then
    leak_rc=0
else
    leak_rc=$?
fi
if [ "$leak_rc" -ne 0 ] || [ "${code:-000}" = "000" ]; then
    ok "crs-response 出站规则命中后截断响应（curl rc=$leak_rc，status=${code:-000}）"
else
    bad "crs-response 期望响应被截断，实际 rc=$leak_rc status=$code"
fi
if [ ! -s "$LEAK_OUT" ]; then
    ok "crs-response 泄露响应体未到达客户端"
else
    bad "crs-response 客户端仍收到响应体"
fi
expect_contains "crs-response 日志有出站规则 951230" "$RUN/error.log" '[id "951230"]'
expect_contains "crs-response 日志有 959100" "$RUN/error.log" '[id "959100"]'
expect_valid_json_lines "crs-response 审计日志是合法 JSON lines" "$RUN/audit.log"
expect_audit_id "crs-response 审计日志含 951230" "$RUN/audit.log" 951230
expect_eq "crs-response 正常请求 200" 200 "$(http_code "$BASE_URL/")"
stop_run
next_port
start_run response-skip crs-response "$HTTP_PORT" On SKIP_RESPONSE_ANALYSIS=1
expect_eq "SKIP_RESPONSE_ANALYSIS=1 时 /leak 返回 200" 200 "$(http_code "$BASE_URL/leak")"
curl -s --max-time 5 -H 'Host: example.test' -o "$RUN/leak-body.txt" "$BASE_URL/leak"
expect_contains "SKIP_RESPONSE_ANALYSIS=1 仍返回响应体" \
    "$RUN/leak-body.txt" "You have an error in your SQL syntax"
expect_not_contains "SKIP_RESPONSE_ANALYSIS=1 无 951230" "$RUN/error.log" '[id "951230"]'
stop_run

# ---------- 9. api-rest ----------
echo "== api-rest"
next_port
start_run api-rest api-rest "$HTTP_PORT" On
expect_eq "api-rest PUT 合法 JSON" 200 \
    "$(http_code -X PUT -H 'Content-Type: application/json' --data '{"name":"ok"}' "$BASE_URL/api/items/1")"
expect_eq "api-rest PATCH 合法 JSON" 200 \
    "$(http_code -X PATCH -H 'Content-Type: application/json' --data '{"name":"ok"}' "$BASE_URL/api/items/1")"
expect_eq "api-rest DELETE" 200 "$(http_code -X DELETE "$BASE_URL/api/items/1")"
expect_eq "api-rest GET" 200 "$(http_code "$BASE_URL/api/items")"
expect_eq "api-rest PUT JSON 内 SQLi" 403 \
    "$(http_code -X PUT -H 'Content-Type: application/json' --data "{\"id\":\"1' OR '1'='1\"}" "$BASE_URL/api/items/1")"
expect_contains "api-rest JSON SQLi 命中 942100" "$RUN/error.log" '[id "942100"]'
expect_eq "api-rest 非 JSON Content-Type 被拒" 403 \
    "$(http_code -X PUT -H 'Content-Type: text/plain' --data 'hello' "$BASE_URL/api/items/1")"
expect_contains "api-rest 非 JSON 命中 920420" "$RUN/error.log" '[id "920420"]'
stop_run

# ---------- 10. crs-plugin ----------
echo "== crs-plugin"
next_port
start_run plugin crs-plugin "$HTTP_PORT" On
expect_eq "crs-plugin 正常请求" 200 "$(http_code "$BASE_URL/")"
expect_contains "crs-plugin 插件顺序为 config-before-after" \
    "$RUN/error.log" 'plugin order ok: config-before-after'
expect_not_contains "crs-plugin 无顺序错误" "$RUN/error.log" 'plugin order broken'
stop_run

echo
echo "== 汇总: PASS=$PASS FAIL=$FAIL"
[ "$FAIL" -eq 0 ]
