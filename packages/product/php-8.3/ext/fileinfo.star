def target(ctx):
    self = ctx["self"]

    return component(
        modules = ["fileinfo"],
        modes = ["static", "shared"],
        tools = [tool("autoconf", min = "2.68")],
        configure = ["--enable-fileinfo"],
        ini = "20-fileinfo.ini",
        desc = "文件类型探测扩展（内置 libmagic）",
    )


TARGET = target
