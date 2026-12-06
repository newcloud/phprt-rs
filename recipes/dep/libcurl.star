def target(ctx):
    self = ctx["self"]

    return dep(
        name = "libcurl",
        version = self["version"],
        url = self["url"],
        sha256 = self["sha256"],
        needs = [],
        features = {
            "ssl": feature(
                needs = ["openssl"],
                configure = ["--with-openssl={dep:openssl}"],
                disable = ["--without-ssl"],
            ),
            "nghttp2": feature(
                needs = ["nghttp2"],
                configure = ["--with-nghttp2={dep:nghttp2}"],
                disable = ["--without-nghttp2"],
            ),
        },
        build = autoconf(
            configure = [
                "--prefix={prefix}",
                "--disable-ldap",
                "--disable-ldaps",
                "--disable-manual",
                "--without-libpsl",
                "--without-zstd",
                "--without-brotli",
                "--without-libidn2",
                "--without-libssh2",
                "--without-nghttp3",
                "--without-ngtcp2",
            ],
            # 默认同时构建 .so / .a：shared / static 用对方的 off 关掉一边，
            # both 两份 on 都为空，保留默认的两种产物。
            shared = {
                "on": [],
                "off": ["--disable-shared"],
                "artifacts": ["lib/libcurl.so.4"],
            },
            static = {
                "on": [],
                "off": ["--disable-static"],
                "artifacts": ["lib/libcurl.a"],
            },
            both = True,
        ),
        artifacts = [],
        desc = "libcurl 库，供 PHP curl 扩展链接",
    )


TARGET = target
