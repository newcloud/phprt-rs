PLATFORM = 'cfg(target_os = "linux")'

def target(ctx):
    self = ctx["self"]

    return component(
        modules = ["inotify"],
        modes = ["static", "shared"],
        tools = [tool("autoconf", min = "2.68")],
        configure = ["--enable-inotify"],
        ini = "20-inotify.ini",
        desc = "inotify 文件系统事件扩展（仅 Linux）",
    )


TARGET = target
