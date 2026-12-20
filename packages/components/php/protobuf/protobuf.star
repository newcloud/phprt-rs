def target(ctx):
    self = ctx["self"]

    return component(
        modules = ["protobuf"],
        modes = ["static", "shared"],
        tools = [tool("autoconf", min = "2.68")],
        # 纯 C 实现，自带精简版 upb，不依赖外部 libprotobuf。
        configure = ["--enable-protobuf"],
        ini = "23-protobuf.ini",
        desc = "Protocol Buffers 扩展（自带 upb）",
    )


TARGET = target
