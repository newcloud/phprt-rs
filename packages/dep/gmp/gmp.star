def target(ctx):
    self = ctx["self"]

    return dep(
        needs = [],
        # GMP 的 configure 支持 --with-pic；静态库也带 PIC，便于被 PHP 的
        # embed/shared 产物链接。
        build = autoconf(
            configure = [
                "--prefix={prefix}",
                "--with-pic",
                # GMP 6.3.0 的 configure 兼容性测试里用了旧式 K&R 声明；GCC 15
                # 默认 gnu23 会把 void g() 当成零参数函数，退回 gnu17。
                "CFLAGS=-O2 -std=gnu17",
            ],
            shared = {
                "on": ["--enable-shared"],
                "off": ["--disable-shared"],
                "artifacts": ["lib/libgmp.so"],
            },
            static = {
                "on": ["--enable-static"],
                "off": ["--disable-static"],
                "artifacts": ["lib/libgmp.a"],
            },
        ),
        desc = "GNU MP 大数运算库，供 PHP gmp 扩展链接",
    )


TARGET = target
