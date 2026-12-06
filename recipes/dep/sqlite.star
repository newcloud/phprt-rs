def target(ctx):
    self = ctx["self"]

    return dep(
        name = "sqlite",
        version = self["version"],
        url = self["url"],
        sha256 = self["sha256"],
        needs = [],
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
            both = True,
        ),
        artifacts = [],
        desc = "SQLite 库，供 PHP sqlite3 / pdo_sqlite 扩展链接",
    )


TARGET = target
