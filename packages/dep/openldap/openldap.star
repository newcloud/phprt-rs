def target(ctx):
    self = ctx["self"]

    return dep(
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
                "artifacts": ["lib/libldap.so", "lib/liblber.so"],
            },
            static = {
                "on": [
                    # Platform Bundle 默认打开 openssl 的 zlib feature，静态
                    # libcrypto.a 因此引用 zlib 符号（libcrypto.pc 的
                    # Libs.private 有 -lz）。OpenLDAP configure 只做
                    # AC_CHECK_LIB(ssl) 链接探测，不读 openssl.pc，静态构建
                    # 时补上 -lz，否则报 Could not locate TLS/SSL package。
                    "LIBS=-lz",
                ],
                "off": ["--disable-static"],
                "artifacts": ["lib/libldap.a", "lib/liblber.a"],
            },
        ),
        desc = "OpenLDAP 客户端库，libcurl 的 LDAP/LDAPS 后端",
    )


TARGET = target
