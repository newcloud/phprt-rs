def target(ctx):
    self = ctx["self"]

    return component(
        modules = ["sodium"],
        modes = ["static", "shared"],
        # shared 走 standalone / phpize，需要 autoconf；static 只用不到。
        tools = [tool("autoconf", min = "2.68")],
        needs = ["libsodium"],
        configure = ["--with-sodium={dep:libsodium}"],
        ini = "20-sodium.ini",
        desc = "libsodium 密码学扩展",
    )


TARGET = target
