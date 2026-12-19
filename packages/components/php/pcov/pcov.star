def target(ctx):
    self = ctx["self"]

    return component(
        modules = ["pcov"],
        modes = ["shared"],
        tools = [tool("autoconf", min = "2.68")],
        configure = ["--enable-pcov"],
        ini = "20-pcov.ini",
        desc = "代码覆盖率驱动扩展",
    )


TARGET = target
