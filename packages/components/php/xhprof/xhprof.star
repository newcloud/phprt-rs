def target(ctx):
    self = ctx["self"]

    # PECL xhprof 的 config.m4 和源码在 extension/ 子目录；standalone phpize
    # 要求在源码根目录，先把 extension/ 内容复制到根目录（幂等）。
    prepare = [
        "test -f config.m4 || cp -R extension/. .",
        # 静态 fold 时 phpincludedir 还没安装；同时接受 PHP 源码树里的 pcre 头。
        "sed -i 's#if test -f \$phpincludedir/ext/pcre/php_pcre.h; then#if test -f \$phpincludedir/ext/pcre/php_pcre.h || test -f \$abs_srcdir/ext/pcre/php_pcre.h; then#' config.m4",
        # 上游 xhprof.c 无条件定义 TSRMLS cache；静态 fold 进 PHP 后与 Zend 自带的
        # _tsrm_ls_cache 重复，导致链接失败。只在 shared 构建（COMPILE_DL）里定义。
        "sed -i 's|^#ifdef ZTS$|#if defined(ZTS) \\&\\& defined(COMPILE_DL_XHPROF)|' xhprof.c",
    ]

    return component(
        modules = ["xhprof"],
        modes = ["static", "shared"],
        tools = [tool("autoconf", min = "2.68")],
        prepare = prepare,
        configure = ["--enable-xhprof"],
        ini = "20-xhprof.ini",
        desc = "XHProf 分层性能分析扩展",
    )


TARGET = target
