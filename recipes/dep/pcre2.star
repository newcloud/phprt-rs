def target(ctx):
    self = ctx["self"]

    return dep(
        name = "pcre2",
        version = self["version"],
        url = self["url"],
        sha256 = self["sha256"],
        build = autoconf(
            configure = [
                "--prefix={prefix}",
                "--enable-pcre2-8",
                "--disable-pcre2-16",
                "--disable-pcre2-32",
            ],
            shared = {
                "on": [],
                "off": ["--disable-shared"],
                "artifacts": ["lib/libpcre2-8.so"],
            },
            static = {
                "on": [],
                "off": ["--disable-static"],
                "artifacts": ["lib/libpcre2-8.a"],
            },
        ),
        desc = "PCRE2 正则库，供 nginx 的 location 正则使用",
    )


TARGET = target
