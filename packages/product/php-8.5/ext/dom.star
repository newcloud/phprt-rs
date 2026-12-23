def target(ctx):
    self = ctx["self"]

    # PHP 8.5 起 DOM 的 HTML5 解析代码引用 PHP 源码树内 ext/lexbor/lexbor 的头文件，
    # 安装树只带头文件入口 php_lexbor.h，phpize 独立编译找不到；只能静态折叠。
    return component(
        modules = ["dom"],
        modes = ["static"],
        needs = ["libxml2", component("libxml")],
        configure = ["--enable-dom"],
        desc = "DOM 扩展，依赖 libxml 扩展与 libxml2；xsl 的前置组件（8.5+ 仅支持静态编入）",
    )


TARGET = target
