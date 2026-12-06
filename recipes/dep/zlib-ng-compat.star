# 段名是源码（zlib-ng 2.3.x）；包名写 zlib 兼容构建，因为产出的 ABI 是 zlib 的。
CATALOG = "zlib-ng"
PROVIDES = {
    "2.3": {"zlib": ["1.3"]},
}


def target(ctx):
    self = ctx["self"]

    return dep(
        name = "zlib-ng-compat",
        version = self["version"],
        url = self["url"],
        sha256 = self["sha256"],
        needs = [],
        features = {
            "native-instructions": feature(
                configure = ["-march=native"],
            ),
        },
        build = autoconf(
            configure = [
                "--zlib-compat",
                "--prefix={prefix}",
            ],
            # 默认同时编静态和共享库；--static 关掉共享库。
            shared = {
                "on": [],
                "off": ["--static"],
                "artifacts": ["lib/libz.so"],
            },
            static = {"on": [], "artifacts": ["lib/libz.a"]},
            both = True,
        ),
        artifacts = [],
        desc = "zlib-ng 的 zlib 兼容构建，供 libpng/freetype 使用",
    )


TARGET = target
