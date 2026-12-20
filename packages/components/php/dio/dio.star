def target(ctx):
    self = ctx["self"]

    # 0.3 线源码在 src/，PHP 静态构建的 internal_functions 需要根目录 php_dio.h。
    prepare = [
        "test -f php_dio.h || test ! -f php7/php_dio.h || cp php7/php_dio.h php_dio.h",
        "test -f php_dio.h || test ! -f src/php_dio.h || cp src/php_dio.h php_dio.h",
    ]

    return component(
        modules = ["dio"],
        modes = ["static", "shared"],
        tools = [tool("autoconf", min = "2.68")],
        prepare = prepare,
        configure = ["--enable-dio"],
        ini = "20-dio.ini",
        desc = "POSIX 直接 I/O 扩展",
    )


TARGET = target
