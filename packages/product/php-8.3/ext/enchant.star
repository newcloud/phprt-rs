def target(ctx):
    self = ctx["self"]

    # 上游 ext/enchant/config.m4 只有 --with-enchant 一个开关：
    # 7.4 查 pkg-config 模块 enchant；8.0 起优先查 enchant-2，再退回 enchant >= 1.4.2。
    # libenchant 依赖同时装 enchant-2.pc 和 7.4 用的 enchant.pc 别名。
    return component(
        modules = ["enchant"],
        modes = ["static", "shared"],
        needs = ["libenchant"],
        # shared 走 standalone / phpize，需要 autoconf；static 只用不到。
        tools = [tool("autoconf", min = "2.68")],
        configure = ["--with-enchant"],
        ini = "20-enchant.ini",
        desc = "Enchant 拼写检查扩展，依赖 libenchant 与 Hunspell provider",
    )


TARGET = target
