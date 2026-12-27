def target(ctx):
    self = ctx["self"]

    # 上游 ext/enchant/config.m4 只有 --with-enchant 一个开关：
    # 7.4 查 pkg-config 模块 enchant；8.0 起优先查 enchant-2，再退回 enchant >= 1.4.2。
    # libenchant 依赖同时装 enchant-2.pc 和 7.4 用的 enchant.pc 别名。
    return component(
        modules = ["enchant"],
        # 只支持 shared。--static 时 libenchant 依赖的 GLib 要求外部 libpcre2-8，
        # 和 PHP 内置 pcre2（ext/pcre/pcre2lib）同时链进 bin/php，符号重复定义；
        # 改用 --with-external-pcre 会让所有 PHP 的 pcre 换来源，不为这个扩展做。
        # 取舍见 docs/plan/COMPONENT-LIMITS.md。
        modes = ["shared"],
        needs = ["libenchant"],
        # shared 走 standalone / phpize，需要 autoconf。
        tools = [tool("autoconf", min = "2.68")],
        configure = ["--with-enchant"],
        ini = "20-enchant.ini",
        desc = "Enchant 拼写检查扩展，依赖 libenchant 与 Hunspell provider",
    )


TARGET = target
