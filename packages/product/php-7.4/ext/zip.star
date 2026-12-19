def target(ctx):
    self = ctx["self"]

    return component(
        modules = ["zip"],
        modes = ["static", "shared"],
        # shared 走 standalone / phpize，需要 autoconf；static 只用不到。
        tools = [tool("autoconf", min = "2.68")],
        needs = ["libzip"],
        dep_configure = {"libzip": []},
        configure = ["--with-zip={dep:libzip}"],
        ini = "20-zip.ini",
        desc = "ZIP 归档扩展",
    )


TARGET = target
