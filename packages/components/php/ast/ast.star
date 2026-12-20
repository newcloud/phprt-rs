def target(ctx):
    self = ctx["self"]

    return component(
        modules = ["ast"],
        modes = ["static", "shared"],
        tools = [tool("autoconf", min = "2.68")],
        configure = ["--enable-ast"],
        ini = "20-ast.ini",
        desc = "抽象语法树扩展，供 nikic/php-parser 等工具使用",
    )


TARGET = target
