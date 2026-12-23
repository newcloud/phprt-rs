def target(ctx):
    self = ctx["self"]

    return component(
        modules = ["simplexml"],
        modes = ["static", "shared"],
        needs = ["libxml2", component("libxml")],
        tools = [tool("autoconf", min = "2.68")],
        configure = ["--enable-simplexml"],
        ini = "20-simplexml.ini",
        desc = "SimpleXML 扩展，依赖 libxml 扩展与 libxml2",
    )


TARGET = target
