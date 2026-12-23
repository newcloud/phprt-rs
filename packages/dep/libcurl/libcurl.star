def target(ctx):
    self = ctx["self"]
    line = self["line"]

    return dep(
        needs = [],
        features = {
            "ssl": feature(
                needs = ["openssl"],
                configure = [
                    "--with-openssl={dep:openssl}",
                    # 不把构建机的 CA 路径烘死进 CURL_CA_BUNDLE / CURL_CA_PATH。
                    # 运行时优先用调用方的 CAINFO（PHP 的 curl.cainfo），没有时
                    # 由 --with-ca-fallback 走 OpenSSL 默认路径（读 SSL_CERT_FILE，
                    # 兜底 OPENSSLDIR）。这三个开关要求 TLS 后端是 OpenSSL，
                    # 所以放在 ssl feature 里，不放到公共 configure。
                    "--without-ca-bundle",
                    "--without-ca-path",
                    "--with-ca-fallback",
                ],
                disable = ["--without-ssl"],
            ),
            "nghttp2": feature(
                needs = ["nghttp2"],
                configure = ["--with-nghttp2={dep:nghttp2}"],
                disable = ["--without-nghttp2"],
            ),
            "zlib": feature(
                needs = ["zlib"],
                configure = ["--with-zlib={dep:zlib}"],
                disable = ["--without-zlib"],
            ),
            "libidn2": feature(
                needs = ["libidn2"],
                configure = ["--with-libidn2={dep:libidn2}"],
                disable = ["--without-libidn2"],
            ),
            "gssapi": feature(
                needs = ["krb5"],
                configure = ["--with-gssapi={dep:krb5}"],
                disable = ["--without-gssapi"],
            ),
            "brotli": feature(
                needs = ["libbrotli"],
                configure = ["--with-brotli={dep:libbrotli}"],
                disable = ["--without-brotli"],
            ),
            "libpsl": feature(
                needs = ["libpsl"],
                configure = ["--with-libpsl={dep:libpsl}"],
                disable = ["--without-libpsl"],
            ),
            "libssh": feature(
                needs = ["libssh"],
                configure = ["--with-libssh={dep:libssh}"],
                disable = ["--without-libssh"],
            ),
            "ldap": feature(
                needs = ["openldap"],
                # 7.88 没有 --with-ldap=PATH，只有 --with-ldap-lib / --with-lber-lib；
                # 头文件和库靠 build_env 注入的 CPPFLAGS / LDFLAGS 找。
                configure = ["--enable-ldap", "--enable-ldaps"],
                disable = ["--disable-ldap", "--disable-ldaps"],
            ),
            "bin": feature(
                desc = "构建并安装 curl / wcurl / curl-config 可执行文件",
                # 7.88 没有 wcurl，scripts/ 下也没有安装脚本的目标。
                make = [
                    "make -C src install-binPROGRAMS",
                    "make install-binSCRIPTS",
                ] + (["make -C scripts install-dist_binSCRIPTS"] if line != "7.88" else []),
            ),
        },
        ignored = {
            "--with-quiche": "缺依赖（未排期）：HTTP/3 的 quiche 栈",
            "--enable-ares": "少用：DNS 统一用 threaded resolver，不引入 c-ares",
            "--with-winidn": "少用：Windows 专用 IDN 后端",
        },
        build = autoconf(
            configure = [
                "--prefix={prefix}",
                "--disable-manual",
            ] + (
                # 7.88 的 configure 没有 docs 开关，默认也不构建 docs。
                ["--disable-docs"] if line != "7.88" else []
            ) + (
                # 7.88 的 IPv6 configure 探测用无返回类型的 main()，在 GCC 15 / gnu17
                # 下直接编译报错导致误判为不可用；没有 IPv6 时 libcurl 会拒绝
                # CURLOPT_ADDRESS_SCOPE，pecl_http 的默认 address_scope 选项就让每次
                # enqueue 失败。8.23 的探测已修复，不需要强制。
                ["--enable-ipv6"] if line == "7.88" else []
            ) + [
                "--without-zstd",
                "--without-libssh2",
                # 不写 --without-libgsasl 时，构建机装了 libgsasl-devel 就会被
                # AC_SEARCH_LIBS 静默打开 SCRAM 支持。
                "--without-libgsasl",
                "--without-nghttp3",
                "--without-ngtcp2",
            ],
            # 默认只构建并安装库、头文件、pkg-config 和 curl-config 脚本，不编 libcurlu /
            # curl 工具 / wcurl；ext-http 的 configure 用 curl-config 探测 libcurl。
            # 需要命令行程序时打开 bin feature。
            make = [
                "make -C lib install-libLTLIBRARIES",
                "make install-pkgconfigDATA",
                "make install-binSCRIPTS",
                "make -C include install",
            ],
            # 默认同时构建 .so / .a：shared / static 用对方的 off 关掉一边；
            # static+shared 分两遍构建。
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
        ),
        desc = "libcurl 库，供 PHP curl 扩展链接",
    )


TARGET = target
