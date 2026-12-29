def target(ctx):
    return dep(
        build = autoconf(
            configure = [
                "--prefix={prefix}",
                "--enable-pcre2-8",
                "--disable-pcre2-16",
                "--disable-pcre2-32",
                # JIT 默认关（pcre2 10.49 configure.ac 第 231～235 行）；PHP 用外部 pcre2 时
                # 按库是否带 JIT 决定 HAVE_PCRE_JIT_SUPPORT（php-8.5.14 ext/pcre/config0.m4 第 28～55 行），
                # 内置版默认带（同文件第 112～113 行）。
                "--enable-jit",
            ],
            shared = {
                "on": [],
                "off": ["--disable-shared"],
                "artifacts": ["lib/libpcre2-8.so"],
            },
            static = {
                "on": [],
                "off": ["--disable-static"],
                "artifacts": ["lib/libpcre2-8.a"],
            },
        ),
        desc = "PCRE2 正则库，供 nginx 的 location 正则和 PHP 的 ext/pcre 使用",
    )


TARGET = target
