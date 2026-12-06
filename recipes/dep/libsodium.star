def target(ctx):
    self = ctx["self"]

    return dep(
        name = "libsodium",
        version = self["version"],
        url = self["url"],
        sha256 = self["sha256"],
        needs = [],
        build = autoconf(
            configure = [
                "--prefix={prefix}",
            ],
            shared = {
                "on": [],
                "off": ["--disable-shared"],
                "artifacts": ["lib/libsodium.so"],
            },
            static = {
                "on": [],
                "off": ["--disable-static"],
                "artifacts": ["lib/libsodium.a"],
            },
            both = True,
        ),
        artifacts = [],
        desc = "libsodium 库，供 PHP sodium 扩展链接",
    )


TARGET = target
