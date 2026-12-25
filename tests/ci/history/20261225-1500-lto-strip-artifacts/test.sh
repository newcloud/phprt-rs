#!/usr/bin/env bash
# GreatSQL Clang LTO：bitcode 归档跳过 Strip，安装成功；用 bitcode 的客户端库做 Clang LTO 链接。
set -euo pipefail
cd "$(dirname "$0")/../../../.."
log=/tmp/opencode/greatsql-bitcode.log
cargo run -q -- install greatsql@8.4 --parallel 8 --toolchain clang --lto --ui plain > "$log" 2>&1
grep "LLVM bitcode 成员，不是 ELF，跳过 Strip" "$log"
T=$PWD/.phprt/greatsql-8.4.4-5
"$T/bin/mysqld" --version
w=$(mktemp -d)
printf '#include <mysql.h>\n#include <stdio.h>\nint main(void){printf("%%s\\n", mysql_get_client_info());return 0;}\n' > "$w/cli.c"
ssl=$(ls -d .phprt/opt/openssl-*/lib | head -1)
clang -flto=thin -fuse-ld=bfd -I"$T/include" "$w/cli.c" "$T/lib/libperconaserverclient.a" \
    -L"$ssl" -lstdc++ -lm -lpthread -ldl -lssl -lcrypto -lz -o "$w/cli"
"$w/cli"
