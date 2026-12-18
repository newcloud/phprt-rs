def target(ctx):
    self = ctx["self"]

    return dep(
        name = "c-ares",
        version = self["version"],
        url = self["url"],
        sha256 = self["sha256"],
        needs = [],
        build = autoconf(
            configure = [
                "--prefix={prefix}",
                "--disable-tests",
            ],
            shared = {
                "on": [],
                "off": ["--disable-shared"],
                "artifacts": ["lib/libcares.so*"],
            },
            static = {
                "on": [],
                "off": ["--disable-static"],
                "artifacts": ["lib/libcares.a"],
            },
        ),
        desc = "c-ares 异步 DNS 库，供 swoole 的 cares feature 使用",
    )


TARGET = target
