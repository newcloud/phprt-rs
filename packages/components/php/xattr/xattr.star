PLATFORM = 'cfg(target_os = "linux")'

def target(ctx):
    self = ctx["self"]

    return component(
        modules = ["xattr"],
        modes = ["static", "shared"],
        tools = [tool("autoconf", min = "2.68")],
        configure = ["--with-xattr"],
        ini = "20-xattr.ini",
        desc = "扩展属性（xattr）读写扩展（仅 Linux）",
    )


TARGET = target
