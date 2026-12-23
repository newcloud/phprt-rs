def target(ctx):
    self = ctx["self"]

    return component(
        modules = ["pdo_pgsql"],
        modes = ["static", "shared"],
        needs = ["libpq", component("pdo")],
        tools = [tool("autoconf", min = "2.68")],
        dep_configure = {"libpq": []},
        configure = ["--with-pdo-pgsql={dep:libpq}"],
        ini = "20-pdo_pgsql.ini",
        desc = "PDO PostgreSQL 驱动，依赖 libpq",
    )


TARGET = target
