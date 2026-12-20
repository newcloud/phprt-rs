def target(ctx):
    self = ctx["self"]

    return component(
        modules = ["ds"],
        modes = ["static", "shared"],
        tools = [tool("autoconf", min = "2.68")],
        configure = ["--enable-ds"],
        ini = "20-ds.ini",
        desc = "高效内置数据结构扩展（Seq / Map / Set / Heap / Pair）",
    )


TARGET = target
