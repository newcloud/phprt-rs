def target(ctx):
    self = ctx["self"]

    return dep(
        needs = ["libxml2"],
        build = autoconf(
            configure = [
                "--prefix={prefix}",
                "--without-python",
                # 1.1.43 起 EXSLT crypto、动态插件、调试输出和 debugger 默认关闭；
                # 这里显式写出来，避免 configure 探测到宿主库后改变行为。
                "--without-crypto",
                "--without-plugins",
                "--without-debug",
                "--without-debugger",
            ],
            shared = {
                "on": [],
                "off": ["--disable-shared"],
                "artifacts": ["lib/libxslt.so", "lib/libexslt.so"],
            },
            static = {
                "on": ["--enable-static"],
                "off": ["--disable-static"],
                "artifacts": ["lib/libxslt.a", "lib/libexslt.a"],
            },
        ),
        desc = "libxslt / libexslt 库，供 PHP xsl 扩展链接",
    )


TARGET = target
