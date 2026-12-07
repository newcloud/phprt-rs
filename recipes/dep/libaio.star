# libaio：MySQL / InnoDB 的 native AIO 需要 libaio.h 和 -laio。
#
# libaio 没有 configure，src/Makefile 一次同时产出 libaio.a 和 libaio.so.1，
# 所以 shared / static 两段都没有额外开关。Pagure 的发布页随 pagure.io 下线，
# catalog 用 Debian 打包的同一份原始源码。

def target(ctx):
    self = ctx["self"]

    return dep(
        name = "libaio",
        version = self["version"],
        url = self["url"],
        sha256 = self["sha256"],
        needs = [],
        build = script(
            configure = ["make", "prefix={prefix}"],
            make = ["make install prefix={prefix}"],
            clean = ["make", "clean"],
            shared = {
                "on": [],
                "artifacts": ["lib/libaio.so.1"],
            },
            static = {
                "on": [],
                "artifacts": ["lib/libaio.a"],
            },
        ),
        desc = "libaio 异步 IO 库，供 MySQL / InnoDB 的 native AIO 链接",
    )


TARGET = target
