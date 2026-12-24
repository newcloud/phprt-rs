def target(ctx):
    return component(
        modules = ["snappy"],
        modes = ["static", "shared"],
        needs = ["snappy"],
        tools = [tool("autoconf", min = "2.68")],
        # libsnappy 是 C++ 库，扩展只编 snappy.c；静态链接需要 libstdc++ 解符号。
        # PHP_ADD_LIBRARY_WITH_PATH 会把 -lsnappy 前置到 LIBS，所以把 -lstdc++ 放 LIBS 末尾。
        env = {"LIBS": "-lstdc++"},
        # 指定 include 目录进入外部库分支，不编随包的 snappy 子模块源码。
        configure = ["--enable-snappy", "--with-snappy-includedir={dep:snappy}"],
        ini = "20-snappy.ini",
        desc = "Snappy 压缩扩展，链接树内 snappy 库",
    )


TARGET = target
