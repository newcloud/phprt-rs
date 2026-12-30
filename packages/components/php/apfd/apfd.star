def target(ctx):
    return component(
        modules = ["apfd"],
        modes = ["static", "shared"],
        tools = [tool("autoconf", min = "2.68")],
        configure = ["--enable-apfd"],
        ini = "20-apfd.ini",
        desc = "非 POST 请求的表单解析扩展（在 RINIT 调用已注册的 SAPI POST 处理器）",
    )


TARGET = target
