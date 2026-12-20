def target(ctx):
    self = ctx["self"]

    return component(
        modules = ["spx"],
        modes = ["shared"],
        needs = ["zlib"],
        tools = [tool("autoconf", min = "2.68")],
        configure = ["--enable-spx", "--with-zlib-dir={dep:zlib}"],
        ignored = {
            "--with-spx-assets-dir": "少用：Web UI 静态资源路径，使用上游默认目录",
        },
        ini = "20-spx.ini",
        desc = "SPX 性能分析扩展",
    )


TARGET = target
