#!/usr/bin/env bash
# ModSecurity v3（libmodsecurity 3.0.19 + ModSecurity-nginx 1.0.6）接入验证：
# 1) 三个 nginx 系列 plan（默认 feature 来自 bundle 的 dep_options）；
# 2) 1.31 dynamic 默认安装（ssdeep/lmdb/maxmind/curl/libxml2 默认开，lua 关）+
#    规则烟测；3) 打开全部 6 个 feature 后链接检查 + maxmind @geoLookup /
#    lmdb 集合文件 / ssdeep @fuzzyHash 运行期检查。
# 用法：P=/path/to/phprt bash test.sh（默认 debug 二进制）
set -euo pipefail

REPO="$(cd "$(dirname "${BASH_SOURCE[0]}")/../../../.." && pwd)"
P="${P:-/home/z/.cargo/target/debug/phprt}"
DOWNLOADS="${DOWNLOADS:-/home/z/testphp/downloads}"
WORK="${WORK:-/tmp/opencode/nginx-modsec-test}"
MMDB="${MMDB:-$DOWNLOADS/maxminddb-fixtures/MaxMind-DB-test-ipv4-24.mmdb}"

rm -rf "$WORK"
mkdir -p "$WORK"
ln -s "$REPO/packages" "$WORK/packages"
ln -s "$REPO/bundles" "$WORK/bundles"

run() {
    "$P" --root "$WORK" --download-dir "$DOWNLOADS" --build-dir "$WORK/build" "$@"
}

# 1. plan：三个系列都解析出 modsecurity + libmodsecurity + yajl，且默认 feature 是
#    bundle 里的 5 个（ssdeep/lmdb/maxmind/curl/libxml2），lua 不在默认里。
for s in 1.29 1.30 1.31; do
    run plan "nginx@$s" --component modsecurity --json > "$WORK/plan-$s.json"
    run plan "nginx@$s" --component modsecurity > "$WORK/plan-$s.txt"
    python3 - "$WORK/plan-$s.json" "$WORK/plan-$s.txt" <<'PY'
import sys
text = open(sys.argv[1]).read()
for want in ("component:modsecurity", "dep:libmodsecurity", "dep:yajl"):
    if want not in text:
        sys.exit(f"plan missing {want}: {sys.argv[1]}")
txt = open(sys.argv[2]).read()
if "features   curl, libxml2, lmdb, maxmind, ssdeep" not in txt:
    sys.exit(f"plan missing default libmodsecurity features: {sys.argv[2]}")
if "configure  --without-lua" not in txt:
    sys.exit(f"plan should disable lua by default: {sys.argv[2]}")
print("plan ok:", sys.argv[1])
PY
done

# 1b. 显式 -name 在默认 feature 上关掉指定项（plan 解析结果）。
run plan nginx@1.31 --component 'modsecurity=dep:libmodsecurity[-curl,-ssdeep]' \
    > "$WORK/plan-override.txt"
grep -q 'features   libxml2, lmdb, maxmind' "$WORK/plan-override.txt" \
    || { echo "FAIL override features" >&2; exit 1; }
grep -q 'configure  --without-curl' "$WORK/plan-override.txt" \
    || { echo "FAIL override should disable curl" >&2; exit 1; }
grep -q 'configure  --without-ssdeep' "$WORK/plan-override.txt" \
    || { echo "FAIL override should disable ssdeep" >&2; exit 1; }
echo "plan override ok"

# 2. 默认安装（bundle 默认开 5 个 feature，lua 关）。
run install nginx@1.31 --component modsecurity --offline --parallel 8 \
    > "$WORK/install-default.log" 2>&1

TREE="$WORK/.phprt/nginx-1.31.11"
SO="$TREE/modules/ngx_http_modsecurity_module.so"
[ -f "$SO" ] || { echo "FAIL missing $SO" >&2; exit 1; }
ver=$("$TREE/sbin/nginx" -V 2>&1)
grep -q -- '--add-dynamic-module=.*/modsecurity' <<<"$ver" \
    || { echo "FAIL -V missing modsecurity module" >&2; exit 1; }
ldd "$SO" > "$WORK/ldd-module.txt"
if grep -q 'not found' "$WORK/ldd-module.txt"; then
    cat "$WORK/ldd-module.txt" >&2; exit 1
fi
grep -q 'libmodsecurity' "$WORK/ldd-module.txt" || { echo "FAIL ldd modsecurity" >&2; exit 1; }
MODLIB="$TREE/lib/phprt/libmodsecurity.so.3"
ldd "$MODLIB" > "$WORK/ldd-libmodsec-default.txt"
for lib in libcurl libxml2 liblmdb libfuzzy libmaxminddb; do
    grep -q "$lib" "$WORK/ldd-libmodsec-default.txt" \
        || { echo "FAIL default build missing $lib" >&2; exit 1; }
done
if grep -q libluajit "$WORK/ldd-libmodsec-default.txt"; then
    echo "FAIL default build should not link libluajit" >&2; exit 1
fi
echo "default link ok"

# 3. 默认构建的运行期烟测：modsecurity on + 一条拒规则。
mkdir -p "$WORK/html"
echo ok > "$WORK/html/index.html"
write_base_conf() {
    local with_load="$1" rules="$2" file="$3"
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
    server {
        listen 127.0.0.1:18100;
        modsecurity on;
        modsecurity_rules '
$rules
        ';
        location / { root $WORK/html; index index.html; }
    }
}
EOF
    } > "$file"
}

write_base_conf yes '          SecRuleEngine On
          SecRequestBodyAccess On
          SecRule ARGS "@rx attack" "id:1001,phase:2,deny,status:403,log"' \
    "$WORK/nginx-default.conf"
"$TREE/sbin/nginx" -p "$WORK" -t -c "$WORK/nginx-default.conf" >/dev/null
"$TREE/sbin/nginx" -p "$WORK" -c "$WORK/nginx-default.conf"
sleep 1
normal=$(curl -s -o /dev/null -w '%{http_code}' --max-time 5 'http://127.0.0.1:18100/')
attack=$(curl -s -o /dev/null -w '%{http_code}' --max-time 5 'http://127.0.0.1:18100/?q=attack')
"$TREE/sbin/nginx" -p "$WORK" -c "$WORK/nginx-default.conf" -s stop
sleep 1
[ "$normal" = "200" ] || { echo "FAIL default normal=$normal" >&2; exit 1; }
[ "$attack" = "403" ] || { echo "FAIL default attack=$attack" >&2; exit 1; }
echo "smoke ok: default (normal=$normal attack=$attack)"

# 4. 打开全部 6 个 feature。
run add nginx@1.31 \
    'modsecurity=dep:libmodsecurity[maxmind,ssdeep,lmdb,lua,curl,libxml2]' \
    --force --offline --parallel 8 > "$WORK/install-features.log" 2>&1
grep -q -- '--add-dynamic-module=.*/modsecurity' <<<"$("$TREE/sbin/nginx" -V 2>&1)" \
    || { echo "FAIL -V after features" >&2; exit 1; }
MODLIB="$TREE/lib/phprt/libmodsecurity.so.3"
ldd "$MODLIB" > "$WORK/ldd-libmodsec-features.txt"
for lib in libcurl libxml2 liblmdb libfuzzy libmaxminddb libluajit; do
    grep -q "$lib" "$WORK/ldd-libmodsec-features.txt" \
        || { echo "FAIL feature build missing $lib" >&2; exit 1; }
done
echo "features link ok"

# 5. 运行期：maxmind @geoLookup 能加载 .mmdb，lmdb 集合写文件，ssdeep @fuzzyHash 命中。
python3 - "$WORK/known.txt" <<'PY'
import random, string, sys
random.seed(1)
s = "".join(random.choice(string.ascii_letters + " \n") for _ in range(4000))
open(sys.argv[1], "w").write(s)
PY
SS=""
for f in "$WORK"/.phprt/opt/ssdeep-*/bin/ssdeep; do
    if [ -x "$f" ]; then SS="$f"; break; fi
done
[ -n "$SS" ] || { echo "FAIL ssdeep binary not found" >&2; exit 1; }
"$SS" "$WORK/known.txt" | cut -d, -f1 > "$WORK/known.hashes"

cd "$WORK"
rm -f modsec-shared-collections
write_base_conf yes "          SecRuleEngine On
          SecRequestBodyAccess On
          SecGeoLookupDb $MMDB
          SecRule REMOTE_ADDR \"@geoLookup\" \"id:1003,phase:2,pass,nolog\"
          SecAction \"id:1002,phase:2,pass,setvar:ip.counter=+1,expirevar:ip.counter=60\"
          SecRule REQUEST_BODY \"@fuzzyHash $WORK/known.hashes 50\" \"id:1004,phase:2,deny,status:403,log\"
          SecRule ARGS \"@rx attack\" \"id:1001,phase:2,deny,status:403,log\"" \
    "$WORK/nginx-features.conf"
"$TREE/sbin/nginx" -p "$WORK" -t -c "$WORK/nginx-features.conf" >/dev/null
"$TREE/sbin/nginx" -p "$WORK" -c "$WORK/nginx-features.conf"
sleep 1
normal=$(curl -s -o /dev/null -w '%{http_code}' --max-time 5 'http://127.0.0.1:18100/')
attack=$(curl -s -o /dev/null -w '%{http_code}' --max-time 5 'http://127.0.0.1:18100/?q=attack')
fuzzy=$(curl -s -o /dev/null -w '%{http_code}' --max-time 5 \
    --data-binary "@$WORK/known.txt" 'http://127.0.0.1:18100/')
"$TREE/sbin/nginx" -p "$WORK" -c "$WORK/nginx-features.conf" -s stop
sleep 1
[ "$normal" = "200" ] || { echo "FAIL features normal=$normal" >&2; exit 1; }
[ "$attack" = "403" ] || { echo "FAIL features attack=$attack" >&2; exit 1; }
[ "$fuzzy" = "403" ] || { echo "FAIL features fuzzyHash=$fuzzy" >&2; exit 1; }
[ -f "$WORK/modsec-shared-collections" ] \
    || { echo "FAIL lmdb collection file not created" >&2; exit 1; }
echo "smoke ok: features (normal=$normal attack=$attack fuzzyHash=$fuzzy lmdb-file)"
echo "ALL PASS"
