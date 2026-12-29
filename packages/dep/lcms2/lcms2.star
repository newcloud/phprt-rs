def target(ctx):
    self = ctx["self"]

    return dep(
        needs = [],
        build = autoconf(
            configure = [
                "--prefix={prefix}",
                # jpeg / tiff / zlib 只给 jpgicc / tificc 工具用，库本身不需要；
                # configure.ac 第 137～140、319 行 zlib 默认 yes，会探测宿主库，显式关掉。
                "--without-jpeg",
                "--without-tiff",
                "--without-zlib",
            ],
            shared = {
                "on": [],
                "off": ["--disable-shared"],
                "artifacts": ["lib/liblcms2.so"],
            },
            static = {
                "on": [],
                "off": ["--disable-static"],
                "artifacts": ["lib/liblcms2.a"],
            },
        ),
        artifacts = ["lib/pkgconfig/lcms2.pc"],
        desc = "Little CMS 2 色彩管理库，供 libvips 的 ICC 转换使用",
    )


TARGET = target
