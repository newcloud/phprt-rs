#!/usr/bin/env bash
# PostGIS 拆分依赖的最小 smoke（不依赖 PostGIS 本体）。
set -euo pipefail

ROOT=${1:-/home/z/testphp/phprtv3}
OPT="$ROOT/.phprt/opt"

GEOS=$(ls -d "$OPT"/geos-3.14.1-* | tail -1)
PROJ=$(ls -d "$OPT"/proj-9.6.2-* | tail -1)
JSONC=$(ls -d "$OPT"/json-c-0.18-* | tail -1)
PC=$(ls -d "$OPT"/protobuf-c-1.5.2-* | tail -1)
PB=$(ls -d "$OPT"/protobuf-24.4-* | grep -v protobuf-c | tail -1)

"$GEOS/bin/geos-config" --version | grep -qx 3.14.1
"$PROJ/bin/projinfo" EPSG:4326 | grep -q 'WGS 84'
echo '0 0' | "$PROJ/bin/cs2cs" EPSG:4326 EPSG:3857 | grep -q '^0.00'
PKG_CONFIG_PATH="$JSONC/lib/pkgconfig" pkg-config --modversion json-c | grep -qx 0.18
PKG_CONFIG_PATH="$PC/lib/pkgconfig" pkg-config --modversion libprotobuf-c | grep -qx 1.5.2

TMP=/tmp/opencode/pbc-smoke-test
rm -rf "$TMP" && mkdir -p "$TMP"
cat > "$TMP/msg.proto" <<'EOF'
syntax = "proto3";
message Msg { string text = 1; }
EOF
cd "$TMP"
"$PB/bin/protoc" --plugin=protoc-gen-c="$PC/bin/protoc-gen-c" --c_out="$TMP" msg.proto
test -f "$TMP/msg.pb-c.c"
test -f "$TMP/msg.pb-c.h"
echo POSTGIS_DEPS_OK
