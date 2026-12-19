def target(ctx):
    self = ctx["self"]

    return component(
        modules = ["pcntl"],
        modes = ["static", "shared"],
        # shared 走 standalone / phpize，需要 autoconf；static 只用不到。
        tools = [tool("autoconf", min = "2.68")],
        configure = ["--enable-pcntl"],
        ini = "20-pcntl.ini",
        desc = "进程控制扩展（fork/signal），仅 CLI/CGI",
    )


TARGET = target
