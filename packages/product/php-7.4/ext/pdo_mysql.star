def target(ctx):
    self = ctx["self"]

    # 上游 --with-zlib-dir 只在链接 libmysqlclient 时使用（config.m4 第 97～104 行）；
    # 固定 mysqlnd，用不到。mysqlnd 的 zlib 由 needs 提供，configure 用 pkg-config 自己找。
    ignored = {
        "--with-zlib-dir": "无作用：只用于 libmysqlclient，phprt 固定 mysqlnd",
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
