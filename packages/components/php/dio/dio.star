def target(ctx):
    self = ctx["self"]

    return component(
        modules = ["dio"],
        modes = ["shared"],
        tools = [tool("autoconf", min = "2.68")],
        configure = ["--enable-dio"],
        ini = "20-dio.ini",
        desc = "POSIX 直接 I/O 扩展",
    )


TARGET = target
