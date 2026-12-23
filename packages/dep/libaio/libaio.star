# libaio：MySQL / InnoDB 的 native AIO 需要 libaio.h 和 -laio。
#
# libaio 用内联汇编 .symver 实现符号版本，GCC LTO 会把版本别名合成
# io_queue_wait@@LIBAIO_0.4 并触发 assembler 错误（Fedora 也以
# %define _lto_cflags %{nil} 禁用 libaio 的 LTO），所以明确声明不参与 LTO。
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
        lto = "off",
        desc = "libaio 异步 IO 库，供 MySQL / InnoDB 的 native AIO 链接",
    )


TARGET = target
