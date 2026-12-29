def target(ctx):
    return component(
        modules = ["timezonedb"],
        modes = ["static", "shared"],
        tools = [tool("autoconf", min = "2.68")],
        configure = ["--enable-timezonedb"],
        ini = "20-timezonedb.ini",
        desc = "时区数据库替换扩展（随包 tzdata 数据，MINIT 注册到 date 扩展）",
    )


TARGET = target
