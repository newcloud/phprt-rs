def target(ctx):
    self = ctx["self"]

    return component(
        modules = ["calendar"],
        modes = ["static", "shared"],
        tools = [tool("autoconf", min = "2.68")],
        configure = ["--enable-calendar"],
        ini = "20-calendar.ini",
        desc = "日历转换扩展（calendar）",
    )


TARGET = target
