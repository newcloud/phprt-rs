#!/usr/bin/env bash
# naxsi 1.8（wargio/naxsi）接入验证：nginx 1.29/1.30/1.31 plan 解析，
# 1.31 dynamic 安装 + 核心规则烟测（正常 200 / SQLi 403），add 切 static 再烟测。
# 依赖 dep libinjection 4.0.3。
# 用法：P=/path/to/phprt bash test.sh（默认 debug 二进制）
set -euo pipefail

REPO="$(cd "$(dirname "${BASH_SOURCE[0]}")/../../../.." && pwd)"
P="${P:-/home/z/.cargo/target/debug/phprt}"
DOWNLOADS="${DOWNLOADS:-/home/z/testphp/downloads}"
WORK="${WORK:-/tmp/opencode/nginx-naxsi-test}"

rm -rf "$WORK"
mkdir -p "$WORK"
ln -s "$REPO/packages" "$WORK/packages"
ln -s "$REPO/bundles" "$WORK/bundles"

run() {
    "$P" --root "$WORK" --download-dir "$DOWNLOADS" --build-dir "$WORK/build" "$@"
}

# 1. plan：三个系列都解析出 naxsi + libinjection。
for s in 1.29 1.30 1.31; do
    run plan "nginx@$s" --component naxsi --json > "$WORK/plan-$s.json"
    python3 - "$WORK/plan-$s.json" <<'PY'
import sys
text = open(sys.argv[1]).read()
for want in ("component:naxsi", "dep:libinjection"):
    if want not in text:
        sys.exit(f"plan missing {want}: {sys.argv[1]}")
print("plan ok:", sys.argv[1])
PY
done

# 核心规则从 naxsi 源码包里取（运行时规则由使用者维护，phprt 不装）。
tar xzf "$DOWNLOADS/nginx-naxsi/1.8.tar.gz" -C "$WORK" \
    naxsi-1.8/naxsi_rules/naxsi_core.rules
RULES="$WORK/naxsi-1.8/naxsi_rules/naxsi_core.rules"

# 2. dynamic 安装（复用下载缓存，离线）。
run install nginx@1.31 --component naxsi --offline --parallel 8 \
    > "$WORK/install-dynamic.log" 2>&1

TREE="$WORK/.phprt/nginx-1.31.11"
SO="$TREE/modules/ngx_http_naxsi_module.so"
[ -f "$SO" ] || { echo "FAIL missing $SO" >&2; exit 1; }
ver=$("$TREE/sbin/nginx" -V 2>&1)
grep -q -- '--add-dynamic-module=.*/naxsi' <<<"$ver" \
    || { echo "FAIL -V missing dynamic module" >&2; exit 1; }
ldd "$SO" > "$WORK/ldd-dynamic.txt"
if grep -q 'not found' "$WORK/ldd-dynamic.txt"; then
    cat "$WORK/ldd-dynamic.txt" >&2; exit 1
fi
grep -q 'libinjection' "$WORK/ldd-dynamic.txt" \
    || { echo "FAIL ldd missing libinjection" >&2; exit 1; }

# 3. 运行期烟测：load_module + naxsi_core.rules，正常 200，SQLi 403。
mkdir -p "$WORK/html"
echo ok > "$WORK/html/index.html"

write_conf() {
    local with_load="$1" file="$2"
    {
        [ "$with_load" = yes ] && echo "load_module $SO;"
        cat <<EOF
worker_processes 1;
error_log $WORK/error.log info;
pid $WORK/nginx.pid;
events { worker_connections 16; }
http {
    access_log off;
    client_body_temp_path $WORK/body;
    proxy_temp_path $WORK/proxy;
    fastcgi_temp_path $WORK/fastcgi;
    uwsgi_temp_path $WORK/uwsgi;
    scgi_temp_path $WORK/scgi;
    include $RULES;
    server {
        listen 127.0.0.1:18098;
        location / {
            SecRulesEnabled;
            DeniedUrl "/RequestDenied";
            CheckRule "\$SQL >= 4" BLOCK;
            CheckRule "\$XSS >= 4" BLOCK;
            root $WORK/html;
            index index.html;
        }
        location /RequestDenied { internal; return 403; }
    }
}
EOF
    } > "$file"
}

smoke() {
    local label="$1" conf="$2"
    "$TREE/sbin/nginx" -p "$WORK" -t -c "$conf" >/dev/null
    "$TREE/sbin/nginx" -p "$WORK" -c "$conf"
    sleep 1
    local normal sqli
    normal=$(curl -s -o /dev/null -w '%{http_code}' --max-time 5 'http://127.0.0.1:18098/')
    sqli=$(curl -s -o /dev/null -w '%{http_code}' --max-time 5 'http://127.0.0.1:18098/?id=1%20union%20select%201')
    "$TREE/sbin/nginx" -p "$WORK" -c "$conf" -s stop >/dev/null
    sleep 1
    [ "$normal" = "200" ] || { echo "FAIL $label normal=$normal" >&2; exit 1; }
    [ "$sqli" = "403" ] || { echo "FAIL $label sqli=$sqli" >&2; exit 1; }
    echo "smoke ok: $label (normal=$normal sqli=$sqli)"
}

write_conf yes "$WORK/nginx-dynamic.conf"
smoke dynamic "$WORK/nginx-dynamic.conf"

# 4. 切 static：add 指定 mode:static（fold 组件，--force 跳过交互）。
run add nginx@1.31 'naxsi=mode:static' --force --offline --parallel 8 \
    > "$WORK/install-static.log" 2>&1
ver=$("$TREE/sbin/nginx" -V 2>&1)
grep -q -- '--add-module=.*/naxsi' <<<"$ver" \
    || { echo "FAIL -V missing static module" >&2; exit 1; }
ldd "$TREE/sbin/nginx" > "$WORK/ldd-static.txt"
if grep -q 'not found' "$WORK/ldd-static.txt"; then
    cat "$WORK/ldd-static.txt" >&2; exit 1
fi
grep -q 'libinjection' "$WORK/ldd-static.txt" \
    || { echo "FAIL static ldd missing libinjection" >&2; exit 1; }

write_conf no "$WORK/nginx-static.conf"
smoke static "$WORK/nginx-static.conf"

echo "ALL PASS"
