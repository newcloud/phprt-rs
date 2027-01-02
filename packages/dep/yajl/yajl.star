# yajl：JSON 解析库，libmodsecurity 的强制依赖（JSON 审计日志 / 测试）。
# 上游提供 CMake，但 CMakeLists 写的是 cmake_minimum_required(2.6)，且
# reformatter/verify 里用 GET_TARGET_PROPERTY(... LOCATION)（CMake 4 已拒绝），
# 直接 cmake 配置失败。源码是 9 个 C 文件的小库，用 script 直接编；头文件在
# src/api/，yajl_version.h 按 yajl_version.h.cmake 的内容生成。
def target(ctx):
    self = ctx["self"]
    version = self["version"]
    major, minor, micro = version.split(".")
    soname = "libyajl.so." + major
    libname = "libyajl.so." + version

    # 花括号用八进制 printf 生成，避免模板里的 { } 被当成占位符。
    gen_header = "LBR=$(printf '\\173'); RBR=$(printf '\\175'); printf '%s\\n' '#ifndef YAJL_VERSION_H_' '#define YAJL_VERSION_H_' '' '#include <yajl/yajl_common.h>' '' '#define YAJL_MAJOR " + major + "' '#define YAJL_MINOR " + minor + "' '#define YAJL_MICRO " + micro + "' '' '#define YAJL_VERSION ((YAJL_MAJOR * 10000) + (YAJL_MINOR * 100) + YAJL_MICRO)' '' '#ifdef __cplusplus' 'extern \"C\" '\"$LBR\" '#endif' '' 'extern int YAJL_API yajl_version(void);' '' '#ifdef __cplusplus' \"$RBR\" '#endif' '' '#endif' > gen/yajl/yajl_version.h"

    return dep(
        needs = [],
        build = script(
            make = [
                "mkdir -p gen/yajl",
                "cp src/api/yajl_common.h src/api/yajl_parse.h src/api/yajl_gen.h src/api/yajl_tree.h gen/yajl/",
                gen_header,
                "CC=\"$CC\"; [ -n \"$CC\" ] || CC=cc; $CC -O2 -fPIC -DYAJL_BUILD -Igen -Isrc -c src/yajl.c src/yajl_lex.c src/yajl_parser.c src/yajl_buf.c src/yajl_encode.c src/yajl_gen.c src/yajl_alloc.c src/yajl_tree.c src/yajl_version.c",
                "AR=\"$AR\"; [ -n \"$AR\" ] || AR=ar; $AR rcs libyajl.a yajl.o yajl_lex.o yajl_parser.o yajl_buf.o yajl_encode.o yajl_gen.o yajl_alloc.o yajl_tree.o yajl_version.o",
                "CC=\"$CC\"; [ -n \"$CC\" ] || CC=cc; $CC -O2 -fPIC -shared $LDFLAGS -Wl,-soname," + soname + " -o " + libname + " yajl.o yajl_lex.o yajl_parser.o yajl_buf.o yajl_encode.o yajl_gen.o yajl_alloc.o yajl_tree.o yajl_version.o",
                "install -d {prefix}/lib {prefix}/include/yajl {prefix}/lib/pkgconfig",
                "install -m 0644 libyajl.a {prefix}/lib/libyajl.a",
                "install -m 0755 " + libname + " {prefix}/lib/" + libname,
                "ln -sf " + libname + " {prefix}/lib/" + soname,
                "ln -sf " + soname + " {prefix}/lib/libyajl.so",
                "install -m 0644 gen/yajl/yajl_parse.h gen/yajl/yajl_gen.h gen/yajl/yajl_common.h gen/yajl/yajl_tree.h gen/yajl/yajl_version.h {prefix}/include/yajl/",
                "printf '%s\\n' 'prefix={prefix}' 'exec_prefix={prefix}' 'libdir={prefix}/lib' 'includedir={prefix}/include' '' 'Name: yajl' 'Description: Yet Another JSON Library' 'Version: " + version + "' 'Cflags: -I{prefix}/include' 'Libs: -L{prefix}/lib -lyajl' > {prefix}/lib/pkgconfig/yajl.pc",
            ],
            shared = {
                "on": [],
                "artifacts": ["lib/libyajl.so"],
            },
            static = {
                "on": [],
                "artifacts": ["lib/libyajl.a"],
            },
        ),
        artifacts = ["include/yajl/yajl_parse.h", "lib/pkgconfig/yajl.pc"],
        desc = "yajl：JSON 解析库，libmodsecurity 强制依赖",
    )


TARGET = target
