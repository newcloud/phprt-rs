def target(ctx):
    self = ctx["self"]

    return component(
        modules = ["mbstring"],
        modes = ["static", "shared"],
        # shared 走 standalone / phpize，需要 autoconf；static 只用不到。
        tools = [tool("autoconf", min = "2.68")],
        needs = ["oniguruma"],
        configure = ["--enable-mbstring", "--enable-mbregex"],
        ini = "20-mbstring.ini",
        desc = "多字节字符串扩展，mbregex 用树内 oniguruma",
    )


TARGET = target
