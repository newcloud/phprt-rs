def target(ctx):
    self = ctx["self"]

    return component(
        modules = ["xml"],
        modes = ["static", "shared"],
        needs = ["libxml2", component("libxml")],
        tools = [tool("autoconf", min = "2.68")],
        ignored = {
            "--with-expat": "少用：默认使用 libxml2 解析，不引入 expat",
        },
        configure = ["--enable-xml"],
        ini = "20-xml.ini",
        desc = "XML 扩展，依赖 libxml 扩展与 libxml2",
    )


TARGET = target
