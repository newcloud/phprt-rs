def target(ctx):
    self = ctx["self"]

    return component(
        modules = ["exif"],
        modes = ["static", "shared"],
        tools = [tool("autoconf", min = "2.68")],
        configure = ["--enable-exif"],
        ini = "20-exif.ini",
        desc = "图片 EXIF 元数据扩展",
    )


TARGET = target
