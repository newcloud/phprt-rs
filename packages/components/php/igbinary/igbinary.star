def target(ctx):
    self = ctx["self"]

    # PHP 8.5 删除了 ext/standard/php_smart_string.h；igbinary 3.2.16 只是
    # include 了它，实际没有用到 smart_str/smart_string，删掉这一行即可编译。
    prepare = []
    if ctx["product_series"] in ("8.5",):
        prepare = [
            "sed -i '\\|#include.*php_smart_string.h|d' src/php7/php_igbinary.h",
        ]

    return component(
        modules = ["igbinary"],
        modes = ["static", "shared"],
        tools = [tool("autoconf", min = "2.68")],
        prepare = prepare,
        configure = ["--enable-igbinary"],
        ini = "20-igbinary.ini",
        desc = "igbinary 序列化扩展，PHP 8.5 构建前删除已移除的头文件 include",
    )


TARGET = target
