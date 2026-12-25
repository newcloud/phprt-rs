#!/usr/bin/env bash
# GreatSQL（lto = "self"）Clang LTO 安装：静态库不 Strip，安装成功。
set -euo pipefail
cd "$(dirname "$0")/../../../.."
cargo run -q -- plan greatsql@8.4 --toolchain clang --lto | grep "静态库不 Strip"
cargo run -q -- install greatsql@8.4 --parallel 8 --toolchain clang --lto --ui plain
T=.phprt/greatsql-8.4.4-5
m=$(llvm-ar t $T/lib/libcoredumper.a | head -1)
llvm-ar p $T/lib/libcoredumper.a "$m" | head -c4 | od -An -c
$T/bin/mysqld --version
