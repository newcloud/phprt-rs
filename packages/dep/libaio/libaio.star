# libaio：MySQL / InnoDB 的 native AIO 需要 libaio.h 和 -laio。
#
# libaio 没有 configure，src/Makefile 一次同时产出 libaio.a 和 libaio.so.1，
# 所以 shared / static 两段都没有额外开关。
def target(ctx):
    return dep(
        needs = [],
        build = script(
            configure = ["make", "prefix={prefix}"],
            make = ["make install prefix={prefix}"],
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
