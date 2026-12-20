def target(ctx):
    self = ctx["self"]

    return component(
        modules = ["deepclone"],
        modes = ["static", "shared"],
        tools = [tool("autoconf", min = "2.68")],
        configure = ["--enable-deepclone"],
        ini = "20-deepclone.ini",
        desc = "Symfony DeepClone 的纯数组导出扩展",
    )


TARGET = target
