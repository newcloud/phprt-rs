def target(ctx):
    self = ctx["self"]

    return component(
        modules = ["sysvsem"],
        modes = ["static", "shared"],
        # shared 走 standalone / phpize，需要 autoconf；static 只用不到。
        tools = [tool("autoconf", min = "2.68")],
        configure = ["--enable-sysvsem"],
        ini = "20-sysvsem.ini",
        desc = "System V 信号量扩展",
    )


TARGET = target
