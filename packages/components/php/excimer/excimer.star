def target(ctx):
    self = ctx["self"]

    return component(
        modules = ["excimer"],
        modes = ["static", "shared"],
        tools = [tool("autoconf", min = "2.68")],
        configure = ["--enable-excimer"],
        ini = "20-excimer.ini",
        desc = "Excimer 低开销定时器与采样分析扩展",
    )


TARGET = target
