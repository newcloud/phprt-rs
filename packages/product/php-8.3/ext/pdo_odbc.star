def target(ctx):
    self = ctx["self"]

    # 8.3 及以前的 ext/pdo_odbc/config.m4 不走 pkg-config：unixODBC 必须给第二个
    # 字段 DIR，configure 在 DIR/include 和 DIR/$PHP_LIBDIR 下找头文件和 -lodbc。
    return component(
        modules = ["pdo_odbc"],
        modes = ["static", "shared"],
        needs = ["unixodbc", component("pdo")],
        # shared 走 standalone / phpize，需要 autoconf；static 只用不到。
        tools = [tool("autoconf", min = "2.68")],
        dep_configure = {"unixodbc": []},
        configure = ["--with-pdo-odbc=unixODBC,{dep:unixodbc}"],
        ini = "20-pdo_odbc.ini",
        desc = "PDO ODBC 驱动，依赖 unixODBC 驱动管理器",
    )


TARGET = target
