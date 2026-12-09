def target(ctx):
    self = ctx["self"]

    # LuaJIT 的 Makefile 不适合并行构建，这里显式 -j1。
    # 它不读环境里的 CFLAGS，static 形态的目标文件默认不带 -fPIC；把
    # TARGET_CFLAGS 显式传给 make，.a 才能链进 nginx 的动态模块（.so）。
    return dep(
        name = "luajit",
        version = self["version"],
        url = self["url"],
        sha256 = self["sha256"],
        build = script(
            # LuaJIT 把 PREFIX 编译进 LUA_ROOT，但 Makefile 不把编译参数当依赖：
            # 共享的源码目录里留着上次的 .o 时，`make install` 会直接复用旧的
            # libluajit.a，换 prefix / 链接器后产物仍指向旧目录。所以参数变化时
            # 必须先 make clean。
            make = ["make -j1 PREFIX={prefix} TARGET_CFLAGS=-fPIC install"],
            clean = ["make clean"],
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
