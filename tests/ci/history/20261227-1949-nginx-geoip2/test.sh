#!/usr/bin/env bash
# ngx-geoip2 3.4 接入验证：nginx 1.29/1.30/1.31 plan 解析，
# 1.31 dynamic 安装 + load_module 烟测，add 切 static 再烟测。
# 用法：P=/path/to/phprt bash test.sh（默认 debug 二进制）
set -euo pipefail

REPO="$(cd "$(dirname "${BASH_SOURCE[0]}")/../../../.." && pwd)"
P="${P:-/home/z/.cargo/target/debug/phprt}"
DOWNLOADS="${DOWNLOADS:-/home/z/testphp/downloads}"
WORK="${WORK:-/tmp/opencode/nginx-geoip2-test}"
MMDB="${MMDB:-$DOWNLOADS/maxminddb-fixtures/MaxMind-DB-test-ipv4-24.mmdb}"

rm -rf "$WORK"
mkdir -p "$WORK"
ln -s "$REPO/packages" "$WORK/packages"
ln -s "$REPO/bundles" "$WORK/bundles"

run() {
    "$P" --root "$WORK" --download-dir "$DOWNLOADS" --build-dir "$WORK/build" "$@"
}

# 1. plan：三个系列都解析出 ngx-geoip2 + libmaxminddb。
for s in 1.29 1.30 1.31; do
    run plan "nginx@$s" --component ngx-geoip2 --json > "$WORK/plan-$s.json"
    python3 - "$WORK/plan-$s.json" <<'PY'
import json, sys
text = open(sys.argv[1]).read()
for want in ("component:ngx-geoip2", "dep:libmaxminddb"):
    if want not in text:
        sys.exit(f"plan missing {want}: {sys.argv[1]}")
print("plan ok:", sys.argv[1])
PY
done

# 2. dynamic 安装（复用下载缓存，离线）。
run install nginx@1.31 --component ngx-geoip2 --offline --parallel 8 \
    > "$WORK/install-dynamic.log" 2>&1

TREE="$WORK/.phprt/nginx-1.31.11"
SO="$TREE/modules/ngx_http_geoip2_module.so"
[ -f "$SO" ] || { echo "FAIL missing $SO" >&2; exit 1; }
ver=$("$TREE/sbin/nginx" -V 2>&1)
grep -q -- '--add-dynamic-module=.*ngx-geoip2' <<<"$ver" \
    || { echo "FAIL -V missing dynamic module" >&2; exit 1; }
ldd "$SO" > "$WORK/ldd-dynamic.txt"
if grep -q 'not found' "$WORK/ldd-dynamic.txt"; then
    cat "$WORK/ldd-dynamic.txt" >&2; exit 1
fi
grep -q 'libmaxminddb' "$WORK/ldd-dynamic.txt" \
    || { echo "FAIL ldd missing libmaxminddb" >&2; exit 1; }

# 3. dynamic 运行期烟测：load_module + geoip2 指令 + 测试库。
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
    geoip2 $MMDB {
        \$geoip2_test_ip default=none source=\$arg_ip ip;
    }
    server {
        listen 127.0.0.1:18097;
        location / { return 200 "\$geoip2_test_ip"; }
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
    local hit miss
    hit=$(curl -s --max-time 5 'http://127.0.0.1:18097/?ip=1.1.1.1')
    miss=$(curl -s --max-time 5 'http://127.0.0.1:18097/?ip=203.0.113.1')
    "$TREE/sbin/nginx" -p "$WORK" -c "$conf" -s stop >/dev/null
    sleep 1
    [ "$hit" = "1.1.1.1" ] || { echo "FAIL $label hit=[$hit]" >&2; exit 1; }
    [ "$miss" = "none" ] || { echo "FAIL $label miss=[$miss]" >&2; exit 1; }
    echo "smoke ok: $label (hit=$hit miss=$miss)"
}

write_conf yes "$WORK/nginx-dynamic.conf"
smoke dynamic "$WORK/nginx-dynamic.conf"

# 4. 切 static：add 指定 mode:static（fold 组件，--force 跳过交互）。
run add nginx@1.31 'ngx-geoip2=mode:static' --force --offline --parallel 8 \
    > "$WORK/install-static.log" 2>&1
ver=$("$TREE/sbin/nginx" -V 2>&1)
grep -q -- '--add-module=.*ngx-geoip2' <<<"$ver" \
    || { echo "FAIL -V missing static module" >&2; exit 1; }
ldd "$TREE/sbin/nginx" > "$WORK/ldd-static.txt"
if grep -q 'not found' "$WORK/ldd-static.txt"; then
    cat "$WORK/ldd-static.txt" >&2; exit 1
fi
grep -q 'libmaxminddb' "$WORK/ldd-static.txt" \
    || { echo "FAIL static ldd missing libmaxminddb" >&2; exit 1; }

write_conf no "$WORK/nginx-static.conf"
smoke static "$WORK/nginx-static.conf"

echo "ALL PASS"
