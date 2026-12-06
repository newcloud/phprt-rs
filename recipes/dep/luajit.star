def target(ctx):
    self = ctx["self"]

    # LuaJIT 的 Makefile 不适合并行构建，这里显式 -j1。
    return dep(
        name = "luajit",
        version = self["version"],
        url = self["url"],
        sha256 = self["sha256"],
        build = script(
            make = ["make -j1 PREFIX={prefix} install"],
            clean = [],
            # BUILDMODE=mixed（默认）同时安装 .so 和 .a，没有只产一种的开关。
            shared = {
                "on": [],
                "off": [],
                "artifacts": ["lib/libluajit-5.1.so"],
            },
            static = {
                "on": [],
                "off": [],
                "artifacts": ["lib/libluajit-5.1.a"],
            },
        ),
        desc = "OpenResty LuaJIT2，供 lua-nginx-module 使用",
    )


TARGET = target
