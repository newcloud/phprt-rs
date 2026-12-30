def target(ctx):
    self = ctx["self"]

    return dep(
        needs = ["openssl", "zlib"],
        # mklove 的 configure.cc 用 $(which install) 找 install；没有 which 时 INSTALL
        # 为空，make install 把 "$(INSTALL) -d ..." 执行成 "d ..." 而失败。
        # Fedora 43 OCI 基础镜像不带 which（2026-12-30 实测）。
        tools = ["which"],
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
                # lds-gen.py 固定把 rd_ut_coverage_check 写进 librdkafka.lds，但它只在
                # ENABLE_CODECOV 时编译（src/rdunittest.c）；lld 默认拒绝版本脚本里的
                # 未定义符号。GNU ld / lld / mold 都认 --undefined-version（FreeBSD
                # ports、Gentoo bug 923949 同样处理）。mklove 的 --LDFLAGS 是追加。
                "--LDFLAGS=-Wl,--undefined-version",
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
