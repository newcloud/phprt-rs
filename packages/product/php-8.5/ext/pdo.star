def target(ctx):
    self = ctx["self"]

    return component(
        modules = ["pdo"],
        modes = ["static", "shared"],
        tools = [tool("autoconf", min = "2.68")],
        configure = ["--enable-pdo"],
        ini = "20-pdo.ini",
        desc = "PDO 数据访问基础扩展",
    )


TARGET = target
