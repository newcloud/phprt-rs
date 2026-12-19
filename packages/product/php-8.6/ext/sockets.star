def target(ctx):
    self = ctx["self"]

    return component(
        modules = ["sockets"],
        modes = ["static", "shared"],
        # shared 走 standalone / phpize，需要 autoconf；static 只用不到。
        tools = [tool("autoconf", min = "2.68")],
        configure = ["--enable-sockets"],
        ini = "20-sockets.ini",
        desc = "BSD socket 扩展",
    )


TARGET = target
