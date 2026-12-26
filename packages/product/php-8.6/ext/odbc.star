def target(ctx):
    self = ctx["self"]

    # 上游 ext/odbc/config.m4 只使用 --with-unixODBC（pkg-config 模块 odbc）；
    # 其余 flavour 是别的驱动管理器或专有数据库客户端，不引入对应库。
    # phpize 独立构建给这些没有显式默认值的 PHP_ARG_WITH 强设 shared/yes（PHP_ALWAYS_SHARED），
    # 只传 --without-* 也会被改回 yes。给非 unixODBC flavour 补上第 4/5 参数 no，
    # 让它们默认关闭；unixODBC 保持原样，--with-unixODBC 才能选中 unixODBC。
    prepare = [
        "grep -q 'phprt: odbc unixodbc only' config.m4 || perl -0pi -e 's~\\Q    [Include IBM DB2 support [/home/db2inst1/sqllib]])])\\E~    [Include IBM DB2 support [/home/db2inst1/sqllib]])], [no], [no])~; s~\\Q    CUSTOM_ODBC_LIBS=\"-ldblib -lodbc\"])])\\E~    CUSTOM_ODBC_LIBS=\"-ldblib -lodbc\"])], [no], [no])~; s~\\Q    [Include iODBC support])])\\E~    [Include iODBC support])], [no], [no])~; s~\\A~dnl phprt: odbc unixodbc only\\n~' config.m4",
    ]

    return component(
        modules = ["odbc"],
        modes = ["static", "shared"],
        needs = ["unixodbc"],
        # shared 走 standalone / phpize，需要 autoconf；static 只用不到。
        tools = [tool("autoconf", min = "2.68")],
        prepare = prepare,
        # upstream config.m4 的这些 PHP_ARG_WITH 没有显式默认值，phpize 独立构建
        # 会把它们当成开启项（8.5 的 configure 会默认 PHP_IBM_DB2=yes）。
        # 显式 --without-* 关掉其它 flavour，否则第一个 IBM DB2 会阻止选 unixODBC。
        configure = [
            "--with-unixODBC",
            "--without-ibm-db2",
            "--without-custom-odbc",
            "--without-iodbc",
        ],
        ignored = {
            "--with-ibm-db2": "少用：需要 IBM DB2 客户端库和头文件，未引入",
            "--with-custom-odbc": "少用：自定义 ODBC 客户端，需要额外 CUSTOM_ODBC_LIBS 与头文件",
            "--with-iodbc": "少用：iODBC 是另一套驱动管理器，本产品统一用 unixODBC",
        },
        ini = "20-odbc.ini",
        desc = "ODBC 扩展，依赖 unixODBC 驱动管理器",
    )


TARGET = target
