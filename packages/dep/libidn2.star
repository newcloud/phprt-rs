def target(ctx):
    self = ctx["self"]

    return dep(
        name = "libidn2",
        version = self["version"],
        url = self["url"],
        sha256 = self["sha256"],
        needs = ["libunistring"],
        build = autoconf(
            configure = [
                "--prefix={prefix}",
                "--disable-rpath",
                "--disable-nls",
                # 不编 Texinfo 文档：构建机没有 makeinfo 时 doc 子目录会直接失败。
                "--disable-doc",
            ],
            # libtool 项目，shared / static 分两遍构建。
            shared = {
                "on": [],
                "off": ["--disable-shared"],
                "artifacts": ["lib/libidn2.so"],
            },
            static = {
                "on": [],
                "off": ["--disable-static"],
                "artifacts": ["lib/libidn2.a"],
            },
        ),
        desc = "libidn2 库，libcurl 的 IDN 后端（经 libunistring）",
    )


TARGET = target
