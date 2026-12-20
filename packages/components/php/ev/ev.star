def target(ctx):
    self = ctx["self"]

    return component(
        modules = ["ev"],
        modes = ["shared"],
        tools = [tool("autoconf", min = "2.68")],
        configure = ["--enable-ev"],
        ignored = {
            "--enable-ev-debug": "调试用途：ev 调试日志与调试编译选项",
        },
        ini = "20-ev.ini",
        desc = "libev 事件循环扩展",
    )


TARGET = target
