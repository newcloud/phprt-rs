def target(ctx):
    self = ctx["self"]

    return component(
        modules = ["gmp"],
        modes = ["static", "shared"],
        needs = ["gmp"],
        tools = [tool("autoconf", min = "2.68")],
        dep_configure = {"gmp": []},
        configure = ["--with-gmp={dep:gmp}"],
        ini = "20-gmp.ini",
        desc = "PHP gmp 扩展，依赖 GNU MP",
    )


TARGET = target
