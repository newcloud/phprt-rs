CATALOG = "zlib-ng"

COMPAT = {
    "2.3": {"zlib": ["1.3"]},
}


def target(ctx):
    self = ctx["self"]

    return dep(
        name = "zlib",
        version = self["version"],
        url = self["url"],
        sha256 = self["sha256"],
        needs = [],
        configure = [
            "./configure",
            "--zlib-compat",
            "--prefix={prefix}",
        ],
        make = ["make", "make install"],
        artifacts = ["lib/libz.so"],
        desc = "zlib-ng 的 zlib 兼容构建，供 libpng/freetype 使用",
    )


TARGET = target
