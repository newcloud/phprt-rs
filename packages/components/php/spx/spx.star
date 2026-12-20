def target(ctx):
    self = ctx["self"]

    # 静态 fold 需要导出 phpext_spx_ptr 宏和根目录头文件；同时去掉上游过严的
    # -Werror/gnu90 编译参数，Makefile.frag 的 assets 路径改成 $(srcdir) 以便
    # 在 PHP 顶层构建目录执行 make install。
    prepare = [
        # 上游 PHP_ARG_ENABLE(SPX) 生成的是 --enable-SPX，帮助文本和实际选项大小写
        # 不一致；改成小写参数名，PHP_SPX / PHP_SPX_DEV 变量名仍保持不变。
        "sed -i 's|^PHP_ARG_ENABLE(SPX,|PHP_ARG_ENABLE(spx,|' config.m4",
        "sed -i 's|^PHP_ARG_ENABLE(SPX-DEV,|PHP_ARG_ENABLE(spx-dev,|' config.m4",
        "sed -i 's|CFLAGS=\"$CFLAGS -Werror -Wall -O3 -pthread -std=gnu90\"|CFLAGS=\"$CFLAGS -pthread\"|' config.m4",
        "grep -q phpext_spx_ptr src/php_spx.h || echo \"#define phpext_spx_ptr &spx_module_entry\" >> src/php_spx.h",
        "cp src/php_spx.h php_spx.h",
        "sed -i 's|@cp -r assets/web-ui/\\*|@cp -r $(srcdir)/assets/web-ui/*|' Makefile.frag",
    ]

    return component(
        modules = ["spx"],
        modes = ["static", "shared"],
        needs = ["zlib"],
        tools = [tool("autoconf", min = "2.68")],
        prepare = prepare,
        configure = ["--enable-spx", "--with-zlib-dir={dep:zlib}"],
        ignored = {
            "--enable-spx-dev": "调试用途：开发者构建开关",
            "--with-spx-assets-dir": "少用：Web UI 静态资源路径，使用上游默认目录",
        },
        ini = "20-spx.ini",
        desc = "SPX 性能分析扩展",
    )


TARGET = target
