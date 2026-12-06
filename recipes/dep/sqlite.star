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
                "--disable-static",
            ],
        ),
        artifacts = ["lib/libsqlite3.so"],
        desc = "SQLite 库，供 PHP sqlite3 / pdo_sqlite 扩展链接",
    )


TARGET = target
