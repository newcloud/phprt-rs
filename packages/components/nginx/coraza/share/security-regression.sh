#!/usr/bin/env bash
# OWASP CRS 4.32 / 4.25.3 安全回归示例（Coraza + CRS）
#
# 覆盖 2026-12-22 CRS 安全公告中的可回归项：
#   - 版本检查：必须 >= 4.32.0，或 4.25.x >= 4.25.3 LTS
#   - PL2 多参数 SQLi 绕过：?a=1' or 1=1--&b=a=b -> 403（942133/942134 等）
#   - 上传扩展名尾部反斜杠/冒号绕过：X-Filename shell.php\ / shell.php::$DATA -> 403（933110）
#   - Unicode 行/段分隔符文件名：/%E2%80%A8x -> 403（921290）
#   - 注意：CRS 4.32 的 8 个 PCRE match-limit/ReDoS 回归主要影响
#     libmodsecurity3/v2（Coraza 用 RE2，无 match limit）；ModSecurity 部署需在
#     CRS 之后加 TX:MSC_PCRE_LIMITS_EXCEEDED 兜底规则，本脚本只测 Coraza。
#
# 用法：
#   NGINX_TREE=... CRS_SRC=... CORAZA_CONF=... bash security-regression.sh
set -euo pipefail

HERE="$(cd "$(dirname "${BASH_SOURCE[0]}")" && pwd)"
NGINX_TREE="${NGINX_TREE:-/tmp/opencode/nginx-coraza-test/.phprt/nginx-1.31.11}"
CRS_SRC="${CRS_SRC:-/tmp/opencode/crs/coreruleset-4.32.0}"
CORAZA_CONF="${CORAZA_CONF:-/tmp/opencode/coraza-src/coraza.conf-recommended}"
WORK="${WORK:-/tmp/opencode/coraza-security-regression}"

[ -x "$NGINX_TREE/sbin/nginx" ] || { echo "缺少 $NGINX_TREE/sbin/nginx（设置 NGINX_TREE）" >&2; exit 1; }
[ -f "$CRS_SRC/crs-setup.conf.example" ] || { echo "缺少 $CRS_SRC/crs-setup.conf.example（设置 CRS_SRC）" >&2; exit 1; }
[ -f "$CORAZA_CONF" ] || { echo "缺少 $CORAZA_CONF（设置 CORAZA_CONF）" >&2; exit 1; }

if [ -e "$WORK" ]; then
    chmod -R u+w "$WORK" 2>/dev/null || true
    rm -rf "$WORK"
fi
mkdir -p "$WORK"

if [ -f "$NGINX_TREE/modules/ngx_http_coraza_module.so" ]; then
    LOAD_MODULE="load_module $NGINX_TREE/modules/ngx_http_coraza_module.so;"
else
    if "$NGINX_TREE/sbin/nginx" -V 2>&1 | grep -q -- '--add-module=.*/coraza'; then
        LOAD_MODULE="# static build: Coraza compiled into nginx"
    else
        echo "无法判断 $NGINX_TREE 是 dynamic 还是 static Coraza 构建" >&2
        exit 1
    fi
fi

PASS=0
FAIL=0
ok()  { PASS=$((PASS + 1)); printf 'PASS  %s\n' "$*"; }
bad() { FAIL=$((FAIL + 1)); printf 'FAIL  %s\n' "$*" >&2; }
expect_eq() {
    if [ "$2" = "$3" ]; then ok "$1 ($2)"; else bad "$1：期望 $2，实际 $3"; fi
}
replace() {
    local file="$1" key="$2" value="$3" esc
    esc="$(printf '%s' "$value" | sed -e 's/[\\&|]/\\&/g')"
    sed -i "s|@${key}@|${esc}|g" "$file"
}
audit_has() { # 审计日志 ID...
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
        msgs = list(obj.get("messages", [])) + list(obj.get("transaction", {}).get("messages", []))
        for m in msgs:
            for rid in re.findall(r'\[id "([^"]+)"\]', m.get("error_message", "")):
                ids.add(rid)
except FileNotFoundError:
    sys.exit(1)
sys.exit(0 if ids & want else 1)
PY
}

# CRS 版本检查：4.32.0+ 或 4.25.3+ LTS。
python3 - "$CRS_SRC" <<'PY' && ok "CRS 版本 >= 4.32.0 或 4.25.3 LTS" || bad "CRS 版本过旧（需要 >= 4.32.0 或 4.25.3 LTS）"
import re, sys, pathlib
root = pathlib.Path(sys.argv[1])
vers = set()
for p in sorted((root / "rules").glob("REQUEST-9*.conf"))[:5]:
    vers.update(re.findall(r"ver:'OWASP_CRS/([0-9]+(?:\.[0-9]+)+)'", p.read_text(errors="ignore")))
def key(v):
    parts = [int(x) for x in v.split(".")]
    return tuple(parts + [0] * (3 - len(parts)))
if not vers:
    sys.exit(1)
v = max(vers, key=key)
k = key(v)
if k >= (4, 32, 0) or (k[0], k[1]) == (4, 25) and k >= (4, 25, 3):
    print(f"CRS 版本: {v}")
    sys.exit(0)
print(f"CRS 版本: {v}", file=sys.stderr)
sys.exit(1)
PY

NGINX_PID=""
NGINX_CONF=""
RUN_DIR=""
cleanup() {
    if [ -n "$NGINX_PID" ] && [ -f "$NGINX_PID" ]; then
        "$NGINX_TREE/sbin/nginx" -p "$RUN_DIR" -c "$NGINX_CONF" -s stop 2>/dev/null || true
    fi
}
trap cleanup EXIT

render_nginx() { # 目录 端口 规则文件
    local d="$1" port="$2" rules="$3"
    mkdir -p "$d/html" "$d/run/tmp"
    printf 'ok\n' > "$d/html/index.html"
    cat > "$d/nginx.conf" <<EOF
$LOAD_MODULE
worker_processes 1;
error_log $d/error.log info;
pid $d/run/tmp/nginx.pid;
events { worker_connections 16; }
http {
    access_log off;
    client_body_temp_path $d/run/tmp/body; proxy_temp_path $d/run/tmp/proxy;
    fastcgi_temp_path $d/run/tmp/fcgi; uwsgi_temp_path $d/run/tmp/uwsgi; scgi_temp_path $d/run/tmp/scgi;
    server {
        listen 127.0.0.1:$port;
        server_name example.test;
        coraza on;
        coraza_rules_file $rules;
        location / { root $d/html; index index.html; }
    }
}
EOF
}
render_crs_conf() { # 目标 数据目录 审计日志
    local dst="$1" data="$2" audit="$3"
    cp "$HERE/coraza-crs.conf.example" "$dst"
    replace "$dst" CORAZA_CONF "$CORAZA_CONF"
    replace "$dst" DATA_DIR "$data"
    replace "$dst" AUDIT_LOG "$audit"
    replace "$dst" CRS_SETUP "$WORK/crs/crs-setup.conf"
    replace "$dst" CRS_DIR "$CRS_SRC"
}
start_nginx() { # 目录 端口
    local d="$1" port="$2" i code
    NGINX_CONF="$d/nginx.conf"
    RUN_DIR="$d/run"
    "$NGINX_TREE/sbin/nginx" -p "$RUN_DIR" -t -c "$NGINX_CONF" >"$d/nginx-t.log" 2>&1 || {
        cat "$d/nginx-t.log" >&2; bad "nginx -t 失败 ($d)"; return 1
    }
    "$NGINX_TREE/sbin/nginx" -p "$RUN_DIR" -c "$NGINX_CONF"
    NGINX_PID="$d/run/tmp/nginx.pid"
    for i in $(seq 1 50); do
        code=$(curl -s -o /dev/null -w '%{http_code}' --max-time 1 -H 'Host: example.test' "http://127.0.0.1:$port/" || true)
        [ "$code" = "200" ] && return 0
        sleep 0.1
    done
    bad "nginx 未就绪 ($d)"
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
http_code() { # [curl 参数...]
    curl -s -o /dev/null -w '%{http_code}' --max-time 5 -H 'Host: example.test' "$@"
}

mkdir -p "$WORK/crs" "$WORK/payload"
cp "$CRS_SRC/crs-setup.conf.example" "$WORK/crs/crs-setup.conf"
printf 'payload\n' > "$WORK/payload/p.txt"

# ---------- PL1：上传尾部字符 / Unicode 行分隔符 ----------
D="$WORK/pl1"
mkdir -p "$D/data"
render_crs_conf "$D/crs.conf" "$D/data" "$D/audit.log"
render_nginx "$D" 18590 "$D/crs.conf"
echo "== CRS 4.32 回归（PL1）"
if start_nginx "$D" 18590; then
    code=$(http_code -X POST -H 'X-Filename: shell.php\' --data 'x' http://127.0.0.1:18590/)
    expect_eq "尾部反斜杠上传名被拦（CRS 933110）" 403 "$code"
    if audit_has "$D/audit.log" 933110; then ok "审计日志含 933110（反斜杠）"; else bad "审计日志缺少 933110（反斜杠）"; fi

    code=$(http_code -X POST -H 'X-Filename: shell.php::$DATA' --data 'x' http://127.0.0.1:18590/)
    expect_eq "冒号/ADS 上传名被拦（CRS 933110）" 403 "$code"
    if audit_has "$D/audit.log" 933110; then ok "审计日志含 933110（ADS）"; else bad "审计日志缺少 933110（ADS）"; fi

    code=$(http_code -F "file=@$WORK/payload/p.txt;filename=shell.php::\$DATA" http://127.0.0.1:18590/)
    expect_eq "multipart 文件名 shell.php::\$DATA 被拦（CRS 933110）" 403 "$code"

    code=$(http_code "http://127.0.0.1:18590/%E2%80%A8x")
    expect_eq "Unicode 行分隔符文件名被拦（CRS 921290）" 403 "$code"
    if audit_has "$D/audit.log" 921290; then ok "审计日志含 921290"; else bad "审计日志缺少 921290"; fi
    stop_nginx
fi

# ---------- PL2：多参数 SQLi 绕过（942133/942134） ----------
D="$WORK/pl2"
mkdir -p "$D/data"
render_crs_conf "$D/crs.conf" "$D/data" "$D/audit.log"
python3 - "$D/crs.conf" <<'PY'
import pathlib, sys
p = pathlib.Path(sys.argv[1])
lines = p.read_text().splitlines()
add = [
    'SecAction "id:900000,phase:1,pass,t:none,nolog,setvar:tx.blocking_paranoia_level=2"',
    'SecAction "id:900001,phase:1,pass,t:none,nolog,setvar:tx.detection_paranoia_level=2"',
]
out = []
for line in lines:
    out.append(line)
    if 'Include ' in line and 'crs-setup.conf' in line:
        out.extend(add)
p.write_text('\n'.join(out) + '\n')
PY
render_nginx "$D" 18591 "$D/crs.conf"
echo "== CRS 4.32 回归（PL2）"
if start_nginx "$D" 18591; then
    code=$(http_code 'http://127.0.0.1:18591/?a=1%27%20or%201=1--&b=a=b')
    expect_eq "多参数 SQLi 绕过被拦（942133/942134）" 403 "$code"
    if audit_has "$D/audit.log" 942133 942134; then
        ok "审计日志含 942133/942134"
    else
        bad "审计日志缺少 942133/942134"
    fi
    stop_nginx
fi

echo
echo "== 汇总: PASS=$PASS FAIL=$FAIL"
[ "$FAIL" -eq 0 ]
