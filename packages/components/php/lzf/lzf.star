def target(ctx):
    return component(
        modules = ["lzf"],
        modes = ["static", "shared"],
        tools = [tool("autoconf", min = "2.68")],
        configure = ["--enable-lzf"],
        ignored = {
            "--enable-lzf-better-compression": "压缩率优先的编译开关：默认关闭，使用速度优先的随包 liblzf",
            "--with-liblzf": "使用系统 liblzf：默认关闭，使用随包 lib/ 里的 liblzf",
        },
        ini = "20-lzf.ini",
        desc = "LZF 快速压缩扩展（随包 liblzf）",
    )


TARGET = target
