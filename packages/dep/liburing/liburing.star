# liburing：swoole 的 io_uring 支持需要 liburing.h 和 -luring。
#
# liburing 的 src/Makefile 一次同时产出 liburing.a / liburing.so（以及对应的
# -ffi 变体），所以 shared / static 两段都没有额外开关。
def target(ctx):
    return dep(
        needs = [],
        build = script(
            configure = [
                "./configure",
                "--prefix={prefix}",
                "--includedir={prefix}/include",
                "--libdir={prefix}/lib",
                "--libdevdir={prefix}/lib",
            ],
            make = ["make -C src", "make install"],
            shared = {
                "on": [],
                "artifacts": ["lib/liburing.so", "lib/liburing-ffi.so"],
            },
            static = {
                "on": [],
                "artifacts": ["lib/liburing.a", "lib/liburing-ffi.a"],
            },
        ),
        desc = "liburing 库，供 swoole 的 io_uring 支持链接",
    )


TARGET = target
