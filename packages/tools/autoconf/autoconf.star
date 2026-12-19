def target(ctx):
    self = ctx["self"]

    return tool_target(
        tools = [tool("m4", min = "1.4")],
        build = autoconf(
            configure = [
                "--prefix={prefix}",
            ],
        ),
        artifacts = ["bin/autoconf"],
        desc = "构建期工具：phpize 需要 autoconf",
    )


TARGET = target
