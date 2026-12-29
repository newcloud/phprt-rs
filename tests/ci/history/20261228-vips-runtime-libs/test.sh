#!/bin/sh
# runtime_libs（测试版）：php@8.5 + ffi(shared) + vips 在 product-local / shared-opt / --static 下验证。
# 用法：sh test.sh [工作目录]；默认 /tmp/opencode/vips-ci
set -eu
P=${PHPRT:-/home/z/.cargo/target/debug/phprt}
RES=${RESOURCES:-/home/z/testphp/phprtv3}
W=${1:-/tmp/opencode/vips-ci}
CODE='$f=FFI::cdef("const char *vips_version_string(void); int vips_init(const char*);","libvips.so.42"); $f->vips_init("x"); echo $f->vips_version_string(),"\n";'
conf() {
  mkdir -p "$1"
  cat > "$1/phprt.toml" <<CONF
resources = "$RES"
download_dir = "/home/z/testphp/downloads"
dependency_layout = "$2"
[catalog]
ask_before_online_update = false
default_answer = "n"
CONF
}
ISO="$(cd "$(dirname "$0")" && pwd)/check-opt-isolation.py"
check() {
  python3 "$ISO" "$1" .phprt/php-8.5.14
  out=$("$1/.phprt/php-8.5.14/bin/php" -d ffi.enable=1 -r "$CODE")
  [ "$out" = "8.19.0" ] || { echo "FAIL $1: $out"; exit 1; }
  LD_DEBUG=libs "$1/.phprt/php-8.5.14/bin/php" -d ffi.enable=1 -r "$CODE" 2>&1 \
    | grep "calling init: .*libvips.so.42" | grep -q "$2" || { echo "FAIL $1: libvips 不在 $2"; exit 1; }
}
# product-local：先装 php，再 add / remove vips
conf "$W/pl" product-local
(cd "$W/pl" && "$P" install php@8.5 && "$P" add php@8.5 vips)
check "$W/pl" "/lib/phprt/"
(cd "$W/pl" && "$P" remove php@8.5 vips --force)
! ls "$W/pl/.phprt/php-8.5.14/lib/phprt/" | grep -q libvips
! grep -q '"libvips"' "$W/pl/.phprt/php-8.5/state.json"
# shared-opt
conf "$W/so" shared-opt
(cd "$W/so" && "$P" install php@8.5 --component vips)
check "$W/so" "/.phprt/opt/libvips-"
# --static
conf "$W/st" product-local
(cd "$W/st" && "$P" install php@8.5 --static --component vips)
check "$W/st" "/lib/phprt/"
# mode: 必须报错
(cd "$W/st" && ! "$P" plan php@8.5 --component 'vips=mode:shared')
echo ALL PASS
