def target(ctx):
    self = ctx["self"]

    return component(
        modules = ["soap"],
        modes = ["static", "shared"],
        needs = ["libxml2", component("libxml")],
        tools = [tool("autoconf", min = "2.68")],
        configure = ["--enable-soap"],
        ini = "20-soap.ini",
        desc = "SOAP 扩展，依赖 libxml 扩展与 libxml2",
    )


TARGET = target
