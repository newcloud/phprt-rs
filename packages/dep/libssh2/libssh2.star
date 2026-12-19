def target(ctx):
    self = ctx["self"]

    return dep(
        needs = ["openssl", "zlib"],
        build = autoconf(
            configure = [
                "--prefix={prefix}",
                "--with-crypto=openssl",
                "--with-libz",
            ],
            shared = {
                "on": [],
                "off": ["--disable-shared"],
                "artifacts": ["lib/libssh2.so"],
            },
            static = {
                "on": [],
                "off": ["--disable-static"],
                "artifacts": ["lib/libssh2.a"],
            },
        ),
        desc = "libssh2 库，供 PHP ssh2 扩展链接",
    )


TARGET = target
