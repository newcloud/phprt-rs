def target(ctx):
    self = ctx["self"]

    # 上游 ext/dba/config.m4：cdb / inifile / flatfile 随源码附带，开启 dba 时默认开；
    # 外部库 handler 默认关。六个 handler 都做成 feature，未选中的附带 handler 显式关掉。
    return component(
        modules = ["dba"],
        modes = ["static", "shared"],
        # shared 走 standalone / phpize，需要 autoconf；static 只用不到。
        tools = [tool("autoconf", min = "2.68")],
        features = {
            "cdb": feature(
                configure = ["--with-cdb"],
                disable = ["--without-cdb"],
                desc = "CDB 只读常量库（附带 libcdb）",
            ),
            "inifile": feature(
                configure = ["--enable-inifile"],
                disable = ["--disable-inifile"],
                desc = "INI 文件",
            ),
            "flatfile": feature(
                configure = ["--enable-flatfile"],
                disable = ["--disable-flatfile"],
                desc = "FlatFile 平面文件",
            ),
            "db4": feature(
                needs = ["berkeley-db"],
                configure = ["--with-db4={dep:berkeley-db}"],
                desc = "Berkeley DB（4.x / 5.x）",
            ),
            "qdbm": feature(
                needs = ["qdbm"],
                configure = ["--with-qdbm={dep:qdbm}"],
                desc = "QDBM",
            ),
            "lmdb": feature(
                needs = ["lmdb"],
                configure = ["--with-lmdb={dep:lmdb}"],
                desc = "LMDB",
            ),
        },
        ignored = {
            "--with-gdbm": "少用：GPL 许可证，且与 qdbm 不能同时开启",
            "--with-ndbm": "少用：旧 Unix ndbm 接口，Linux 上一般由 gdbm 兼容层提供",
            "--with-dbm": "少用：旧 Unix dbm 接口，Linux 上一般由 gdbm 兼容层提供",
            "--with-db3": "少用：Berkeley DB 3.x 已过时，db4 handler 覆盖 4.x / 5.x",
            "--with-db2": "少用：Berkeley DB 2.x 已过时",
            "--with-db1": "少用：Berkeley DB 1.x 已过时",
            "--with-tcadb": "少用：Tokyo Cabinet 已停止维护",
        },
        configure = ["--enable-dba"],
        ini = "20-dba.ini",
        desc = "DBA 键值数据库抽象层；cdb / inifile / flatfile / db4 / qdbm / lmdb handler 可选",
    )


TARGET = target
