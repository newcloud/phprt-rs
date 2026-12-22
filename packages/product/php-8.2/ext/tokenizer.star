def target(ctx):
    self = ctx["self"]

    return component(
        modules = ["tokenizer"],
        modes = ["static", "shared"],
        tools = [tool("autoconf", min = "2.68")],
        configure = ["--enable-tokenizer"],
        ini = "20-tokenizer.ini",
        desc = "PHP 词法分析扩展（tokenizer）",
    )


TARGET = target
