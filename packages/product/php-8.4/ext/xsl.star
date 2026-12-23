def target(ctx):
    self = ctx["self"]

    return component(
        modules = ["xsl"],
        modes = ["static", "shared"],
        needs = ["libxslt", component("dom"), component("libxml")],
        tools = [tool("autoconf", min = "2.68")],
        configure = ["--with-xsl"],
        ini = "20-xsl.ini",
        desc = "XSLT 扩展，依赖 libxslt；还需要 dom 组件（和 libxml 组件）",
    )


TARGET = target
