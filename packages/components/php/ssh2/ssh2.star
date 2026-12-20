def target(ctx):
    self = ctx["self"]

    return component(
        modules = ["ssh2"],
        modes = ["static", "shared"],
        needs = ["libssh2"],
        tools = [tool("autoconf", min = "2.68")],
        configure = ["--with-ssh2={dep:libssh2}"],
        ini = "20-ssh2.ini",
        desc = "SSH2 客户端扩展，依赖 libssh2",
    )


TARGET = target
