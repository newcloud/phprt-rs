def target(ctx):
    self = ctx["self"]

    return component(
        modules = ["opentelemetry"],
        modes = ["static", "shared"],
        tools = [tool("autoconf", min = "2.68")],
        configure = ["--enable-opentelemetry"],
        # 上游给 opentelemetry 的 CFLAGS 带 -Werror；Clang 对旧式无原型声明
        # 更严格，会在这里把合法代码变成错误。clang 构建去掉 -Werror。
        prepare = [
            'case "$CC" in *clang*) sed -i "s/ -Werror//" config.m4 ;; esac',
        ],
        ignored = {
            "--with-opentelemetry": "注释掉的模板选项：上游实际只有 --enable-opentelemetry",
        },
        ini = "20-opentelemetry.ini",
        desc = "OpenTelemetry 自动插桩扩展（Zend Observer）",
    )


TARGET = target
