def target(ctx):
    self = ctx["self"]

    # 静态 fold 时 configure 没有可执行的 php-config，使用 PHP configure 的版本号。
    prepare = [
        "sed -i 's|^  PHP_VERSION=.*|  if test -z \"$PHP_VERSION_ID\"; then PHP_VERSION=$($PHP_CONFIG --vernum); else PHP_VERSION=$PHP_VERSION_ID; fi|' config.m4",
    ]

    return component(
        modules = ["pcov"],
        modes = ["static", "shared"],
        tools = [tool("autoconf", min = "2.68")],
        prepare = prepare,
        configure = ["--enable-pcov"],
        ini = "20-pcov.ini",
        desc = "代码覆盖率驱动扩展",
    )


TARGET = target
