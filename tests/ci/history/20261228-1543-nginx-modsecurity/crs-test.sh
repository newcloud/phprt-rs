#!/usr/bin/env bash
# 真实 nginx 配置测试（一次性记录）：装好的 nginx + ModSecurity 模块，用上游
# modsecurity.conf-recommended（SecRuleEngine On）+ OWASP CRS 4.32.0，走
# modsecurity_rules_file（不是内联 modsecurity_rules）。
#
# 依赖外部准备（不在仓库里）：
#   TREE=/tmp/opencode/nginx-modsec-test/.phprt/nginx-1.31.11  （先跑同目录 test.sh）
#   /tmp/opencode/ms-intro/modsecurity-v3.0.19/modsecurity.conf-recommended + unicode.mapping
#   /tmp/opencode/crs/coreruleset-4.32.0  （coreruleset v4.32.0 tarball）
set -euo pipefail

TREE="${TREE:-/tmp/opencode/nginx-modsec-test/.phprt/nginx-1.31.11}"
MSRC="${MSRC:-/tmp/opencode/ms-intro/modsecurity-v3.0.19}"
CRS="${CRS:-/tmp/opencode/crs/coreruleset-4.32.0}"
D="${D:-/tmp/opencode/modsec-real}"

rm -rf "$D"; mkdir -p "$D/html"; echo ok > "$D/html/index.html"
cp "$MSRC/modsecurity.conf-recommended" "$D/modsecurity.conf"
sed -i 's/^SecRuleEngine DetectionOnly/SecRuleEngine On/' "$D/modsecurity.conf"
cat >> "$D/modsecurity.conf" <<EOF

Include $CRS/crs-setup.conf.example
Include $CRS/rules/*.conf
EOF
# modsecurity.conf-recommended 里 SecUnicodeMapFile unicode.mapping 20127 需要
# unicode.mapping 在启动目录（或绝对路径）；不然 nginx -t 报
# "Failed to locate the unicode map file from: unicode.mapping"
cp "$MSRC/unicode.mapping" "$D/"

cat > "$D/nginx.conf" <<EOF
load_module $TREE/modules/ngx_http_modsecurity_module.so;
worker_processes 1;
error_log $D/error.log info;
pid $D/nginx.pid;
events { worker_connections 16; }
http {
    access_log off;
    client_body_temp_path $D/body; proxy_temp_path $D/proxy; fastcgi_temp_path $D/fastcgi;
    uwsgi_temp_path $D/uwsgi; scgi_temp_path $D/scgi;
    server {
        listen 127.0.0.1:18102;
        modsecurity on;
        modsecurity_rules_file $D/modsecurity.conf;
        location / { root $D/html; index index.html; }
    }
}
EOF

"$TREE/sbin/nginx" -p "$D" -t -c "$D/nginx.conf"
cd "$D"
"$TREE/sbin/nginx" -p "$D" -c "$D/nginx.conf"
sleep 1

code() { curl -s -o /dev/null -w '%{http_code}' --max-time 5 "$@"; }
normal=$(code 'http://127.0.0.1:18102/')
sqli=$(code "http://127.0.0.1:18102/?id=1%27%20or%20%271%27=%271")
xss=$(code 'http://127.0.0.1:18102/?q=%3Cscript%3Ealert(1)%3C/script%3E')
lfi=$(code 'http://127.0.0.1:18102/?file=../../../../etc/passwd')
sqli_post=$(code -d "user=admin'--" 'http://127.0.0.1:18102/')
scanner_ua=$(code -A sqlmap 'http://127.0.0.1:18102/')

"$TREE/sbin/nginx" -p "$D" -c "$D/nginx.conf" -s stop

failed=0
check() {
    local name="$1" want="$2" got="$3"
    printf '%-12s %s\n' "$name:" "$got"
    if [ "$got" != "$want" ]; then
        echo "FAIL $name expected $want got $got" >&2
        failed=1
    fi
}
check normal 200 "$normal"
check sqli 403 "$sqli"
check xss 403 "$xss"
check lfi 403 "$lfi"
check sqli-post 403 "$sqli_post"
check scanner-ua 403 "$scanner_ua"

echo "rule ids:"
grep -o 'id "[0-9]*"' "$D/error.log" | sort | uniq -c
grep -q 'id "949110"' "$D/error.log" \
    || { echo "FAIL no CRS rule hit in error.log" >&2; exit 1; }
[ "$failed" = 0 ] || exit 1
