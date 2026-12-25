def target(ctx):
    return component(
        modules = ["uv"],
        modes = ["static", "shared"],
        # uv 依赖 PHP sockets 扩展（PHP_ADD_EXTENSION_DEP(uv, sockets, ...)），
        # 还需要树内 libuv 库。
        needs = ["libuv", component("sockets")],
        tools = [tool("autoconf", min = "2.68")],
        # 路径模式直接使用树内前缀；libuv-static.pc 不叫 libuv.pc，不能走 pkg-config。
        configure = ["--with-uv={dep:libuv}"],
        # libuv.a 依赖 pthread / dl / rt / m；放在 LIBS 末尾供静态折叠链接。
        env = {"LIBS": "-lpthread -ldl -lrt -lm"},
        ignored = {
            "--enable-debug": "调试用途：不用于发布构建",
            "--enable-uv-debug": "调试用途：打开 uv 调试日志与 -O0 -g",
            "--enable-dtrace": "调试用途：DTrace 追踪，仅 macOS 支持",
        },
        ini = "21-uv.ini",
        desc = "libuv 事件循环扩展，依赖树内 libuv 与 sockets 扩展",
    )


TARGET = target
