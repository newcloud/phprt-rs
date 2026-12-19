def target(ctx):
    self = ctx["self"]

    return component(
        modules = ["bz2"],
        modes = ["static", "shared"],
        needs = ["bzip2"],
        tools = [tool("autoconf", min = "2.68")],
        dep_configure = {"bzip2": []},
        configure = ["--with-bz2={dep:bzip2}"],
        ini = "20-bz2.ini",
        desc = "BZip2 压缩扩展，依赖 libbz2",
    )


TARGET = target
