def target(ctx):
    self = ctx["self"]

    return component(
        modules = ["xz"],
        modes = ["static", "shared"],
        needs = ["xz"],
        tools = [tool("autoconf", min = "2.68")],
        # 上游 config.m4 只认 --with-xz，liblzma 由 pkg-config（树内 xz 依赖）定位；
        # 不传 --with-xz 目录参数，避免依赖被探测到宿主库。
        configure = ["--with-xz"],
        ini = "20-xz.ini",
        desc = "XZ/LZMA2 压缩扩展，依赖树内 xz 库",
    )


TARGET = target
