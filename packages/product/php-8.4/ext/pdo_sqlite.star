def target(ctx):
    self = ctx["self"]

    return component(
        modules = ["pdo_sqlite"],
        modes = ["static", "shared"],
        # shared 走 standalone / phpize，需要 autoconf；static 只用不到。
        tools = [tool("autoconf", min = "2.68")],
        needs = ["sqlite", component("pdo")],
        dep_configure = {"sqlite": []},
        configure = ["--with-pdo-sqlite={dep:sqlite}"],
        ini = "20-pdo_sqlite.ini",
        desc = "PDO SQLite 驱动，和 sqlite3 共用同一份 SQLite",
    )


TARGET = target
