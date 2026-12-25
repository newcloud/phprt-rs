def target(ctx):
    self = ctx["self"]

    # 上游 --with-zlib-dir 只在链接 libmysqlclient 时指定 libz 路径；
    # 固定 mysqlnd（由 zlib 依赖槽提供），不暴露。
    ignored = {
        "--with-zlib-dir": "少用：mysqlnd 压缩固定使用 zlib 依赖槽，不单独指定库路径",
    }

    return component(
        modules = ["pdo_mysql"],
        modes = ["static", "shared"],
        # mysqlnd 压缩协议默认开启，上游 configure 独立探测 zlib。
        needs = ["zlib", component("pdo")],
        # shared 走 standalone / phpize，需要 autoconf；static 只用不到。
        tools = [tool("autoconf", min = "2.68")],
        ignored = ignored,
        configure = ["--with-pdo-mysql=mysqlnd"],
        ini = "20-pdo_mysql.ini",
        desc = "PDO MySQL 驱动，mysqlnd 由 PHP 隐式编入",
    )


TARGET = target
