def target(ctx):
    self = ctx["self"]

    return component(
        modules = ["rdkafka"],
        modes = ["shared"],
        needs = ["librdkafka"],
        tools = [tool("autoconf", min = "2.68")],
        configure = ["--with-rdkafka={dep:librdkafka}"],
        ini = "20-rdkafka.ini",
        desc = "Kafka 客户端扩展，依赖 librdkafka",
    )


TARGET = target
