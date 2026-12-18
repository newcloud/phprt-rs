def target(ctx):
    return tool_target(
        build = autoconf(
            configure = [
                "--prefix={prefix}",
            ],
        ),
        artifacts = ["bin/patchelf"],
        desc = "构建期工具：设置 ELF 的 rpath",
    )


TARGET = target
