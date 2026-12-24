def target(ctx):
    self = ctx["self"]

    # 上游 config.m4 用 $PHP_CONFIG --vernum 探测版本；static fold 在 PHP 自身
    # configure 里运行，不保证有 php-config，但 PHP_VERSION_ID 已由 PHP 设置。
    # 两个替换都只匹配原始行，重复执行幂等。
    prepare = [
        "sed -i 's|^  if test -z \"$PHP_CONFIG\"; then|  if test -z \"$PHP_CONFIG\" \\&\\& test -z \"$PHP_VERSION_ID\"; then|' config.m4",
        "sed -i 's|^  php_version=`$PHP_CONFIG --vernum`$|  if test -n \"$PHP_VERSION_ID\"; then php_version=$PHP_VERSION_ID; else php_version=`$PHP_CONFIG --vernum`; fi|' config.m4",
        # 扩展会注册继承 SPL RuntimeException 的 SimdJsonException；static fold
        # 下模块注册顺序可能让 simdjson 的 MINIT 早于 spl，显式声明依赖保证
        # spl_ce_RuntimeException 已初始化（shared 也一并声明，无副作用）。
        "sed -i '/^zend_module_dep simdjson_deps/,+1 s|^    .NULL, NULL, NULL.$|    ZEND_MOD_REQUIRED(\"spl\")\\n    ZEND_MOD_END|' php_simdjson.cpp",
    ]
    if ctx["product_series"] == "8.6":
        # PHP 8.6 移除了 Zend 的 EMPTY_SWITCH_DEFAULT_CASE 宏；直接展开为等价的
        # 默认分支。替换后文件不再含原宏名，重复执行幂等。
        prepare += [
            "sed -i 's|EMPTY_SWITCH_DEFAULT_CASE();|default: ZEND_UNREACHABLE(); break;|g' src/simdjson_bindings.cpp",
        ]

    return component(
        modules = ["simdjson"],
        modes = ["static", "shared"],
        tools = [tool("autoconf", min = "2.68")],
        prepare = prepare,
        configure = ["--enable-simdjson"],
        ini = "20-simdjson.ini",
        desc = "基于 simdjson 的快速 JSON 解码扩展（随包 C++ simdjson）",
    )


TARGET = target
