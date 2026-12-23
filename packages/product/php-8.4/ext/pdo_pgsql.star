def target(ctx):
    self = ctx["self"]

    # 8.4 起上游把 pgsql_sql_parser 的生成器换成 re2c；源码包携带生成好的 .c，
    # 但 phpize 的 Makefile 没有设 RE2C，解压副本的时间戳略微软会让 make 尝试
    # 执行空的 RE2C 命令。prepare 把生成文件的时间戳刷新到 .re 之后。
    prepare = ["touch pgsql_sql_parser.c"]

    return component(
        modules = ["pdo_pgsql"],
        modes = ["static", "shared"],
        needs = ["libpq", component("pdo")],
        tools = [tool("autoconf", min = "2.68")],
        prepare = prepare,
        dep_configure = {"libpq": []},
        configure = ["--with-pdo-pgsql={dep:libpq}"],
        ini = "20-pdo_pgsql.ini",
        desc = "PDO PostgreSQL 驱动，依赖 libpq",
    )


TARGET = target
