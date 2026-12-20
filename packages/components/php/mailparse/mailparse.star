def target(ctx):
    self = ctx["self"]

    return component(
        modules = ["mailparse"],
        modes = ["static", "shared"],
        tools = [tool("autoconf", min = "2.68")],
        configure = ["--enable-mailparse"],
        ini = "20-mailparse.ini",
        desc = "邮件消息解析扩展",
    )


TARGET = target
