def target(ctx):
    self = ctx["self"]

    prepare = [
        # PHP 8.6 移除 ZEND_RESULT_CODE、zval_dtor、XtOffsetOf；只在该系列用宏保持旧源码可编译。
        "grep -q 'phprt: php 8.6 compat' src/php_raphf_api.h || perl -0pi -e 's|(#define PHP_RAPHF_API_H\\n)|$1\\n/* phprt: php 8.6 compat */\\n#if defined(PHP_VERSION_ID) && PHP_VERSION_ID >= 80600\\n#ifndef ZEND_RESULT_CODE\\n#define ZEND_RESULT_CODE zend_result\\n#endif\\n#ifndef zval_dtor\\n#define zval_dtor(zvalue) zval_ptr_dtor_nogc(zvalue)\\n#endif\\n#ifndef XtOffsetOf\\n#define XtOffsetOf(s_type, field) offsetof(s_type, field)\\n#endif\\n#endif\\n|' src/php_raphf_api.h",
        # http 在 static fold 下包含 ext/raphf/php_raphf_api.h；先把头文件发布到扩展根，
        # standalone 的 make install 也需要它在 builddir 根。Makefile.frag 的 clean 会删除它。
        "test -f php_raphf_api.h || cp src/php_raphf_api.h php_raphf_api.h",
        "grep -q '^clean: raphf-clean-headers$' Makefile.frag && sed -i '/^clean: raphf-clean-headers$/d' Makefile.frag || true",
        # PHP buildconf 的 build/config-stubs 会同时扫描 config0.m4 和 config.m4；把内容
        # 展到 config.m4 并删掉 config0.m4，避免 raphf 在 static fold 里被注册两次。
        # 同时 PHP buildconf 从 PHP 根目录解析 m4_include，内联后不依赖相对路径。
        "if [ -f config0.m4 ]; then cp config0.m4 config.m4 && rm -f config0.m4; fi",
    ]

    return component(
        modules = ["raphf"],
        modes = ["static", "shared"],
        tools = [tool("autoconf", min = "2.68")],
        prepare = prepare,
        configure = ["--enable-raphf"],
        ini = "20-raphf.ini",
        desc = "RAPHF 资源与持久化句柄扩展",
    )


TARGET = target
