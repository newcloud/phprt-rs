def target(ctx):
    self = ctx["self"]

    return component(
        modules = ["intl"],
        modes = ["static", "shared"],
        needs = ["icu"],
        tools = [tool("autoconf", min = "2.68")],
        configure = ["--enable-intl"],
        source_path = "ext/intl",
        ini = "20-intl.ini",
        desc = "PHP intl 扩展，依赖 ICU；支持静态编入和 shared",
    )


TARGET = target
