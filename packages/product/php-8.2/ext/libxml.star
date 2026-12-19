def target(ctx):
    self = ctx["self"]

    return component(
        modules = ["libxml"],
        # PHP 的 libxml 扩展不支持 shared（上游 config0.m4 里 ext_shared=no）。
        modes = ["static"],
        needs = ["libxml2"],
        # 上游没有目录参数，libxml2 由 pkg-config 定位；显式指定让关闭参数
        # --without-libxml 在选中时被替换成成对的正向参数。
        configure = ["--with-libxml"],
        desc = "PHP libxml 扩展，静态编入 PHP；DOM/SimpleXML 等扩展的基础",
    )


TARGET = target
