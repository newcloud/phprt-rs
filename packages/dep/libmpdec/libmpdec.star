def target(ctx):
    return dep(
        needs = [],
        # 只要 C 库 libmpdec；libmpdec++、文档不编。shared / static 用上游的
        # --enable-shared / --enable-static 控制，pkg-config 文件给下游备用。
        build = autoconf(
            configure = [
                "--prefix={prefix}",
                "--disable-cxx",
                "--disable-doc",
                "--enable-pc",
            ],
            shared = {
                "on": ["--enable-shared", "--disable-static"],
                "artifacts": ["lib/libmpdec.so"],
            },
            static = {
                "on": ["--enable-static", "--disable-shared"],
                "artifacts": ["lib/libmpdec.a"],
            },
        ),
        artifacts = ["include/mpdecimal.h", "lib/pkgconfig/libmpdec.pc"],
        desc = "libmpdec 十进制浮点运算库，供 PHP decimal 扩展链接",
    )


TARGET = target
