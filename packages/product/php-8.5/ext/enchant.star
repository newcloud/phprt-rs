def target(ctx):
    self = ctx["self"]

    # 上游 ext/enchant/config.m4 只有 --with-enchant 一个开关：
    # 7.4 查 pkg-config 模块 enchant；8.0 起优先查 enchant-2，再退回 enchant >= 1.4.2。
    # libenchant 依赖同时装 enchant-2.pc 和 7.4 用的 enchant.pc 别名。
    return component(
        modules = ["enchant"],
        # 只支持 shared，不支持 static（phprt 的取舍，上游 config.m4 本身允许静态编入）：
        # - libenchant 2.8.21 的 lib/pwl.vala 第 43、47 行定义了全局函数 lock_file / unlock_file
        #   （生成的 pwl.c 里是 VALA_EXTERN，没有加前缀）；php-8.5.14 的
        #   ext/opcache/zend_shared_alloc.c 第 67 行有全局变量 `int lock_file`，两者重名。
        # - 本系列 opcache 是 static（ext/opcache.star），编进 bin/php；enchant static 时
        #   libenchant-2.a 也链进 bin/php，链接报 multiple definition of `lock_file'
        #   （2026-12-29 php 8.5 实测，tests/ci/history/20261229-php-external-pcre/）。
        # - shared 时 libenchant 的符号在 enchant.so 里，不和 bin/php 同一次链接，链接不冲突。
        # - 以前的原因（GLib 的外部 pcre2 和 PHP 内置 pcre2 重复）已不存在：PHP 改用外部 pcre2。
        # - 要支持 static 得给 libenchant 打补丁改掉这两个符号名，没有做。
        modes = ["shared"],
        needs = ["libenchant"],
        # shared 走 standalone / phpize，需要 autoconf。
        tools = [tool("autoconf", min = "2.68")],
        configure = ["--with-enchant"],
        ini = "20-enchant.ini",
        desc = "Enchant 拼写检查扩展，依赖 libenchant 与 Hunspell provider",
    )


TARGET = target
