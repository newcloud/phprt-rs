def target(ctx):
    self = ctx["self"]

    return component(
        modules = ["bcmath"],
        modes = ["static", "shared"],
        tools = [tool("autoconf", min = "2.68")],
        configure = ["--enable-bcmath"],
        ini = "20-bcmath.ini",
        desc = "任意精度数学扩展（bcmath）",
    )


TARGET = target
