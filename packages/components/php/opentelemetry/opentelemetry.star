def target(ctx):
    self = ctx["self"]

    return component(
        modules = ["opentelemetry"],
        modes = ["static", "shared"],
        tools = [tool("autoconf", min = "2.68")],
        configure = ["--enable-opentelemetry"],
        ignored = {
            "--with-opentelemetry": "注释掉的模板选项：上游实际只有 --enable-opentelemetry",
        },
        ini = "20-opentelemetry.ini",
        desc = "OpenTelemetry 自动插桩扩展（Zend Observer）",
    )


TARGET = target
