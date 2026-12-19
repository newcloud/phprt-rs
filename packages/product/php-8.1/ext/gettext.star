def target(ctx):
    self = ctx["self"]

    return component(
        modules = ["gettext"],
        modes = ["static", "shared"],
        # shared 走 standalone / phpize，需要 autoconf；static 只用不到。
        tools = [tool("autoconf", min = "2.68")],
        configure = ["--with-gettext"],
        ini = "20-gettext.ini",
        desc = "GNU gettext 扩展；glibc 自带 libintl，不需要额外依赖",
    )


TARGET = target
