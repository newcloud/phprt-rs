def target(ctx):
    self = ctx["self"]

    return dep(
        name = "libpng",
        version = self["version"],
        url = self["url"],
        sha256 = self["sha256"],
        needs = ["zlib"],
        build = autoconf(
            configure = [
                "--prefix={prefix}",
            ],
            shared = {
                "on": [],
                "off": ["--disable-shared"],
                "artifacts": ["lib/libpng16.so"],
            },
            static = {
                "on": [],
                "off": ["--disable-static"],
                "artifacts": ["lib/libpng16.a"],
            },
            both = True,
        ),
        artifacts = [],
        desc = "libpng 库，PHP 8.5 gd 的 PNG 支持必需",
    )


TARGET = target
