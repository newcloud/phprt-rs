def target(ctx):
    return tool_target(
        prebuilt = True,
        artifacts = [
            "bin/go",
            "pkg/tool/*/compile",
            "src/runtime",
        ],
        desc = "构建期工具：xcaddy / FrankenPHP 需要 Go >= 1.27",
    )


TARGET = target
