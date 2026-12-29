#!/usr/bin/env bash
# ModSecurity + PHP 联合 demo：nginx 反代到真实 PHP 后端（PHP built-in server），
# 验证 API JSON 策略、JSON 解析限制、上传 / PHP2Shell 虚拟补丁以及
# “被 WAF 拦截的请求没有到达 PHP 后端”。
#
# 依赖：
#   NGINX_TREE   已编好 modsecurity 的 nginx 安装树（dynamic / static 均可）
#   MS_SRC       解压后的 libmodsecurity 源码（modsecurity.conf-recommended、unicode.mapping）
#   PHP_BIN      phprt 编出的 PHP（或系统 php），>= 8.x 即可
#   CRS_SRC      OWASP CRS 4.32.0+（或 4.25.3+ LTS）源码目录
#
# 用法：
#   NGINX_TREE=... MS_SRC=... PHP_BIN=/path/to/php CRS_SRC=... bash php-demo.sh
set -euo pipefail

HERE="$(cd "$(dirname "${BASH_SOURCE[0]}")" && pwd)"
NGINX_TREE="${NGINX_TREE:-/tmp/opencode/ms-tree/.phprt/nginx-1.31.11}"
MS_SRC="${MS_SRC:-/tmp/opencode/ms-src/modsecurity-v3.0.19}"
CRS_SRC="${CRS_SRC:-/tmp/opencode/crs/coreruleset-4.32.0}"
WORK="${WORK:-/tmp/opencode/modsec-php-demo}"
PHP_BIN="${PHP_BIN:-}"

if [ -z "$PHP_BIN" ]; then
    PHP_BIN="$(command -v php || true)"
fi
[ -n "$PHP_BIN" ] && [ -x "$PHP_BIN" ] || {
    echo "需要 PHP_BIN=/path/to/php（phprt 编出的树可用 .phprt/php-8.x.y/bin/php）" >&2; exit 1
}
[ -x "$NGINX_TREE/sbin/nginx" ] || { echo "缺少 $NGINX_TREE/sbin/nginx（设置 NGINX_TREE）" >&2; exit 1; }
[ -f "$MS_SRC/modsecurity.conf-recommended" ] || { echo "缺少 MS_SRC/modsecurity.conf-recommended: $MS_SRC" >&2; exit 1; }
[ -f "$CRS_SRC/crs-setup.conf.example" ] || { echo "缺少 CRS_SRC/crs-setup.conf.example: $CRS_SRC" >&2; exit 1; }

if [ -e "$WORK" ]; then
    chmod -R u+w "$WORK" 2>/dev/null || true
    rm -rf "$WORK"
fi
mkdir -p "$WORK"

if [ -f "$NGINX_TREE/modules/ngx_http_modsecurity_module.so" ]; then
    MODE_NAME=dynamic
    LOAD_MODULE="load_module $NGINX_TREE/modules/ngx_http_modsecurity_module.so;"
else
    if "$NGINX_TREE/sbin/nginx" -V 2>&1 | grep -q -- '--add-module=.*/modsecurity'; then
        MODE_NAME=static
        LOAD_MODULE="# static build: ModSecurity compiled into nginx"
    else
        echo "无法判断 $NGINX_TREE 是 dynamic 还是 static ModSecurity 构建" >&2
        exit 1
    fi
fi

DEST="$WORK/dest"
DEST="$DEST" MODE=On MS_SRC="$MS_SRC" CRS_SRC="$CRS_SRC" \
    sh "$HERE/install-crs.sh" >/dev/null

PASS=0
FAIL=0
ok()  { PASS=$((PASS + 1)); printf 'PASS  %s\n' "$*"; }
bad() { FAIL=$((FAIL + 1)); printf 'FAIL  %s\n' "$*" >&2; }
expect_eq() { if [ "$2" = "$3" ]; then ok "$1 ($2)"; else bad "$1：期望 $2，实际 $3"; fi; }
replace() {
    local file="$1" key="$2" value="$3" esc
    esc="$(printf '%s' "$value" | sed -e 's/[\\&|]/\\&/g')"
    sed -i "s|@${key}@|${esc}|g" "$file"
}
expect_contains_file() { if grep -qF -- "$3" "$2" 2>/dev/null; then ok "$1"; else bad "$1：$2 缺少 '$3'"; fi; }
expect_not_contains_file() { if grep -qF -- "$3" "$2" 2>/dev/null; then bad "$1：$2 不应包含 '$3'"; else ok "$1"; fi; }
audit_has() { # 文件 ID...
    local log="$1"; shift
    python3 - "$log" "$@" <<'PY'
import json, re, sys
path, want = sys.argv[1], set(sys.argv[2:])
ids = set()
try:
    for line in open(path):
        line = line.strip()
        if not line:
            continue
        obj = json.loads(line)
        tr = obj.get("transaction", obj)
        msgs = list(obj.get("messages", [])) + list(tr.get("messages", []))
        for m in msgs:
            d = m.get("details", {})
            rid = d.get("ruleId") or d.get("id")
            if rid is not None:
                ids.add(str(rid))
            ids.update(re.findall(r'\[id "([^"]+)"\]', m.get("error_message", "")))
except FileNotFoundError:
    sys.exit(1)
sys.exit(0 if ids & want else 1)
PY
}

cat > "$WORK/router.php" <<'PHP'
<?php
$marker = getenv('PHP_DEMO_MARKER');
if ($marker !== false && $marker !== '') {
    $uri = $_SERVER['REQUEST_URI'] ?? '';
    file_put_contents($marker, ($_SERVER['REQUEST_METHOD'] ?? '') . ' ' . $uri . "\n", FILE_APPEND | LOCK_EX);
}
header('Content-Type: application/json');
echo json_encode([
    'ok' => true,
    'method' => $_SERVER['REQUEST_METHOD'] ?? '',
    'uri' => $_SERVER['REQUEST_URI'] ?? '',
]);
PHP

BACKEND_PORT=18640
PHP_PID=""
NGINX_PID=""
NGINX_CONF=""
RUN_DIR=""
cleanup() {
    if [ -n "$NGINX_PID" ] && [ -f "$NGINX_PID" ]; then
        "$NGINX_TREE/sbin/nginx" -p "$RUN_DIR" -c "$NGINX_CONF" -s stop 2>/dev/null || true
    fi
    if [ -n "$PHP_PID" ]; then
        kill "$PHP_PID" 2>/dev/null || true
        wait "$PHP_PID" 2>/dev/null || true
    fi
}
trap cleanup EXIT

echo "== nginx tree: mode=$MODE_NAME; PHP: $("$PHP_BIN" -r 'echo PHP_VERSION;' 2>/dev/null)"
export PHP_DEMO_MARKER="$WORK/reached.log"
: > "$PHP_DEMO_MARKER"
"$PHP_BIN" -d session.upload_progress.enabled=0 -S "127.0.0.1:$BACKEND_PORT" "$WORK/router.php" \
    > "$WORK/php-server.log" 2>&1 &
PHP_PID=$!
for i in $(seq 1 50); do
    code=$(curl -s -o /dev/null -w '%{http_code}' --max-time 1 "http://127.0.0.1:$BACKEND_PORT/health" || true)
    [ "$code" = "200" ] && break
    sleep 0.1
done
[ "${code:-000}" = "200" ] || { echo "PHP built-in server 未就绪" >&2; cat "$WORK/php-server.log" >&2; exit 1; }

render_rules() { # 模板 目标 data_dir audit_log upload_dir
    local tpl="$1" dst="$2" data="$3" audit="$4" upload="$5"
    cp "$HERE/$tpl" "$dst"
    replace "$dst" DEST "$DEST"
    replace "$dst" DATA_DIR "$data"
    replace "$dst" AUDIT_LOG "$audit"
    replace "$dst" UPLOAD_DIR "$upload"
}
render_nginx() { # 目录 端口 规则文件 错误日志
    local d="$1" port="$2" rules="$3" err="$4"
    cp "$HERE/nginx-proxy.conf.example" "$d/nginx.conf"
    replace "$d/nginx.conf" LOAD_MODULE "$LOAD_MODULE"
    replace "$d/nginx.conf" ERROR_LOG "$err"
    replace "$d/nginx.conf" TMP_DIR "$d/run/tmp"
    replace "$d/nginx.conf" PORT "$port"
    replace "$d/nginx.conf" SERVER_NAME "example.test"
    replace "$d/nginx.conf" RULES_FILE "$rules"
    replace "$d/nginx.conf" BACKEND_PORT "$BACKEND_PORT"
}
start_nginx() { # 目录 端口
    local d="$1" port="$2" i code
    mkdir -p "$d/run/tmp"
    NGINX_CONF="$d/nginx.conf"
    RUN_DIR="$d/run"
    "$NGINX_TREE/sbin/nginx" -p "$RUN_DIR" -t -c "$NGINX_CONF" >"$d/nginx-t.log" 2>&1 || {
        cat "$d/nginx-t.log" >&2; bad "nginx -t 失败"; return 1
    }
    "$NGINX_TREE/sbin/nginx" -p "$RUN_DIR" -c "$NGINX_CONF"
    NGINX_PID="$d/run/tmp/nginx.pid"
    for i in $(seq 1 50); do
        code=$(curl -s -o /dev/null -w '%{http_code}' --max-time 1 -H 'Host: example.test' "http://127.0.0.1:$port/health" || true)
        [ "$code" = "200" ] && return 0
        sleep 0.1
    done
    bad "nginx 未就绪"
    cat "$d/error.log" >&2 || true
    return 1
}
stop_nginx() {
    if [ -n "$NGINX_PID" ] && [ -f "$NGINX_PID" ]; then
        "$NGINX_TREE/sbin/nginx" -p "$RUN_DIR" -c "$NGINX_CONF" -s stop 2>/dev/null || true
        local i
        for i in $(seq 1 50); do [ -f "$NGINX_PID" ] || break; sleep 0.1; done
    fi
    NGINX_PID=""
}
http_code() {
    curl -s -o /dev/null -w '%{http_code}' --max-time 5 -H 'Host: example.test' "$@"
}
reset_marker() { : > "$PHP_DEMO_MARKER"; }

mkdir -p "$WORK/upload"
printf 'hello php backend\n' > "$WORK/valid.txt"
python3 - <<'PY' > "$WORK/deep.json"
n = 40
print('{"a":' * n + '1' + '}' * n, end='')
PY
python3 - <<'PY' > "$WORK/many.json"
import json
print(json.dumps({f"k{i}": "v" for i in range(30)}), end='')
PY
python3 - <<'PY' > "$WORK/big.json"
print('{"x":"' + 'a' * 16000 + '"}', end='')
PY
python3 - <<'PY' > "$WORK/big.bin"
import sys
sys.stdout.write('A' * 70000)
PY

# ============================================================
# 场景 A：API JSON 策略 + JSON 解析限制（真实 PHP 后端）
# ============================================================
echo "== api-json (PHP backend, ModSecurity)"
A="$WORK/api"
mkdir -p "$A/data" "$WORK/upload"
render_rules modsec-api-json.conf.example "$A/api.conf" "$A/data" "$A/audit.log" "$WORK/upload"
render_nginx "$A" 18650 "$A/api.conf" "$A/error.log"
if start_nginx "$A" 18650; then
    base=http://127.0.0.1:18650
    reset_marker
    code=$(http_code -X POST -H 'Content-Type: application/json' --data '{"name":"ok"}' "$base/api/items?case=valid")
    expect_eq "api-json 合法 JSON 请求 200" 200 "$code"
    expect_contains_file "api-json 合法请求到达 PHP" "$PHP_DEMO_MARKER" "POST /api/items?case=valid"

    code=$(http_code -X POST -H 'Content-Type: application/json' --data "{\"id\":\"1' OR '1'='1\"}" "$base/api/items?case=sqli")
    expect_eq "api-json JSON 内 SQLi 403" 403 "$code"
    expect_not_contains_file "api-json SQLi 请求未到达 PHP" "$PHP_DEMO_MARKER" "case=sqli"
    if audit_has "$A/audit.log" 942100; then ok "api-json 审计日志含 942100"; else bad "api-json 审计日志缺少 942100"; fi
    if audit_has "$A/audit.log" 949110; then ok "api-json 审计日志含 949110"; else bad "api-json 审计日志缺少 949110"; fi

    code=$(http_code -X POST -H 'Content-Type: text/plain' --data "{\"id\":\"1' OR '1'='1\"}" "$base/api/items?case=ct")
    expect_eq "api-json text/plain 伪装 JSON 415" 415 "$code"
    expect_not_contains_file "api-json text/plain 请求未到达 PHP" "$PHP_DEMO_MARKER" "case=ct"

    code=$(http_code -X POST --data-binary '{"name":"ok"}' -H 'Content-Type:' "$base/api/items?case=noct")
    expect_eq "api-json 缺少 Content-Type 415" 415 "$code"
    expect_not_contains_file "api-json 缺 Content-Type 请求未到达 PHP" "$PHP_DEMO_MARKER" "case=noct"

    code=$(http_code -X POST -H 'Content-Type: application/json' --data-binary "@$WORK/deep.json" "$base/api/items?case=deep")
    expect_eq "api-json 深层嵌套 JSON 被拒（400）" 400 "$code"
    expect_not_contains_file "api-json 深层 JSON 未到达 PHP" "$PHP_DEMO_MARKER" "case=deep"
    if audit_has "$A/audit.log" 200002; then ok "api-json 深层 JSON 审计含 200002"; else bad "api-json 深层 JSON 审计缺少 200002"; fi

    code=$(http_code -X POST -H 'Content-Type: application/json' --data-binary "@$WORK/many.json" "$base/api/items?case=many")
    expect_eq "api-json 参数超限 JSON 被拒（400）" 400 "$code"
    expect_not_contains_file "api-json 参数超限未到达 PHP" "$PHP_DEMO_MARKER" "case=many"
    if audit_has "$A/audit.log" 200002; then ok "api-json 参数超限审计含 200002"; else bad "api-json 参数超限审计缺少 200002"; fi

    code=$(http_code -X POST -H 'Content-Type: application/json' --data-binary "@$WORK/big.json" "$base/api/items?case=big")
    expect_eq "api-json 超限请求体被拒（ModSecurity 返回 403）" 403 "$code"
    expect_not_contains_file "api-json 超大请求体未到达 PHP" "$PHP_DEMO_MARKER" "case=big"
    stop_nginx
fi

# ============================================================
# 场景 B：上传 / PHP2Shell 缓解（真实 PHP 后端）
# ============================================================
echo "== upload-php / php2shell (PHP backend, ModSecurity)"
B="$WORK/upload-run"
mkdir -p "$B/data" "$WORK/upload"
render_rules modsec-upload-php.conf.example "$B/upload.conf" "$B/data" "$B/audit.log" "$WORK/upload"
render_nginx "$B" 18651 "$B/upload.conf" "$B/error.log"
if start_nginx "$B" 18651; then
    base=http://127.0.0.1:18651
    reset_marker
    code=$(http_code -F "file=@$WORK/valid.txt;filename=ok.txt" "$base/upload?case=ok")
    expect_eq "upload-php 合法上传 200" 200 "$code"
    expect_contains_file "upload-php 合法上传到达 PHP" "$PHP_DEMO_MARKER" "POST /upload?case=ok"

    code=$(http_code -F "file=@$WORK/valid.txt;filename=shell.php" "$base/upload?case=shell")
    expect_eq "upload-php shell.php 被拦（403）" 403 "$code"
    expect_not_contains_file "upload-php shell.php 未到达 PHP" "$PHP_DEMO_MARKER" "case=shell"
    if audit_has "$B/audit.log" 933110; then ok "upload-php shell.php 审计含 933110"; else bad "upload-php shell.php 审计缺少 933110"; fi

    code=$(http_code -X POST -H 'X-Filename: shell.php\' --data 'x' "$base/upload?case=bs")
    expect_eq "upload-php 尾部反斜杠上传名被拦（403）" 403 "$code"
    expect_not_contains_file "upload-php 反斜杠上传名未到达 PHP" "$PHP_DEMO_MARKER" "case=bs"
    if audit_has "$B/audit.log" 933110; then ok "upload-php 反斜杠审计含 933110"; else bad "upload-php 反斜杠审计缺少 933110"; fi

    code=$(http_code -F "file=@$WORK/valid.txt;filename=shell.php::\$DATA" "$base/upload?case=ads")
    expect_eq "upload-php shell.php::\$DATA 被拦（403）" 403 "$code"
    expect_not_contains_file "upload-php ADS 上传名未到达 PHP" "$PHP_DEMO_MARKER" "case=ads"

    code=$(http_code -F "file=@$WORK/valid.txt;filename=ok.txt" "$base/no-upload?case=nomp")
    expect_eq "upload-php /no-upload 的 multipart 被拦（403）" 403 "$code"
    expect_not_contains_file "upload-php /no-upload 请求未到达 PHP" "$PHP_DEMO_MARKER" "case=nomp"
    if audit_has "$B/audit.log" 30020; then ok "upload-php /no-upload 审计含 30020"; else bad "upload-php /no-upload 审计缺少 30020"; fi

    code=$(http_code -F "PHP_SESSION_UPLOAD_PROGRESS=1" -F "file=@$WORK/valid.txt;filename=ok.txt" \
        -b 'PHPSESSID=abc' "$base/upload?case=p2s")
    expect_eq "upload-php PHP2Shell 虚拟补丁拦截（403）" 403 "$code"
    expect_not_contains_file "upload-php PHP2Shell 请求未到达 PHP" "$PHP_DEMO_MARKER" "case=p2s"
    if audit_has "$B/audit.log" 30021; then ok "upload-php PHP2Shell 审计含 30021"; else bad "upload-php PHP2Shell 审计缺少 30021"; fi

    code=$(http_code -F "file=@$WORK/big.bin;filename=big.txt" "$base/upload?case=big")
    expect_eq "upload-php 超大上传被拒（ModSecurity 返回 403）" 403 "$code"
    expect_not_contains_file "upload-php 超大上传未到达 PHP" "$PHP_DEMO_MARKER" "case=big"
    stop_nginx
fi

echo
echo "== 汇总: PASS=$PASS FAIL=$FAIL"
[ "$FAIL" -eq 0 ]
