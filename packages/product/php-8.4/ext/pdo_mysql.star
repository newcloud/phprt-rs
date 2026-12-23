def target(ctx):
    self = ctx["self"]

    ignored = {}
    # 7.4 ~ 8.3 有 --with-zlib-dir，8.4 起上游已删除；它只在链接 libmysqlclient
    # 时用来指定 libz 路径，我们固定 mysqlnd，不暴露。
    if ctx["product_series"] in ("7.4", "8.0", "8.1", "8.2", "8.3"):
        ignored["--with-zlib-dir"] = "少用：mysqlnd 压缩走 PHP 的 zlib，不单独指定库路径"

    return component(
        modules = ["pdo_mysql"],
        modes = ["static", "shared"],
        needs = [component("pdo")],
        # shared 走 standalone / phpize，需要 autoconf；static 只用不到。
        tools = [tool("autoconf", min = "2.68")],
        ignored = ignored,
        configure = ["--with-pdo-mysql=mysqlnd"],
        ini = "20-pdo_mysql.ini",
        desc = "PDO MySQL 驱动，mysqlnd 由 PHP 隐式编入",
    )


TARGET = target
