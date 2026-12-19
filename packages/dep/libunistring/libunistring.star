def target(ctx):
    self = ctx["self"]

    return dep(
        needs = [],
        build = autoconf(
            configure = [
                "--prefix={prefix}",
                "--disable-rpath",
            ],
            # libtool 项目，shared / static 分两遍构建。
            shared = {
                "on": [],
                "off": ["--disable-shared"],
                "artifacts": ["lib/libunistring.so"],
            },
            static = {
                "on": [],
                "off": ["--disable-static"],
                "artifacts": ["lib/libunistring.a"],
            },
        ),
        desc = "libunistring 库，libidn2 / libpsl 的 Unicode 转换依赖",
    )


TARGET = target
