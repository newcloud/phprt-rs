def target(ctx):
    self = ctx["self"]

    return component(
        modules = ["ldap"],
        modes = ["static", "shared"],
        needs = ["openldap"],
        tools = [tool("autoconf", min = "2.68")],
        dep_configure = {"openldap": []},
        # PHP ldap 的 config.m4 手工加 -lldap -llber，不读取 libldap.pc 的
        # Libs.private；静态折叠到产品时 libldap.a 还需要 OpenSSL 符号，而
        # OpenSSL 静态库带 zlib feature，libcrypto.a 还引用 zlib 符号。PHP 的
        # PHP_ADD_LIBRARY 会把 -lldap -llber 前置到 LIBS，所以预先在 LIBS 末尾放
        # -lssl -lcrypto -lz，链接顺序才是 -lldap -llber ... -lssl -lcrypto -lz。
        env = {"LIBS": "-lssl -lcrypto -lz"},
        configure = ["--with-ldap={dep:openldap}"],
        ignored = {
            "--with-ldap-sasl": "少用：未引入 Cyrus SASL，LDAP 使用 OpenLDAP 默认认证能力",
        },
        ini = "20-ldap.ini",
        desc = "LDAP 扩展，依赖 OpenLDAP 客户端库",
    )


TARGET = target
