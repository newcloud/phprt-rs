def target(ctx):
    return dep(
        needs = [],
        build = autoconf(
            configure = [
                "--prefix={prefix}",
            ],
            # zlib 默认只编静态库；--shared 同时编 .so 和 .a，所以 shared 也带 .a。
            shared = {"on": ["--shared"], "artifacts": ["lib/libz.so"]},
            static = {"on": [], "artifacts": ["lib/libz.a"]},
        ),
        desc = "zlib 压缩库，供 libpng/freetype/libcurl 使用",
    )


TARGET = target
