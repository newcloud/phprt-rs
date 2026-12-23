def target(ctx):
    self = ctx["self"]

    return component(
        modules = ["xmlwriter"],
        modes = ["static", "shared"],
        needs = ["libxml2", component("libxml")],
        tools = [tool("autoconf", min = "2.68")],
        configure = ["--enable-xmlwriter"],
        ini = "20-xmlwriter.ini",
        desc = "XMLWriter 扩展，依赖 libxml 扩展与 libxml2",
    )


TARGET = target
