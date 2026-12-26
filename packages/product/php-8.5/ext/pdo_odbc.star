def target(ctx):
    self = ctx["self"]

    # 8.4 起上游 ext/pdo_odbc/config.m4 的 --with-pdo-odbc=<flavour> 选 unixODBC 时
    # 改走 pkg-config 模块 odbc，不再使用 DIR 字段。
    return component(
        modules = ["pdo_odbc"],
        modes = ["static", "shared"],
        needs = ["unixodbc", component("pdo")],
        # shared 走 standalone / phpize，需要 autoconf；static 只用不到。
        tools = [tool("autoconf", min = "2.68")],
        configure = ["--with-pdo-odbc=unixODBC"],
        ini = "20-pdo_odbc.ini",
        desc = "PDO ODBC 驱动，依赖 unixODBC 驱动管理器",
    )


TARGET = target
