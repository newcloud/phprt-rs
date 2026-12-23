def target(ctx):
    self = ctx["self"]

    return component(
        modules = ["dom"],
        modes = ["static", "shared"],
        needs = ["libxml2", component("libxml")],
        tools = [tool("autoconf", min = "2.68")],
        configure = ["--enable-dom"],
        ini = "20-dom.ini",
        desc = "DOM 扩展，依赖 libxml 扩展与 libxml2；xsl 的前置组件",
    )


TARGET = target
