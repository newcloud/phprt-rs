def target(ctx):
    self = ctx["self"]

    return component(
        modules = ["xmlreader"],
        modes = ["static", "shared"],
        needs = ["libxml2", component("libxml")],
        tools = [tool("autoconf", min = "2.68")],
        configure = ["--enable-xmlreader"],
        ini = "20-xmlreader.ini",
        desc = "XMLReader 扩展，依赖 libxml 扩展与 libxml2",
    )


TARGET = target
