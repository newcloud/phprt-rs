def target(ctx):
    self = ctx["self"]

    return component(
        modules = ["pgsql"],
        modes = ["static", "shared"],
        needs = ["libpq"],
        tools = [tool("autoconf", min = "2.68")],
        dep_configure = {"libpq": []},
        configure = ["--with-pgsql={dep:libpq}"],
        ini = "20-pgsql.ini",
        desc = "PHP pgsql 扩展，依赖 libpq",
    )


TARGET = target
