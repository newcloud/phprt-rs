#!/usr/bin/env bash
# ModSecurity 矩阵测试：clang + LTO（dynamic）与 --static（gcc + LTO，静态链接）。
# 每个场景用独立临时根，离线构建，然后跑 200/403 烟测。
# 用法：P=/path/to/phprt bash matrix-test.sh
set -euo pipefail

REPO="$(cd "$(dirname "${BASH_SOURCE[0]}")/../../../.." && pwd)"
P="${P:-/home/z/.cargo/target/debug/phprt}"
DOWNLOADS="${DOWNLOADS:-/home/z/testphp/downloads}"

make_root() {
    local root="$1"
    rm -rf "$root"
    mkdir -p "$root"
    ln -s "$REPO/packages" "$root/packages"
    ln -s "$REPO/bundles" "$root/bundles"
}

run() {
    local root="$1"; shift
    "$P" --root "$root" --download-dir "$DOWNLOADS" --build-dir "$root/build" "$@"
}

smoke() {
    local label="$1" tree="$2" port="$3" load="$4"
    local d="${tree%/nginx-1.31.11}-smoke-$label"
    rm -rf "$d"; mkdir -p "$d/html"; echo ok > "$d/html/index.html"
    {
        [ "$load" = yes ] && echo "load_module $tree/modules/ngx_http_modsecurity_module.so;"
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
        modsecurity on;
        modsecurity_rules '
          SecRuleEngine On
          SecRequestBodyAccess On
          SecRule ARGS "@rx attack" "id:1001,phase:2,deny,status:403,log"
        ';
        location / { root $d/html; index index.html; }
    }
}
EOF
    } > "$d/nginx.conf"
    "$tree/sbin/nginx" -p "$d" -t -c "$d/nginx.conf" >/dev/null
    "$tree/sbin/nginx" -p "$d" -c "$d/nginx.conf"
    sleep 1
    local normal attack
    normal=$(curl -s -o /dev/null -w '%{http_code}' --max-time 5 "http://127.0.0.1:$port/")
    attack=$(curl -s -o /dev/null -w '%{http_code}' --max-time 5 "http://127.0.0.1:$port/?q=attack")
    "$tree/sbin/nginx" -p "$d" -c "$d/nginx.conf" -s stop
    sleep 1
    [ "$normal" = "200" ] || { echo "FAIL $label normal=$normal" >&2; exit 1; }
    [ "$attack" = "403" ] || { echo "FAIL $label attack=$attack" >&2; exit 1; }
    echo "smoke ok: $label (normal=$normal attack=$attack)"
}

# A. clang + LTO（默认 LTO 开启，thin LTO）
R=/tmp/opencode/nginx-modsecurity-clang
make_root "$R"
run "$R" install nginx@1.31 --component modsecurity --toolchain clang \
    --offline --parallel 8 > "$R/install.log" 2>&1
T="$R/.phprt/nginx-1.31.11"
ver=$("$T/sbin/nginx" -V 2>&1)
grep -q 'built by clang' <<<"$ver" || { echo "FAIL clang not used" >&2; exit 1; }
python3 - "$R/.phprt/nginx-1.31/state.json" <<'PY'
import json, sys
s = json.load(open(sys.argv[1]))
assert s["compiler"]["family"] == "clang", s["compiler"]
assert s["lto"]["product"]["enabled"] is True, s["lto"]
PY
grep -q -- '--add-dynamic-module=.*/modsecurity' <<<"$ver"
ldd "$T/modules/ngx_http_modsecurity_module.so" > "$R/ldd.txt"
if grep -q 'not found' "$R/ldd.txt"; then
    cat "$R/ldd.txt" >&2; exit 1
fi
smoke clang-lto "$T" 18104 yes

# B. --static（gcc + LTO，模块编进本体，依赖全静态）
R=/tmp/opencode/nginx-modsecurity-static
make_root "$R"
run "$R" install nginx@1.31 --component modsecurity --static \
    --offline --parallel 8 > "$R/install.log" 2>&1
T="$R/.phprt/nginx-1.31.11"
ver=$("$T/sbin/nginx" -V 2>&1)
grep -q -- '--add-module=.*/modsecurity' <<<"$ver" \
    || { echo "FAIL static: missing --add-module" >&2; exit 1; }
ldd "$T/sbin/nginx" > "$R/ldd.txt"
if grep -q 'not found' "$R/ldd.txt"; then
    cat "$R/ldd.txt" >&2; exit 1
fi
for lib in libmodsecurity libyajl libpcre2 libssl libcrypto libfuzzy liblmdb \
           libcurl libxml2 libmaxminddb libnghttp2 libidn2 libunistring libz; do
    if grep -q "$lib" "$R/ldd.txt"; then
        echo "FAIL static: nginx still links $lib dynamically" >&2; exit 1
    fi
done
# 默认 5 个 feature 真的静态编进了 nginx（二进制已 strip，查保留的符号/常量串）
strings "$T/sbin/nginx" > "$R/strings.txt"
for sym in mdb_env_open fuzzy_hash_buf MMDB_open xmlReadMemory CURLOPT_XOAUTH2_BEARER; do
    if ! grep -q "$sym" "$R/strings.txt"; then
        echo "FAIL static: missing feature symbol $sym" >&2; exit 1
    fi
done
smoke static "$T" 18103 no

echo "ALL PASS"
