def target(ctx):
    self = ctx["self"]

    return component(
        modules = ["sysvshm"],
        modes = ["static", "shared"],
        # shared 走 standalone / phpize，需要 autoconf；static 只用不到。
        tools = [tool("autoconf", min = "2.68")],
        configure = ["--enable-sysvshm"],
        ini = "20-sysvshm.ini",
        desc = "System V 共享内存扩展",
    )


TARGET = target
