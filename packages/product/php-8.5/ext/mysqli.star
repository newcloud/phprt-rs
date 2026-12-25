def target(ctx):
    self = ctx["self"]

    return component(
        modules = ["mysqli"],
        modes = ["static", "shared"],
        # shared 走 standalone / phpize，需要 autoconf；static 只用不到。
        tools = [tool("autoconf", min = "2.68")],
        # mysqlnd 压缩协议默认开启，上游 configure 独立探测 zlib。
        needs = ["zlib"],
        configure = ["--with-mysqli=mysqlnd"],
        ignored = {
            # mysqlnd 模式下 socket 路径用编译期默认值，不需要指定。
            "--with-mysql-sock": "少用：mysqlnd 用编译期默认 socket 路径",
        },
        ini = "20-mysqli.ini",
        desc = "MySQLi 扩展，mysqlnd 由 PHP 隐式编入",
    )


TARGET = target
