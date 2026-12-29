def target(ctx):
    self = ctx["self"]

    return dep(
        needs = [],
        build = autoconf(
            configure = [
                "--prefix={prefix}",
                "--disable-docs",
                "--disable-nls",
            ],
            shared = {
                "on": [],
                "off": ["--disable-shared"],
                "artifacts": ["lib/libexif.so"],
            },
            static = {
                "on": [],
                "off": ["--disable-static"],
                "artifacts": ["lib/libexif.a"],
            },
        ),
        artifacts = ["lib/pkgconfig/libexif.pc"],
        desc = "libexif EXIF 解析库，供 libvips 读写 EXIF",
    )


TARGET = target
