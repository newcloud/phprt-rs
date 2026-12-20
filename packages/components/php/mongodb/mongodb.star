def target(ctx):
    self = ctx["self"]

    return component(
        modules = ["mongodb"],
        modes = ["static", "shared"],
        needs = ["openssl", "zlib"],
        tools = [tool("autoconf", min = "2.68")],
        # 源码包自带 libbson / libmongoc；TLS 用树内 OpenSSL，压缩用树内 zlib。
        # 其余可选后端关闭，避免探测到宿主库。
        configure = [
            "--enable-mongodb",
            "--with-mongodb-system-libs=no",
            "--with-mongodb-client-side-encryption=no",
            "--with-mongodb-sasl=no",
            "--with-mongodb-snappy=no",
            "--with-mongodb-ssl=openssl",
            "--with-mongodb-zlib=system",
            "--with-mongodb-zstd=no",
        ],
        ignored = {
            "--enable-mongodb-coverage": "调试用途：代码覆盖率",
            "--enable-mongodb-developer-flags": "调试用途：开发者构建开关",
        },
        ini = "20-mongodb.ini",
        desc = "MongoDB 驱动扩展，使用源码包自带 libbson / libmongoc",
    )


TARGET = target
