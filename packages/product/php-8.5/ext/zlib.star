def target(ctx):
    self = ctx["self"]

    # PHP 源码里的 ext/zlib 只有 config0.m4，phpize 只认 config.m4。
    # 这是 PHP recipe 的源码准备动作，通用构建执行器不再按文件名自动处理。
    prepare = ["test -f config.m4 || cp config0.m4 config.m4"]

    return component(
        modules = ["zlib"],
        modes = ["static", "shared"],
        needs = ["zlib"],
        # shared 走 standalone / phpize，需要 autoconf；static 只用不到。
        tools = [tool("autoconf", min = "2.68")],
        prepare = prepare,
        configure = ["--with-zlib={dep:zlib}"],
        source_path = "ext/zlib",
        ini = "20-zlib.ini",
        desc = "zlib 压缩扩展，供 phar/gzip 流使用",
    )


TARGET = target
