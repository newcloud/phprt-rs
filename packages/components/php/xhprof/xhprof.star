def target(ctx):
    self = ctx["self"]

    # PECL xhprof 的 config.m4 和源码在 extension/ 子目录；standalone phpize
    # 要求在源码根目录，先把 extension/ 内容复制到根目录（幂等）。
    prepare = ["test -f config.m4 || cp -R extension/. ."]

    return component(
        modules = ["xhprof"],
        modes = ["shared"],
        tools = [tool("autoconf", min = "2.68")],
        prepare = prepare,
        configure = ["--enable-xhprof"],
        ini = "20-xhprof.ini",
        desc = "XHProf 分层性能分析扩展",
    )


TARGET = target
