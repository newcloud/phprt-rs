def target(ctx):
    self = ctx["self"]

    return component(
        modules = ["shmop"],
        modes = ["static", "shared"],
        # shared 走 standalone / phpize，需要 autoconf；static 只用不到。
        tools = [tool("autoconf", min = "2.68")],
        configure = ["--enable-shmop"],
        ini = "20-shmop.ini",
        desc = "共享内存操作扩展",
    )


TARGET = target
