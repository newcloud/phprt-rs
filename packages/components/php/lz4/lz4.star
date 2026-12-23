def target(ctx):
    self = ctx["self"]

    return component(
        modules = ["lz4"],
        modes = ["static", "shared"],
        needs = ["liblz4"],
        tools = [tool("autoconf", min = "2.68")],
        # 源码包自带 lz4 拷贝；显式指定树内 liblz4，不编内置拷贝。
        configure = ["--enable-lz4", "--with-lz4-includedir={dep:liblz4}"],
        ignored = {
            "--enable-apcu": "可选集成：接入 APCu 序列化器，不要求 APCu 组件",
            "--enable-coverage": "调试用途：代码覆盖率",
        },
        ini = "20-lz4.ini",
        desc = "LZ4 压缩扩展，依赖树内 liblz4 库",
    )


TARGET = target
