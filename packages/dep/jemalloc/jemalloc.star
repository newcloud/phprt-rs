# jemalloc 内存分配器基础库。
#
# prof feature 控制编译期是否带 heap profiling 能力；默认关闭。
# --disable-cxx 不需要 jemalloc 的 C++ 集成，避免增加 C++ 编译器要求；
# --disable-doc 不生成文档，避免 xsltproc 等构建期工具依赖。
# 不设置 --with-jemalloc-prefix，保持默认的 malloc 符号替换行为。
def target(ctx):
    return dep(
        needs = [],
        features = {
            "prof": feature(
                configure = ["--enable-prof"],
                disable = ["--disable-prof"],
                desc = "heap profiling / mallctl prof 支持",
            ),
        },
        build = autoconf(
            configure = [
                "--prefix={prefix}",
                "--disable-cxx",
                "--disable-doc",
            ],
            shared = {
                "on": ["--enable-shared"],
                "off": ["--disable-shared"],
                "artifacts": ["lib/libjemalloc.so*"],
            },
            static = {
                "on": ["--enable-static"],
                "off": ["--disable-static"],
                "artifacts": ["lib/libjemalloc.a"],
            },
        ),
        artifacts = [
            "include/jemalloc/jemalloc.h",
            "lib/pkgconfig/jemalloc.pc",
        ],
        desc = "jemalloc 内存分配器基础库",
    )


TARGET = target
