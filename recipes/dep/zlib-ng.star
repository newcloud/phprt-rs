def target(ctx):
    self = ctx["self"]

    return dep(
        name = "zlib-ng",
        version = self["version"],
        url = self["url"],
        sha256 = self["sha256"],
        needs = [],
        configure = [
            "./configure",
            "--prefix={prefix}",
        ],
        make = ["make", "make install"],
        artifacts = ["lib/libz-ng.so"],
        desc = "zlib-ng 压缩库（native API，libz-ng.so）",
    )


TARGET = target
