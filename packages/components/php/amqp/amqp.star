def target(ctx):
    self = ctx["self"]

    return component(
        modules = ["amqp"],
        modes = ["static", "shared"],
        needs = ["rabbitmq-c"],
        tools = [tool("autoconf", min = "2.68")],
        configure = [
            "--with-amqp",
            "--with-librabbitmq-dir={dep:rabbitmq-c}",
        ],
        ini = "20-amqp.ini",
        desc = "AMQP 客户端扩展，依赖 rabbitmq-c",
    )


TARGET = target
