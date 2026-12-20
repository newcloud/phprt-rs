def target(ctx):
    self = ctx["self"]

    return dep(
        needs = ["openssl", "zlib"],
        build = autoconf(
            configure = [
                "--prefix={prefix}",
                "--enable-ssl",
                "--enable-zlib",
                "--disable-gssapi",
                "--disable-sasl",
                "--disable-zstd",
                "--disable-lz4-ext",
                "--disable-curl",
            ],
            # 上游一次构建固定产 .so 和 .a，没有只产一种的开关；
            # 两份 on / off 都为空。
            shared = {
                "on": [],
                "off": [],
                "artifacts": ["lib/librdkafka.so"],
            },
            static = {
                "on": [],
                "off": [],
                "artifacts": ["lib/librdkafka.a"],
            },
        ),
        desc = "librdkafka 库，供 PHP rdkafka 扩展链接",
    )


TARGET = target
