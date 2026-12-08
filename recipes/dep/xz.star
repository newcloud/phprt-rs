def target(ctx):
    self = ctx["self"]

    return dep(
        name = "xz",
        version = self["version"],
        url = self["url"],
        sha256 = self["sha256"],
        needs = [],
        # 只留 liblzma；xz / xzdec / lzmadec / lzmainfo / 脚本和文档都不需要。
        # xz 的 configure 不允许 --with-pic 和「同时构建共享 + 静态」并存，
        # 所以按 shared / static 分两遍；--with-pic 让静态库也能被共享库
        # （PHP embed 的 libphp.so）链接。
        build = autoconf(
            configure = [
                "--prefix={prefix}",
                "--disable-nls",
                "--disable-xz",
                "--disable-xzdec",
                "--disable-lzmadec",
                "--disable-lzmainfo",
                "--disable-scripts",
                "--disable-doc",
            ],
            separate_builds = True,
            shared = {
                "on": ["--with-pic"],
                "off": ["--disable-shared"],
                "artifacts": ["lib/liblzma.so"],
            },
            static = {
                "on": ["--enable-static", "--with-pic"],
                "off": ["--disable-static"],
                "artifacts": ["lib/liblzma.a"],
            },
        ),
        desc = "liblzma 压缩库，供 libzip 的 lzma 后端链接",
    )


TARGET = target
