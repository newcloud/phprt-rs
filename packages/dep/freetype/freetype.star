def target(ctx):
    self = ctx["self"]

    return dep(
        needs = ["zlib", "libpng"],
        build = autoconf(
            configure = [
                "--prefix={prefix}",
                "--with-zlib=yes",
                "--with-png=yes",
                "--with-harfbuzz=no",
                "--with-brotli=no",
                "--with-bzip2=no",
            ],
            shared = {
                "on": [],
                "off": ["--disable-shared"],
                "artifacts": ["lib/libfreetype.so"],
            },
            static = {
                "on": [],
                "off": ["--disable-static"],
                "artifacts": ["lib/libfreetype.a"],
            },
        ),
        desc = "FreeType 字体库，供 gd 的 FreeType 支持使用",
    )


TARGET = target
