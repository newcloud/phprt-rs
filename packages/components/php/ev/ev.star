def target(ctx):
    self = ctx["self"]

    # 1.1 线在 in-tree configure 里用 #include <php_version.h> 探测 PHP 7/8，
    # 此时 INCLUDES 还没有 PHP 源码 main/ 目录；补上 main/ 让静态折叠选对分支。
    prepare = [
        "sed -i 's|export CPPFLAGS=\"$CPPFLAGS $INCLUDES\"|export CPPFLAGS=\"$CPPFLAGS $INCLUDES -I$abs_srcdir/main\"|' config.m4",
        "test -f php_ev.h || test ! -f php7/php_ev.h || cp php7/php_ev.h php_ev.h",
        "test -f php_ev.h || cp php8/php_ev.h php_ev.h",
    ]

    return component(
        modules = ["ev"],
        modes = ["static", "shared"],
        tools = [tool("autoconf", min = "2.68")],
        prepare = prepare,
        configure = ["--enable-ev"],
        ignored = {
            "--enable-ev-debug": "调试用途：ev 调试日志与调试编译选项",
        },
        ini = "20-ev.ini",
        desc = "libev 事件循环扩展",
    )


TARGET = target
