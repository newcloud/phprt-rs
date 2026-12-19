def target(ctx):
    self = ctx["self"]

    return dep(
        needs = [],
        build = autoconf(
            configure = [
                "--prefix={prefix}",
                "--enable-lib-only",
            ],
            shared = {
                "on": [],
                "off": ["--disable-shared"],
                "artifacts": ["lib/libnghttp2.so.14"],
            },
            static = {
                "on": [],
                "off": ["--disable-static"],
                "artifacts": ["lib/libnghttp2.a"],
            },
        ),
        desc = "HTTP/2 库，供 libcurl 的 nghttp2 子功能使用",
    )


TARGET = target
