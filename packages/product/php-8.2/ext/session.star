def target(ctx):
    self = ctx["self"]

    return component(
        modules = ["session"],
        modes = ["static", "shared"],
        tools = [tool("autoconf", min = "2.68")],
        ignored = {
            "--with-mm": "少用：需要 mm 库且不支持 ZTS",
        },
        configure = ["--enable-session"],
        ini = "20-session.ini",
        desc = "PHP session 扩展",
    )


TARGET = target
