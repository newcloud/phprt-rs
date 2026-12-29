#!/usr/bin/env bash
# OWASP Coraza nginx 接入验证：
# 1) nginx 1.29 / 1.30 / 1.31 plan 解析出 coraza + libcoraza + Go 工具；
# 2) nginx 1.31 dynamic 安装（默认 Go 工具由 phprt 准备、libcoraza 只构建 shared）；
# 3) 最小自写规则 + DetectionOnly（审计日志）烟测；
# 4) CRS 4.32.0 真实规则烟测（coraza.conf-recommended + crs-setup + rules/plugins）；
# 5) --static 安装：Coraza 模块编入 nginx 本体，仍保留并 dlopen lib/phprt/libcoraza.so。
#
# 用法：P=/path/to/phprt bash test.sh
# 首次构建需要网络（Go module proxy；可用 HTTPS_PROXY / phprt.toml 的 goproxy 配置）。
# CRS 与 coraza.conf-recommended 不属于仓库内容，用环境变量指定：
#   CRS_SRC=/path/to/coreruleset-4.32.0
#   CORAZA_CONF=/path/to/coraza.conf-recommended
set -euo pipefail

REPO="$(cd "$(dirname "${BASH_SOURCE[0]}")/../../../.." && pwd)"
P="${P:-/home/z/.cargo/target/debug/phprt}"
DOWNLOADS="${DOWNLOADS:-/home/z/testphp/downloads}"
WORK="${WORK:-/tmp/opencode/nginx-coraza-test}"
CRS_SRC="${CRS_SRC:-/tmp/opencode/crs/coreruleset-4.32.0}"
CORAZA_CONF="${CORAZA_CONF:-/tmp/opencode/coraza-src/coraza.conf-recommended}"

[ -f "$CRS_SRC/crs-setup.conf.example" ] || {
    echo "缺少 CRS 源码目录: $CRS_SRC（设置 CRS_SRC）" >&2; exit 1
}
[ -f "$CORAZA_CONF" ] || {
    echo "缺少 coraza.conf-recommended: $CORAZA_CONF（设置 CORAZA_CONF）" >&2; exit 1
}

make_root() {
    local root="$1"
    if [ -e "$root" ]; then
        chmod -R u+w "$root" 2>/dev/null || true
        rm -rf "$root"
    fi
    mkdir -p "$root"
    ln -s "$REPO/packages" "$root/packages"
    ln -s "$REPO/bundles" "$root/bundles"
}

run() {
    local root="$1"; shift
    "$P" --root "$root" --download-dir "$DOWNLOADS" --build-dir "$root/build" "$@"
}

W="$WORK"
make_root "$W"

# 1. plan：三个系列解析出 coraza / libcoraza / Go 工具；--static 下 libcoraza 仍为 shared。
for s in 1.29 1.30 1.31; do
    run "$W" plan "nginx@$s" --component coraza --json > "$W/plan-$s.json"
    python3 - "$W/plan-$s.json" <<'PY'
import sys
text = open(sys.argv[1]).read()
for want in ("component:coraza", "dep:libcoraza", "tool:go"):
    if want not in text:
        sys.exit(f"plan missing {want}: {sys.argv[1]}")
PY
    run "$W" plan "nginx@$s" --component coraza > "$W/plan-$s.txt"
    grep -q 'dep:libcoraza.*shared' "$W/plan-$s.txt" || { echo "FAIL plan libcoraza not shared" >&2; exit 1; }
done
run "$W" plan nginx@1.31 --static --component coraza > "$W/plan-static.txt"
grep -q 'dep:libcoraza.*shared' "$W/plan-static.txt" || { echo "FAIL static plan libcoraza not shared" >&2; exit 1; }
grep -q 'component:coraza.*static' "$W/plan-static.txt" || { echo "FAIL static plan coraza not static" >&2; exit 1; }
echo "plan ok"

# 2. dynamic 安装（默认 gcc + LTO）。
run "$W" install nginx@1.31 --component coraza --offline --parallel 8 \
    > "$W/install-dynamic.log" 2>&1
T="$W/.phprt/nginx-1.31.11"
SO="$T/modules/ngx_http_coraza_module.so"
LIB="$T/lib/phprt/libcoraza.so"
python3 - "$W/.phprt/nginx-1.31/state.json" "$W/build/logs/product-nginx-1.31.11.log" <<'PY'
import json, sys
s = json.load(open(sys.argv[1]))
assert s["compiler"]["family"] == "gcc", s["compiler"]
assert s["lto"]["product"]["enabled"] is True, s["lto"]
assert s["lto"]["build_environment"]["enabled"] is True, s["lto"]
log = open(sys.argv[2]).read()
assert "-flto=auto" in log, "gcc LTO flag missing from product build log"
PY
echo "gcc + LTO state/log ok"
[ -f "$SO" ] || { echo "FAIL missing $SO" >&2; exit 1; }
[ -f "$LIB" ] || { echo "FAIL missing $LIB" >&2; exit 1; }
grep -q -- '--add-dynamic-module=.*/coraza' <<<"$("$T/sbin/nginx" -V 2>&1)" \
    || { echo "FAIL -V missing dynamic coraza module" >&2; exit 1; }
readelf -d "$SO" > "$W/module.dynamic"
grep -q 'RPATH.*\$ORIGIN/../lib/phprt' "$W/module.dynamic" \
    || { echo "FAIL module rpath" >&2; exit 1; }
if grep -q 'NEEDED.*libcoraza' "$W/module.dynamic"; then
    echo "FAIL module should dlopen libcoraza, not link it" >&2; exit 1
fi
ldd "$LIB" > "$W/ldd-libcoraza.txt"
if grep -q 'not found' "$W/ldd-libcoraza.txt"; then
    cat "$W/ldd-libcoraza.txt" >&2; exit 1
fi
echo "dynamic build ok"

write_conf() { # dir load_module(yes/no) port engine audit(optional)
    local d="$1" load="$2" port="$3" engine="$4" audit="${5:-}"
    mkdir -p "$d/html"
    echo ok > "$d/html/index.html"
    {
        [ "$load" = yes ] && echo "load_module $SO;"
        cat <<EOF
worker_processes 1;
error_log $d/error.log info;
pid $d/nginx.pid;
events { worker_connections 16; }
http {
    access_log off;
    client_body_temp_path $d/body; proxy_temp_path $d/proxy; fastcgi_temp_path $d/fastcgi;
    uwsgi_temp_path $d/uwsgi; scgi_temp_path $d/scgi;
    server {
        listen 127.0.0.1:$port;
        server_name example.test;
        coraza on;
        coraza_rules '
            SecRuleEngine $engine
            SecRequestBodyAccess On
            SecAuditEngine RelevantOnly
            SecAuditLog ${audit:-/dev/null}
            SecAuditLogFormat JSON
            SecAuditLogParts ABIJDEFHZ
            SecRule ARGS "@rx attack" "id:1001,phase:2,deny,status:403,log,msg:test attack"
        ';
        location / { root $d/html; index index.html; }
    }
}
EOF
    } > "$d/nginx.conf"
}

# 3a. 最小规则：正常 200，攻击 403，worker 日志确认 dlopen libcoraza 1.9.0。
D="$W/smoke-min"
write_conf "$D" yes 18510 On
"$T/sbin/nginx" -p "$D" -t -c "$D/nginx.conf" >/dev/null
"$T/sbin/nginx" -p "$D" -c "$D/nginx.conf"
sleep 0.5
normal=$(curl -s -o /dev/null -w '%{http_code}' --max-time 5 -H 'Host: example.test' http://127.0.0.1:18510/)
attack=$(curl -s -o /dev/null -w '%{http_code}' --max-time 5 -H 'Host: example.test' 'http://127.0.0.1:18510/?q=attack')
"$T/sbin/nginx" -p "$D" -c "$D/nginx.conf" -s stop
[ "$normal" = "200" ] || { echo "FAIL minimal normal=$normal" >&2; exit 1; }
[ "$attack" = "403" ] || { echo "FAIL minimal attack=$attack" >&2; exit 1; }
grep -q 'libcoraza.so loaded via dynlib_open (libcoraza 1.9.0)' "$D/error.log" \
    || { echo "FAIL libcoraza dlopen log missing" >&2; exit 1; }
echo "smoke minimal ok"

# 3b. DetectionOnly：返回 200，审计日志含匹配规则 1001。
D="$W/smoke-detect"
write_conf "$D" yes 18511 DetectionOnly "$D/audit.log"
"$T/sbin/nginx" -p "$D" -c "$D/nginx.conf"
sleep 0.5
code=$(curl -s -o /dev/null -w '%{http_code}' --max-time 5 -H 'Host: example.test' 'http://127.0.0.1:18511/?q=attack')
"$T/sbin/nginx" -p "$D" -c "$D/nginx.conf" -s stop
[ "$code" = "200" ] || { echo "FAIL detectiononly code=$code" >&2; exit 1; }
grep -q '\\"1001\\"' "$D/audit.log" || { echo "FAIL detectiononly audit missing 1001" >&2; exit 1; }
echo "smoke detectiononly ok"

# 4. CRS 4.32.0：coraza.conf-recommended + crs-setup + plugins + rules。
C="$W/crs"
rm -rf "$C"; mkdir -p "$C/data" "$C/html"; echo ok > "$C/html/index.html"
cp -R "$CRS_SRC/rules" "$C/rules"
cp -R "$CRS_SRC/plugins" "$C/plugins"
cp "$CRS_SRC/crs-setup.conf.example" "$C/crs-setup.conf"
cp "$C/rules/REQUEST-900-EXCLUSION-RULES-BEFORE-CRS.conf.example" "$C/rules/REQUEST-900-EXCLUSION-RULES-BEFORE-CRS.conf"
cp "$C/rules/RESPONSE-999-EXCLUSION-RULES-AFTER-CRS.conf.example" "$C/rules/RESPONSE-999-EXCLUSION-RULES-AFTER-CRS.conf"
cat > "$C/coraza-main.conf" <<EOF
Include $CORAZA_CONF
SecRuleEngine On
SecRequestBodyAccess On
SecDataDir $C/data
SecAuditEngine RelevantOnly
SecAuditLog $C/audit.log
SecAuditLogFormat JSON
SecAuditLogParts ABIJDEFHZ
Include $C/crs-setup.conf
Include $C/plugins/*-config.conf
Include $C/plugins/*-before.conf
Include $C/rules/*.conf
Include $C/plugins/*-after.conf
EOF
cat > "$C/nginx.conf" <<EOF
load_module $SO;
worker_processes 1;
error_log $C/error.log info;
pid $C/nginx.pid;
events { worker_connections 16; }
http {
    access_log off;
    client_body_temp_path $C/body; proxy_temp_path $C/proxy; fastcgi_temp_path $C/fastcgi;
    uwsgi_temp_path $C/uwsgi; scgi_temp_path $C/scgi;
    server {
        listen 127.0.0.1:18512;
        server_name example.test;
        coraza on;
        coraza_rules_file $C/coraza-main.conf;
        location / { root $C/html; index index.html; }
    }
}
EOF
"$T/sbin/nginx" -p "$C" -t -c "$C/nginx.conf" >/dev/null
"$T/sbin/nginx" -p "$C" -c "$C/nginx.conf"
sleep 0.5
code_of() { curl -s -o /dev/null -w '%{http_code}' --max-time 5 -H 'Host: example.test' "$@"; }
base=http://127.0.0.1:18512
[ "$(code_of "$base/")" = "200" ] || { echo "FAIL crs normal" >&2; exit 1; }
for pair in \
    "sqli|$base/?id=1%27%20or%20%271%27=%271" \
    "xss|$base/?q=%3Cscript%3Ealert(1)%3C%2Fscript%3E" \
    "lfi|$base/?file=..%2f..%2f..%2f..%2fetc%2fpasswd"; do
    name="${pair%%|*}"; url="${pair#*|}"
    code=$(code_of "$url")
    [ "$code" = "403" ] || { echo "FAIL crs $name=$code" >&2; exit 1; }
done
code=$(code_of -X POST --data "user=admin'--" "$base/")
[ "$code" = "403" ] || { echo "FAIL crs post-sqli=$code" >&2; exit 1; }
code=$(code_of -A 'sqlmap/1.8' "$base/")
[ "$code" = "403" ] || { echo "FAIL crs sqlmap-ua=$code" >&2; exit 1; }
"$T/sbin/nginx" -p "$C" -c "$C/nginx.conf" -s stop
python3 - "$C/audit.log" <<'PY'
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
        for rid in ("942100", "949110", "941100", "930110", "913100"):
            if f'[id "{rid}"]' in text:
                ids.add(rid)
if lines == 0 or not {"942100", "949110"} <= ids:
    sys.exit(f"audit missing CRS rule ids: {sorted(ids)}")
PY
echo "smoke crs ok"

# 5. --static：独立根 + 复用 dynamic 的 Go module cache；模块编入 nginx，仍保留 .so。
R="$W/static"
make_root "$R"
mkdir -p "$R/build/goruntime"
cp -a "$W/build/goruntime/gomodcache" "$R/build/goruntime/"
run "$R" install nginx@1.31 --component coraza --static --offline --parallel 8 \
    > "$R/install-static.log" 2>&1
T="$R/.phprt/nginx-1.31.11"
SO="$T/modules/ngx_http_coraza_module.so"
LIB="$T/lib/phprt/libcoraza.so"
[ -f "$LIB" ] || { echo "FAIL static missing $LIB" >&2; exit 1; }
if [ -f "$SO" ]; then
    echo "FAIL static should not produce module .so" >&2; exit 1
fi
grep -q -- '--add-module=.*/coraza' <<<"$("$T/sbin/nginx" -V 2>&1)" \
    || { echo "FAIL -V missing static coraza module" >&2; exit 1; }
if ldd "$T/sbin/nginx" | grep -q 'libcoraza'; then
    echo "FAIL static nginx should not link libcoraza" >&2; exit 1
fi
D="$W/smoke-static"
write_conf "$D" no 18513 On
"$T/sbin/nginx" -p "$D" -t -c "$D/nginx.conf" >/dev/null
"$T/sbin/nginx" -p "$D" -c "$D/nginx.conf"
sleep 0.5
normal=$(curl -s -o /dev/null -w '%{http_code}' --max-time 5 -H 'Host: example.test' http://127.0.0.1:18513/)
attack=$(curl -s -o /dev/null -w '%{http_code}' --max-time 5 -H 'Host: example.test' 'http://127.0.0.1:18513/?q=attack')
"$T/sbin/nginx" -p "$D" -c "$D/nginx.conf" -s stop
[ "$normal" = "200" ] || { echo "FAIL static normal=$normal" >&2; exit 1; }
[ "$attack" = "403" ] || { echo "FAIL static attack=$attack" >&2; exit 1; }
grep -q 'libcoraza.so loaded via dynlib_open (libcoraza 1.9.0)' "$D/error.log" \
    || { echo "FAIL static libcoraza dlopen log missing" >&2; exit 1; }
echo "smoke static ok"

echo "ALL PASS"
