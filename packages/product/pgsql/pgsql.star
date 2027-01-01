# PostgreSQL 服务端产品，18 / 19 共用产品入口。
#
# 第一阶段先做最小闭环：OpenSSL + zlib，关闭需要额外依赖的构建能力。
# 后续再按 FEATURES.md 逐个打开 ICU / LZ4 / Zstd / libxml2 / libxslt / libedit 等。

def target(ctx):
    return product(
        needs = ["openssl", "zlib"],
        build = autoconf(
            configure = [
                "--prefix={tree}",
                "--disable-rpath",
                "--disable-nls",
                "--with-ssl=openssl",
                "--without-readline",
                "--without-icu",
                "--without-lz4",
                "--without-zstd",
                "--without-libxml",
                "--without-libxslt",
            ],
            make = [
                "make",
                "make install",
            ],
        ),
        artifacts = ["bin/postgres"],
        profile = PROFILE,
        desc = "PostgreSQL " + ctx["product_series"] + " 服务端和客户端",
    )


TARGET = target
