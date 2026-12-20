def target(ctx):
    self = ctx["self"]

    return component(
        modules = ["yaml"],
        modes = ["static", "shared"],
        needs = ["libyaml"],
        tools = [tool("autoconf", min = "2.68")],
        configure = ["--with-yaml={dep:libyaml}"],
        ini = "26-yaml.ini",
        desc = "YAML 解析扩展，依赖 libyaml",
    )


TARGET = target
