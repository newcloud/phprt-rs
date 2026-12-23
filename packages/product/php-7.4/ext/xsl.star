def target(ctx):
    self = ctx["self"]

    # 7.4～8.3 的 ext/xsl/php_xsl.h 用相对路径 "../dom/xml_common.h" 引用 DOM 头；
    # standalone 组件只拷贝 ext/xsl 到自己的构建目录，需要把已安装的 DOM 头放到
    # 构建目录的兄弟位置 ../dom。DOM 组件需同时选中，静态折叠时由产品源码树提供。
    prepare = [
        "mkdir -p ../dom && cp {tree}/include/php/ext/dom/xml_common.h ../dom/xml_common.h",
    ]

    return component(
        modules = ["xsl"],
        modes = ["static", "shared"],
        needs = ["libxslt", component("dom"), component("libxml")],
        tools = [tool("autoconf", min = "2.68")],
        prepare = prepare,
        configure = ["--with-xsl"],
        ini = "20-xsl.ini",
        desc = "XSLT 扩展，依赖 libxslt；还需要 dom 组件（和 libxml 组件）",
    )


TARGET = target
