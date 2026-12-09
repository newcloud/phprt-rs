def target(ctx):
    self = ctx["self"]

    return dep(
        name = "openldap",
        version = self["version"],
        url = self["url"],
        sha256 = self["sha256"],
        needs = ["openssl"],
        build = autoconf(
            configure = [
                "--prefix={prefix}",
                # 只要客户端库；slapd / 后端 / overlay 都不编。
                "--disable-slapd",
                "--disable-backends",
                "--disable-overlays",
                "--disable-modules",
                "--disable-sql",
                # LDAPS 需要 OpenLDAP 自己带 TLS 支持，用树内 OpenSSL。
                "--with-tls=openssl",
                "--without-cyrus-sasl",
                "--disable-nls",
                "--disable-rpath",
            ],
            # libtool 项目，shared / static 分两遍构建。
            shared = {
                "on": [],
                "off": ["--disable-shared"],
                "artifacts": ["lib/libldap.so"],
            },
            static = {
                "on": [],
                "off": ["--disable-static"],
                "artifacts": ["lib/libldap.a"],
            },
        ),
        desc = "OpenLDAP 客户端库，libcurl 的 LDAP/LDAPS 后端",
    )


TARGET = target
