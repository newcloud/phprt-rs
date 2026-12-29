#!/usr/bin/env bash
# Coraza 编译器 / LTO 矩阵：
# A) clang + LTO（dynamic）
# B) clang + LTO（--static，Coraza 模块编入 nginx 本体）
# C) gcc + --no-lto（dynamic，LTO 关闭）
#
# 每个场景用独立临时根和真实 nginx 烟测；Go module cache 从第一个成功构建复制，
# 后续场景 --offline 构建不依赖网络（第一个场景首次构建仍需要 Go module proxy）。
# 用法：P=/path/to/phprt bash matrix-test.sh
set -euo pipefail

REPO="$(cd "$(dirname "${BASH_SOURCE[0]}")/../../../.." && pwd)"
P="${P:-/home/z/.cargo/target/debug/phprt}"
DOWNLOADS="${DOWNLOADS:-/home/z/testphp/downloads}"
WORK="${WORK:-/tmp/opencode/nginx-coraza-matrix}"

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

copy_gomodcache() { # from_root to_root
    local from="$1/build/goruntime/gomodcache" to="$2/build/goruntime"
    if [ -d "$from" ]; then
        mkdir -p "$to"
        cp -a "$from" "$to/"
    fi
}

smoke() { # label tree port load libcoraza_expected(1/0)
    local label="$1" tree="$2" port="$3" load="$4" expect_so="$5"
    local d="$tree/smoke-$label" normal attack
    rm -rf "$d"; mkdir -p "$d/html"; echo ok > "$d/html/index.html"
    {
        [ "$load" = yes ] && echo "load_module $tree/modules/ngx_http_coraza_module.so;"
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
            SecRuleEngine On
            SecRequestBodyAccess On
            SecRule ARGS "@rx attack" "id:1001,phase:2,deny,status:403,log,msg:test attack"
        ';
        location / { root $d/html; index index.html; }
    }
}
EOF
    } > "$d/nginx.conf"
    "$tree/sbin/nginx" -p "$d" -t -c "$d/nginx.conf" >/dev/null
    "$tree/sbin/nginx" -p "$d" -c "$d/nginx.conf"
    sleep 0.5
    normal=$(curl -s -o /dev/null -w '%{http_code}' --max-time 5 -H 'Host: example.test' "http://127.0.0.1:$port/")
    attack=$(curl -s -o /dev/null -w '%{http_code}' --max-time 5 -H 'Host: example.test' "http://127.0.0.1:$port/?q=attack")
    "$tree/sbin/nginx" -p "$d" -c "$d/nginx.conf" -s stop
    [ "$normal" = "200" ] || { echo "FAIL $label normal=$normal" >&2; exit 1; }
    [ "$attack" = "403" ] || { echo "FAIL $label attack=$attack" >&2; exit 1; }
    if [ "$expect_so" = 1 ]; then
        [ -f "$tree/lib/phprt/libcoraza.so" ] || { echo "FAIL $label missing libcoraza.so" >&2; exit 1; }
    fi
    grep -q 'libcoraza.so loaded via dynlib_open (libcoraza 1.9.0)' "$d/error.log" \
        || { echo "FAIL $label libcoraza dlopen log missing" >&2; exit 1; }
    echo "smoke ok: $label (normal=$normal attack=$attack)"
}

assert_state() { # state.json compiler_family lto_enabled
    python3 - "$1" "$2" "$3" <<'PY'
import json, sys
s = json.load(open(sys.argv[1]))
assert s["compiler"]["family"] == sys.argv[2], s["compiler"]
assert s["lto"]["product"]["enabled"] is (sys.argv[3] == "on"), s["lto"]
PY
}

W="$WORK"
if [ -e "$W" ]; then chmod -R u+w "$W" 2>/dev/null || true; fi

# A. clang + LTO dynamic
R="$W/clang-lto"
make_root "$R"
run "$R" install nginx@1.31 --component coraza --toolchain clang --offline --parallel 8 \
    > "$R/install.log" 2>&1
T="$R/.phprt/nginx-1.31.11"
assert_state "$R/.phprt/nginx-1.31/state.json" clang on
grep -q 'built by clang' <<<"$("$T/sbin/nginx" -V 2>&1)" \
    || { echo "FAIL clang-lto: nginx not built by clang" >&2; exit 1; }
grep -q -- '--add-dynamic-module=.*/coraza' <<<"$("$T/sbin/nginx" -V 2>&1)" \
    || { echo "FAIL clang-lto: missing dynamic coraza module" >&2; exit 1; }
grep -q -- '-flto=thin' "$R/build/logs/product-nginx-1.31.11.log" \
    || { echo "FAIL clang-lto: missing -flto=thin in nginx log" >&2; exit 1; }
smoke clang-lto "$T" 18560 yes 1
echo "clang + LTO dynamic ok"

# B. clang + LTO --static
R="$W/clang-lto-static"
make_root "$R"
copy_gomodcache "$W/clang-lto" "$R"
run "$R" install nginx@1.31 --component coraza --static --toolchain clang --offline --parallel 8 \
    > "$R/install.log" 2>&1
T="$R/.phprt/nginx-1.31.11"
assert_state "$R/.phprt/nginx-1.31/state.json" clang on
grep -q 'built by clang' <<<"$("$T/sbin/nginx" -V 2>&1)" \
    || { echo "FAIL clang-lto-static: nginx not built by clang" >&2; exit 1; }
grep -q -- '--add-module=.*/coraza' <<<"$("$T/sbin/nginx" -V 2>&1)" \
    || { echo "FAIL clang-lto-static: missing static coraza module" >&2; exit 1; }
[ ! -f "$T/modules/ngx_http_coraza_module.so" ] \
    || { echo "FAIL clang-lto-static: unexpected module .so" >&2; exit 1; }
if ldd "$T/sbin/nginx" | grep -q 'libcoraza'; then
    echo "FAIL clang-lto-static: nginx links libcoraza" >&2; exit 1
fi
grep -q -- '-flto=thin' "$R/build/logs/product-nginx-1.31.11.log" \
    || { echo "FAIL clang-lto-static: missing -flto=thin in nginx log" >&2; exit 1; }
smoke clang-lto-static "$T" 18561 no 1
echo "clang + LTO static ok"

# C. gcc + --no-lto dynamic
R="$W/gcc-nolto"
make_root "$R"
copy_gomodcache "$W/clang-lto" "$R"
run "$R" install nginx@1.31 --component coraza --no-lto --offline --parallel 8 \
    > "$R/install.log" 2>&1
T="$R/.phprt/nginx-1.31.11"
assert_state "$R/.phprt/nginx-1.31/state.json" gcc off
grep -q -- '--add-dynamic-module=.*/coraza' <<<"$("$T/sbin/nginx" -V 2>&1)" \
    || { echo "FAIL gcc-nolto: missing dynamic coraza module" >&2; exit 1; }
if grep -q -- '-flto' "$R/build/logs/product-nginx-1.31.11.log"; then
    echo "FAIL gcc-nolto: product log still contains LTO flags" >&2; exit 1
fi
smoke gcc-nolto "$T" 18562 yes 1
echo "gcc + --no-lto ok"

echo "ALL PASS"
