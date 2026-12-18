def target(ctx):
    builtin = ctx["is_bundled"]
    self = ctx["self"]

    ignored = {}
    # 7.4 ~ 8.3 有 --with-zlib-dir，8.4 起上游已删除；它只在链接 libmysqlclient
    # 时用来指定 libz 路径，我们固定 mysqlnd，不暴露。
    if ctx["product_series"] in ("7.4", "8.0", "8.1", "8.2", "8.3"):
        ignored["--with-zlib-dir"] = "少用：mysqlnd 压缩走 PHP 的 zlib，不单独指定库路径"

    return component(
        product = "php",
        name = "pdo_mysql",
        modules = ["pdo_mysql"],
        modes = ["static", "shared"],
        # shared 走 standalone / phpize，需要 autoconf；static 只用不到。
        tools = [tool("autoconf", min = "2.68")],
        ignored = ignored,
        configure = ["--with-pdo-mysql=mysqlnd"],
        version = ctx["product_version"] if builtin else self["version"],
        url = "" if builtin else self["url"],
        sha256 = "" if builtin else self["sha256"],
        ini = "20-pdo_mysql.ini",
        desc = "PDO MySQL 驱动，mysqlnd 由 PHP 隐式编入",
    )


TARGET = target
