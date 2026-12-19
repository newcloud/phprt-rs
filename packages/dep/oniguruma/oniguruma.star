def target(ctx):
    self = ctx["self"]

    return dep(
        needs = [],
        build = autoconf(
            configure = [
                "--prefix={prefix}",
            ],
            shared = {
                "on": [],
                "off": ["--disable-shared"],
                "artifacts": ["lib/libonig.so"],
            },
            static = {
                "on": [],
                "off": ["--disable-static"],
                "artifacts": ["lib/libonig.a"],
            },
        ),
        desc = "oniguruma 正则库，供 PHP mbstring 的 mbregex 使用",
    )


TARGET = target
