# PostgreSQL 服务端产品，18 / 19 共用产品入口。
#
# 第一阶段先做最小闭环：OpenSSL + zlib，关闭需要额外依赖的构建能力。
# 后续再按 FEATURES.md 逐个打开 ICU / LZ4 / Zstd / libxml2 / libxslt / libedit 等。

def target(ctx):
    return product(
        needs = [
            "openssl",
            "zlib",
            "icu",
            "lz4",
            "zstd",
            "libxml2",
            "libxslt",
            "editline",
            "libuuid",
        ],
        build = autoconf(
            configure = [
                "--prefix={tree}",
                "--disable-rpath",
                "--disable-nls",
                "--with-ssl=openssl",
                "--with-icu",
                "--with-lz4",
                "--with-zstd",
                "--with-libxml",
                "--with-libxslt",
                "--with-libedit-preferred",
                "--with-uuid=e2fs",
            ],
            make = [
                "make world-bin",
                "make install-world-bin",
            ],
        ),
        artifacts = ["bin/postgres"],
        profile = PROFILE,
        desc = "PostgreSQL " + ctx["product_series"] + " 服务端和客户端",
    )


TARGET = target
