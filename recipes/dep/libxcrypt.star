def target(ctx):
    self = ctx["self"]

    # 同时声明 shared / static 两种能力；具体用哪种由依赖变体请求决定。
    # --enable-obsolete-api=no 时 SONAME 是 libcrypt.so.2，只供 phprt 编译且带
    # rpath 的消费者使用，不是宿主 libcrypt.so.1 的替代品。
    # obsolete API 只影响给旧二进制提供的 crypt@GLIBC_2.2.5 兼容符号，
    # 新编译的目标不需要。
    return dep(
        name = "libxcrypt",
        version = self["version"],
        url = self["url"],
        sha256 = self["sha256"],
        needs = [],
        # configure 用 build-aux/scripts/expand-selected-hashes（Perl）展开哈希列表；
        # Debian / Ubuntu 的 perl-base 缺 open.pm，必须要求完整 perl 包。
        tools = [tool("perl", min = "5.20", feature_checks = ["open"])],
        build = autoconf(
            configure = [
                "--prefix={prefix}",
                "--enable-obsolete-api=no",
            ],
            shared = {
                "on": ["--enable-shared"],
                "off": ["--disable-shared"],
                "artifacts": [
                    "lib/libcrypt.so.2.0.0",
                    "lib/libcrypt.so.2",
                    "lib/libcrypt.so",
                ],
            },
            static = {
                "on": ["--enable-static"],
                "off": ["--disable-static"],
                "artifacts": ["lib/libcrypt.a"],
            },
        ),
        desc = "libxcrypt 库，供 nginx / PHP 的 crypt() 使用",
    )


TARGET = target
