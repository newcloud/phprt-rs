def target(ctx):
    self = ctx["self"]

    return component(
        modules = ["msgpack"],
        modes = ["static", "shared"],
        tools = [tool("autoconf", min = "2.68")],
        # 源码自带 bundled msgpack-c，不需要外部库。
        configure = ["--with-msgpack"],
        ini = "20-msgpack.ini",
        desc = "MessagePack 序列化扩展（自带 msgpack-c）",
    )


TARGET = target
