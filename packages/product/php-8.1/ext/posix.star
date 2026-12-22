def target(ctx):
    self = ctx["self"]

    return component(
        modules = ["posix"],
        modes = ["static", "shared"],
        tools = [tool("autoconf", min = "2.68")],
        configure = ["--enable-posix"],
        ini = "20-posix.ini",
        desc = "POSIX 进程 / 系统接口扩展",
    )


TARGET = target
