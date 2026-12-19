def target(ctx):
    self = ctx["self"]

    return component(
        modules = ["tidy"],
        modes = ["static", "shared"],
        needs = ["tidy"],
        tools = [tool("autoconf", min = "2.68")],
        dep_configure = {"tidy": []},
        configure = ["--with-tidy={dep:tidy}"],
        ini = "20-tidy.ini",
        desc = "PHP tidy 扩展，依赖 HTML Tidy（libtidy）",
    )


TARGET = target
