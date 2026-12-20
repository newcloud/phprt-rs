def target(ctx):
    self = ctx["self"]

    # 静态 fold 时 PHP configure 没有 php-config；优先用 configure 自带的
    # PHP_VERSION / PHP_VERSION_ID，只有 phpize 独立构建才回退到 PHP_CONFIG。
    prepare = [
        "sed -i 's|^  PHP_XDEBUG_FOUND_VERSION=.*|  if test -z \"$PHP_VERSION_ID\"; then PHP_XDEBUG_FOUND_VERSION=`$PHP_CONFIG --version`; else PHP_XDEBUG_FOUND_VERSION=$PHP_VERSION; fi|' config.m4",
        "sed -i 's|^  PHP_XDEBUG_FOUND_VERNUM=.*|  if test -z \"$PHP_VERSION_ID\"; then PHP_XDEBUG_FOUND_VERNUM=`$PHP_CONFIG --vernum`; else PHP_XDEBUG_FOUND_VERNUM=$PHP_VERSION_ID; fi|' config.m4",
        # static fold 时 config.m4 被复制到 PHP 源码树 ext/xdebug，autoconf 的
        # 相对 m4_include 会按 PHP 源码根解析；改成组件源码的绝对路径。
        "if grep -q 'm4_include(\\[m4/' config.m4; then sed -i \"s#m4/pkg.m4#$PWD/m4/pkg.m4#; s#m4/clocks.m4#$PWD/m4/clocks.m4#\" config.m4; fi",
        # 静态 fold 时 main/internal_functions_cli.c 在 PHP 源码根编译，xdebug 的子目录
        # 头文件 include "php_xdebug.h" 需要扩展根目录也在 include path 里。
        "grep -q 'PHP_ADD_INCLUDE($ext_srcdir)$' config.m4 || sed -i 's|PHP_ADD_INCLUDE($ext_srcdir/src)|PHP_ADD_INCLUDE($ext_srcdir/src)\\n  PHP_ADD_INCLUDE($ext_srcdir)\\n  PHP_ADD_INCLUDE($ext_builddir)|' config.m4",
        # 静态 PHP 不会通过动态 loader 调 zend_extension_entry；在模块 MINIT 末尾注册
        # zend 扩展，等 zend_startup_extensions 调用 xdebug_zend_startup（与 opcache 同机制）。
        "grep -q 'extern zend_extension zend_extension_entry;' xdebug.c || sed -i '/^int zend_xdebug_initialised = 0;$/a extern zend_extension zend_extension_entry;' xdebug.c",
        "grep -q 'zend_register_extension(&zend_extension_entry, NULL);' xdebug.c || sed -i 's|zend_error(E_WARNING, \"Xdebug MUST be loaded as a Zend extension\");|#ifdef COMPILE_DL_XDEBUG\\n\\t\\tzend_error(E_WARNING, \"Xdebug MUST be loaded as a Zend extension\");\\n#else\\n\\t\\tzend_register_extension(\\&zend_extension_entry, NULL);\\n#endif|' xdebug.c",
        "grep -q 'phprt static: module already registered' xdebug.c || sed -i 's|return zend_startup_module(&xdebug_module_entry);|#ifndef COMPILE_DL_XDEBUG\\n\\t/* phprt static: module already registered by internal_functions */\\n\\treturn SUCCESS;\\n#else\\n\\treturn zend_startup_module(\\&xdebug_module_entry);\\n#endif|' xdebug.c",
    ]

    return component(
        modules = ["xdebug"],
        modes = ["static", "shared"],
        needs = ["zlib"],
        tools = [tool("autoconf", min = "2.68")],
        prepare = prepare,
        ignored = {
            "--enable-xdebug-dev": "调试用途：开发者构建开关",
            "--with-xdebug-compression": "缺依赖（未排期）：zlib",
        },
        configure = ["--enable-xdebug"],
        ini = "30-xdebug.ini",
        ini_lines = ["zend_extension=xdebug.so"],
        desc = "Xdebug 扩展",
    )


TARGET = target
