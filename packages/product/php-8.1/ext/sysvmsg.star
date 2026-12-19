def target(ctx):
    self = ctx["self"]

    return component(
        modules = ["sysvmsg"],
        modes = ["static", "shared"],
        # shared 走 standalone / phpize，需要 autoconf；static 只用不到。
        tools = [tool("autoconf", min = "2.68")],
        configure = ["--enable-sysvmsg"],
        ini = "20-sysvmsg.ini",
        desc = "System V 消息队列扩展",
    )


TARGET = target
