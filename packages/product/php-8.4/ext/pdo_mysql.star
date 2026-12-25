def target(ctx):
    self = ctx["self"]

    # 上游没有 --with-zlib-dir；固定 mysqlnd（由 zlib 依赖槽提供）。

    return component(
        modules = ["pdo_mysql"],
        modes = ["static", "shared"],
        # mysqlnd 压缩协议默认开启，上游 configure 独立探测 zlib。
        needs = ["zlib", component("pdo")],
        # shared 走 standalone / phpize，需要 autoconf；static 只用不到。
        tools = [tool("autoconf", min = "2.68")],
        configure = ["--with-pdo-mysql=mysqlnd"],
        ini = "20-pdo_mysql.ini",
        desc = "PDO MySQL 驱动，mysqlnd 由 PHP 隐式编入",
    )


TARGET = target
