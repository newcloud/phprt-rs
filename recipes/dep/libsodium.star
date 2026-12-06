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
                # libsodium 默认给静态库追加 -fPIE；-fPIE 在 -fPIC 之后生效，
                # 产出的 .a 不能链进共享库（PHP embed 的 libphp.so）。
                "--disable-pie",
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
        ),
        desc = "libsodium 库，供 PHP sodium 扩展链接",
    )


TARGET = target
