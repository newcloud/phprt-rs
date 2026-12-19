def target(ctx):
    self = ctx["self"]

    return component(
        modules = ["xdebug"],
        modes = ["shared"],
        needs = ["zlib"],
        tools = [tool("autoconf", min = "2.68")],
        ignored = {
            "--enable-xdebug": "phpize 默认编译该扩展，不需要显式开关",
            "--enable-xdebug-dev": "调试用途：开发者构建开关",
            "--with-xdebug-compression": "缺依赖（未排期）：zlib",
        },
        ini = "30-xdebug.ini",
        ini_lines = ["zend_extension=xdebug.so"],
        desc = "Xdebug 扩展，契约只支持动态编译",
    )


TARGET = target
