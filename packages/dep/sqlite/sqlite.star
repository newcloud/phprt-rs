def target(ctx):
    self = ctx["self"]

    return dep(
        # autosetup/sqlite-config.tcl（3.55.0 第 683–692 行）只要找到 zlib.h 和 deflate
        # 就无条件链接 -lz（SQLITE_HAVE_ZLIB），没有关闭开关；不声明时会链到宿主 libz。
        needs = ["zlib"],
        features = {
            "column_metadata": feature(
                configure = ["--column-metadata"],
                disable = ["--disable-column-metadata"],
            ),
        },
        build = autoconf(
            configure = [
                "--prefix={prefix}",
            ],
            shared = {
                "on": [],
                "off": ["--disable-shared"],
                "artifacts": ["lib/libsqlite3.so"],
            },
            static = {
                "on": [],
                "off": ["--disable-static"],
                "artifacts": ["lib/libsqlite3.a"],
            },
        ),
        desc = "SQLite 库，供 PHP sqlite3 / pdo_sqlite 扩展链接",
    )


TARGET = target
