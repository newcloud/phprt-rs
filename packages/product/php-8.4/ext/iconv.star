def target(ctx):
    self = ctx["self"]

    return component(
        modules = ["iconv"],
        modes = ["static", "shared"],
        tools = [tool("autoconf", min = "2.68")],
        configure = ["--with-iconv"],
        ini = "20-iconv.ini",
        desc = "字符集转换扩展（iconv）",
    )


TARGET = target
