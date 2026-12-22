def target(ctx):
    self = ctx["self"]

    return component(
        modules = ["ctype"],
        modes = ["static", "shared"],
        tools = [tool("autoconf", min = "2.68")],
        configure = ["--enable-ctype"],
        ini = "20-ctype.ini",
        desc = "字符类型检查扩展（ctype）",
    )


TARGET = target
