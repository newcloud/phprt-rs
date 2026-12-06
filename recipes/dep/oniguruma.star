def target(ctx):
    self = ctx["self"]

    return dep(
        name = "oniguruma",
        version = self["version"],
        url = self["url"],
        sha256 = self["sha256"],
        needs = [],
        build = autoconf(
            configure = [
                "--prefix={prefix}",
                "--disable-static",
            ],
        ),
        artifacts = ["lib/libonig.so"],
        desc = "oniguruma 正则库，供 PHP mbstring 的 mbregex 使用",
    )


TARGET = target
