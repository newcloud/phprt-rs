def target(ctx):
    self = ctx["self"]

    # 上游 ext/odbc/config.m4 只使用 --with-unixODBC（pkg-config 模块 odbc）；
    # 其余 flavour 是别的驱动管理器或专有数据库客户端，不引入对应库。
    # phpize 独立构建给这些没有显式默认值的 PHP_ARG_WITH 强设 shared/yes（PHP_ALWAYS_SHARED），
    # 只传 --without-* 也会被改回 yes。给非 unixODBC flavour 补上第 4/5 参数 no，
    # 让它们默认关闭；unixODBC 保持原样，--with-unixODBC 才能选中 unixODBC。
    prepare = [
        "grep -q 'phprt: odbc unixodbc only' config.m4 || perl -0pi -e 's~\\Q    [Include IBM DB2 support [/home/db2inst1/sqllib]])])\\E~    [Include IBM DB2 support [/home/db2inst1/sqllib]])], [no], [no])~; s~\\Q    CUSTOM_ODBC_LIBS=\"-ldblib -lodbc\"])])\\E~    CUSTOM_ODBC_LIBS=\"-ldblib -lodbc\"])], [no], [no])~; s~\\Q    [Include iODBC support])])\\E~    [Include iODBC support])], [no], [no])~; s~\\Q    [Include Adabas D support [/usr/local]])])\\E~    [Include Adabas D support [/usr/local]])], [no], [no])~; s~\\Q    [Include SAP DB support [/usr/local]])])\\E~    [Include SAP DB support [/usr/local]])], [no], [no])~; s~\\Q    [Include Solid support [/usr/local/solid]])])\\E~    [Include Solid support [/usr/local/solid]])], [no], [no])~; s~\\Q    required)])])\\E~    required)])], [no], [no])~; s~\\Q    8.60 required)])])\\E~    8.60 required)])], [no], [no])~; s~\\Q    [Include Easysoft OOB support [/usr/local/easysoft/oob/client]])])\\E~    [Include Easysoft OOB support [/usr/local/easysoft/oob/client]])], [no], [no])~; s~\\Q    [Include DBMaker support])])\\E~    [Include DBMaker support])], [no], [no])~; s~\\A~dnl phprt: odbc unixodbc only\\n~' config.m4",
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
            "--without-adabas",
            "--without-sapdb",
            "--without-solid",
            "--without-ibm-db2",
            "--without-empress",
            "--without-empress-bcs",
            "--without-custom-odbc",
            "--without-iodbc",
            "--without-esoob",
            "--without-dbmaker",
        ],
        ignored = {
            "--with-odbcver": "少用：老 ODBC 版本兼容开关，unixODBC 默认 ODBC 3",
            "--with-adabas": "少用：Adabas D 客户端库已停止维护",
            "--with-sapdb": "少用：SAP DB 已由 MaxDB 取代，需要外部客户端库",
            "--with-solid": "少用：Solid 客户端库已停止分发",
            "--with-ibm-db2": "少用：需要 IBM DB2 客户端库和头文件，未引入",
            "--with-empress": "少用：Empress 嵌入式数据库客户端库",
            "--with-empress-bcs": "少用：Empress BCS 嵌入式数据库客户端库",
            "--with-custom-odbc": "少用：自定义 ODBC 客户端，需要额外 CUSTOM_ODBC_LIBS 与头文件",
            "--with-iodbc": "少用：iODBC 是另一套驱动管理器，本产品统一用 unixODBC",
            "--with-esoob": "少用：Easysoft ODBC 客户端库",
            "--with-dbmaker": "少用：DBMaker 客户端库",
        },
        ini = "20-odbc.ini",
        desc = "ODBC 扩展，依赖 unixODBC 驱动管理器",
    )


TARGET = target
