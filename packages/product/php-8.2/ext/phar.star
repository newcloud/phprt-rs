def target(ctx):
    self = ctx["self"]

    return component(
        modules = ["phar"],
        modes = ["static", "shared"],
        tools = [tool("autoconf", min = "2.68")],
        configure = ["--enable-phar"],
        ini = "20-phar.ini",
        desc = "Phar 归档扩展",
    )


TARGET = target
