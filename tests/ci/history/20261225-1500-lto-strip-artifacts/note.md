# LTO 静态库按成员格式 Strip（2026-12-25）

`install greatsql@8.4 --toolchain clang --lto --parallel 8` 通过（rc=0）。上游 Clang 下只加
`-flto`，`lib/` 里 libcoredumper / libkmip / libkmippp / libmysqlservices /
libperconaserverclient 等归档的成员是纯 bitcode，Strip 检测后逐个提示跳过，例如
`注意: …/libperconaserverclient.a 有 168 个 LLVM bitcode 成员，不是 ELF，跳过 Strip（保留 LTO 内容）`。
`mysqld --version` 正常；用 `libperconaserverclient.a` 以 `clang -flto=thin` 链接最小客户端，
运行输出 `8.4.4-5`。取代 `20261225-1200-lto-self-strip` 的 `self_static_strip` 做法。
