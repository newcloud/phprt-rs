def target(ctx):
    self = ctx["self"]

    return dep(
        name = "zlib",
        version = self["version"],
        url = self["url"],
        sha256 = self["sha256"],
        needs = [],
        build = autoconf(
            configure = [
                "--prefix={prefix}",
            ],
            # zlib 默认只编静态库；--shared 同时编 .so 和 .a，所以 shared 也带 .a。
            shared = {"on": ["--shared"], "artifacts": ["lib/libz.so"]},
            static = {"on": [], "artifacts": ["lib/libz.a"]},
            both = True,
        ),
        artifacts = [],
        desc = "zlib 压缩库，供 libpng/freetype 使用",
    )


TARGET = target
