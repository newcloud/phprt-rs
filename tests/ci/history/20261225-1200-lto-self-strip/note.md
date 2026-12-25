# lto = "self" + Clang 静态库不 Strip（2026-12-25）

之前 `install greatsql@8.4 --toolchain clang --lto` 在 Strip 阶段报 `llvm-strip: ...
libcoredumper.a(coredumper.c.o): The file was not recognized as a valid object file`：
上游 WITH_LTO 在 Clang 下只加 `-flto`，`.o` 是纯 bitcode。按能力表
`[compilers.clang.lto] self_static_strip = false` 跳过 `.a` 后安装通过（rc=0）：
`libcoredumper.a` 成员头为 `BC\xC0\xDE`，`mysqld --version` 正常，`mysqld` 无 `.debug_info`；
`plan` 在 greatsql 节点显示 `strip      静态库不 Strip（…）`。
