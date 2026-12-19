def target(ctx):
    series = ctx["product_series"]
    self = ctx["self"]
    shared = series in ("7.4", "8.0", "8.1", "8.2", "8.3", "8.4")

    ignored = {
        "--disable-huge-code-pages": "少用：编译期保持上游默认开启，运行时由 opcache.huge_code_pages 控制",
    }
    if series != "7.4":
        ignored["--disable-opcache-jit"] = "少用：编译期保持上游默认开启，运行时由 opcache.jit / opcache.jit_buffer_size 控制"
    if series in ("8.3", "8.4", "8.5", "8.6"):
        ignored["--with-capstone"] = "调试用途：只用于 JIT 反汇编（gdb/objdump）"

    return component(
        modules = ["Zend OPcache"],
        modes = ["shared"] if shared else ["static"],
        # shared 走 standalone / phpize，需要 autoconf；static 只用不到。
        tools = [tool("autoconf", min = "2.68")] if shared else [],
        # 7.4 ~ 8.4 的 --enable-opcache 只用于 standalone 构建；产品构建已经用
        # bundled_disable 的 --disable-opcache 关掉。8.5 起没有这个选项。
        configure = ["--enable-opcache"] if shared else [],
        ignored = ignored,
        source_path = "ext/opcache",
        # 8.5 起是静态 Zend 扩展，没有 .so，不能写 zend_extension；ini 留空。
        ini = "10-opcache.ini" if shared else "",
        ini_lines = ["zend_extension=opcache.so"] if shared else [],
        desc = "Zend OPcache；7.4~8.4 为 shared，8.5 起固定静态编入",
    )


TARGET = target
