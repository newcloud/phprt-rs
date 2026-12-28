#!/usr/bin/env bash
# naxsi 功能补充测试（静态编入的 nginx 树，静态模块无需 load_module）
set -u
D=/tmp/opencode/naxsi-func
T=/tmp/opencode/ngx-naxsi/.phprt/nginx-1.31.11
RULES=/tmp/opencode/naxsi-intro/naxsi-1.8/naxsi_rules/naxsi_core.rules
IDS=$(grep -o "id:[0-9]*" "$RULES" | cut -d: -f2 | sort -n | awk '$1 > 20' | paste -sd, -)
rm -rf "$D"; mkdir -p "$D/html"; echo ok > "$D/html/index.html"

conf() { # $1=file, $2=http_extra, $3=loc_extra
  cat > "$1" <<EOF
worker_processes 1;
error_log $D/error.log info;
pid $D/nginx.pid;
events { worker_connections 16; }
http {
    access_log off;
    client_body_temp_path $D/body;
    proxy_temp_path $D/proxy;
    fastcgi_temp_path $D/fastcgi;
    uwsgi_temp_path $D/uwsgi;
    scgi_temp_path $D/scgi;
$2
    server {
        listen 127.0.0.1:18099;
        location / {
$3
            root $D/html;
            index index.html;
        }
        location /RequestDenied { internal; return 403; }
    }
}
EOF
}

run_case() { # name conf
  "$T/sbin/nginx" -p "$D" -t -c "$2" >/dev/null 2>&1 || { echo "FAIL $1 conf"; "$T/sbin/nginx" -p "$D" -t -c "$2"; return 1; }
  "$T/sbin/nginx" -p "$D" -c "$2" || return 1
  sleep 0.5
}
stop_case() { "$T/sbin/nginx" -p "$D" -c "$1" -s stop >/dev/null 2>&1; sleep 0.5; }
code() { curl -s -o /dev/null -w '%{http_code}' --max-time 5 "$1"; }

# A. LibInjectionSql：不加载 core rules，只看 libinjection
conf "$D/a.conf" "    include $RULES;" '            SecRulesEnabled;
            DeniedUrl "/RequestDenied";
            BasicRule wl:'"$IDS"' "mz:ARGS";
            LibInjectionSql;
            CheckRule "$LIBINJECTION_SQL >= 1" BLOCK;'
run_case A "$D/a.conf" || exit 1
echo "A benign=$(code 'http://127.0.0.1:18099/?q=hello') sqli=$(code "http://127.0.0.1:18099/?q=1%27%20or%20%271%27=%271")"
stop_case "$D/a.conf"

# B. LibInjectionXss
conf "$D/b.conf" "    include $RULES;" '            SecRulesEnabled;
            DeniedUrl "/RequestDenied";
            BasicRule wl:'"$IDS"' "mz:ARGS";
            LibInjectionXss;
            CheckRule "$LIBINJECTION_XSS >= 1" BLOCK;'
run_case B "$D/b.conf" || exit 1
echo "B benign=$(code 'http://127.0.0.1:18099/?q=hello') xss=$(code 'http://127.0.0.1:18099/?q=%3Cscript%3Ealert(1)%3C/script%3E')"
stop_case "$D/b.conf"

# C. 白名单：core rules + wl:1000 for ARGS
conf "$D/c.conf" "    include $RULES;" '            SecRulesEnabled;
            DeniedUrl "/RequestDenied";
            CheckRule "$SQL >= 4" BLOCK;
            BasicRule wl:1000 "mz:ARGS";'
run_case C "$D/c.conf" || exit 1
echo "C wl_sqli=$(code 'http://127.0.0.1:18099/?id=1%20union%20select%201') other_rule=$(code 'http://127.0.0.1:18099/?id=/*x*/')"
stop_case "$D/c.conf"

# D. LearningMode：BLOCK 只记不拦
: > "$D/error.log"
conf "$D/d.conf" "    include $RULES;" '            SecRulesEnabled;
            LearningMode;
            DeniedUrl "/RequestDenied";
            CheckRule "$SQL >= 4" BLOCK;'
run_case D "$D/d.conf" || exit 1
echo "D learning_sqli=$(code 'http://127.0.0.1:18099/?id=1%20union%20select%201')"
stop_case "$D/d.conf"
echo "D error.log naxsi lines:"
grep -i 'naxsi' "$D/error.log" | head -5
