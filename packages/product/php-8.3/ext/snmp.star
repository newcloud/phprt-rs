def target(ctx):
    self = ctx["self"]

    return component(
        modules = ["snmp"],
        modes = ["static", "shared"],
        needs = ["net-snmp"],
        tools = [tool("autoconf", min = "2.68")],
        dep_configure = {"net-snmp": []},
        configure = ["--with-snmp={dep:net-snmp}"],
        ini = "20-snmp.ini",
        desc = "SNMP 扩展，依赖 Net-SNMP 客户端库",
    )


TARGET = target
