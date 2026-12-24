def target(ctx):
    # 1.15.0 的 PECL 归档把扩展源码放在 ext/ 下（config.m4、maxminddb.c、
    # php_maxminddb.h、tests/）；phpize（shared）和 static fold 都要求 config.m4
    # 在源码根，prepare 把 ext/ 展平到根并删掉 ext/。
    return component(
        modules = ["maxminddb"],
        modes = ["static", "shared"],
        needs = ["libmaxminddb"],
        tools = [tool("autoconf", min = "2.68")],
        prepare = [
            "if [ ! -f config.m4 ] && [ -f ext/config.m4 ]; then cp -a ext/. . && rm -rf ext; fi",
        ],
        configure = ["--with-maxminddb"],
        # PECL 包不含 ext/libmaxminddb 子模块，bundled 模式无法用；统一链接树内
        # libmaxminddb 依赖（configure 通过 PKG_CONFIG_PATH 找到并链接）。
        ignored = {
            "--with-maxminddb-bundled": "PECL 包不含 libmaxminddb 子模块；统一用树内 libmaxminddb 依赖",
            "--enable-maxminddb-debug": "调试用途：打开 -Werror 调试构建",
        },
        ini = "20-maxminddb.ini",
        desc = "MaxMind DB Reader 扩展，链接树内 libmaxminddb",
    )


TARGET = target
