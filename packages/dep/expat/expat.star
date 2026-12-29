# libexpat：XML 解析库，供 libvips 使用（libvips meson.build 第 74 行
# dependency('expat') 是必需依赖）。
#
# - xmlwf 命令、examples、tests、docbook 手册都不需要，全部关掉；
#   --without-tests 同时去掉 configure.ac 第 228 行起对 C++11 编译器的要求。
def target(ctx):
    return dep(
        build = autoconf(
            configure = [
                "--prefix={prefix}",
                "--without-xmlwf",
                "--without-examples",
                "--without-tests",
                "--without-docbook",
            ],
            shared = {
                "on": [],
                "off": ["--disable-shared"],
                "artifacts": ["lib/libexpat.so*"],
            },
            static = {
                "on": [],
                "off": ["--disable-static"],
                "artifacts": ["lib/libexpat.a"],
            },
        ),
        artifacts = [
            "include/expat.h",
            "lib/pkgconfig/expat.pc",
        ],
        desc = "libexpat XML 解析库，供 libvips 使用",
    )


TARGET = target
