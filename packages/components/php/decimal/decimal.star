def target(ctx):
    prepare = [
        # 头文件声明 phpext_decimal_ptr = &php_decimal_module_entry，源码却定义
        # decimal_module_entry 且 ZEND_GET_MODULE(decimal)。shared 下 get_module
        # 返回 decimal_module_entry 可加载，但 static fold 时 PHP 生成的模块表
        # 引用 php_decimal_module_entry 会链接失败；统一改成 php_decimal。
        "grep -q 'zend_module_entry php_decimal_module_entry' php_decimal.c || sed -i 's/zend_module_entry decimal_module_entry/zend_module_entry php_decimal_module_entry/' php_decimal.c",
        "grep -q 'ZEND_GET_MODULE(php_decimal)' php_decimal.c || sed -i 's/ZEND_GET_MODULE(decimal)/ZEND_GET_MODULE(php_decimal)/' php_decimal.c",
    ]
    if ctx["product_series"] == "8.6":
        # PHP 8.6 删除了 ZEND_PARSE_PARAMS_THROW；改用无 flag 的
        # ZEND_PARSE_PARAMETERS_START（旧系列同样存在）。
        prepare += [
            "grep -q 'phprt: php 8.6 params' src/params.h || sed -i 's/ZEND_PARSE_PARAMETERS_START_EX(ZEND_PARSE_PARAMS_THROW, min, max)/ZEND_PARSE_PARAMETERS_START(min, max)/' src/params.h",
            "grep -q 'phprt: php 8.6 params' src/params.h || sed -i '1i /* phprt: php 8.6 params */' src/params.h",
            # PHP 8.6 删除了 INI_INT/INI_STR 宏；改用 8.6 的 literal 辅助函数。
            "grep -q 'phprt: php 8.6 ini_int' php_decimal.c || sed -i 's/INI_INT(\"opcache.optimization_level\")/zend_ini_long_literal(\"opcache.optimization_level\")/' php_decimal.c",
            "grep -q 'phprt: php 8.6 ini_int' php_decimal.c || sed -i '1i /* phprt: php 8.6 ini_int */' php_decimal.c",
        ]

    return component(
        modules = ["decimal"],
        modes = ["static", "shared"],
        needs = ["libmpdec"],
        tools = [tool("autoconf", min = "2.68")],
        prepare = prepare,
        configure = [
            "--enable-decimal",
            "--with-libmpdec-path={dep:libmpdec}",
        ],
        ini = "20-decimal.ini",
        desc = "任意精度十进制浮点扩展，依赖树内 libmpdec",
    )


TARGET = target
