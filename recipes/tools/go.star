# Go 官方预编译包：FrankenPHP / xcaddy 需要 Go >= 1.27。
#
# 宿主 Go 满足版本就优先用宿主；否则从 catalog 的 [go] 段下载官方预编译包，
# 解压后直接装到 build/tools/go-<版本>/，不编译、不复制。


def target(ctx):
    self = ctx["self"]

    return tool_target(
        name = "go",
        version = self["version"],
        url = self["url"],
        sha256 = self["sha256"],
        prebuilt = True,
        make = [],
        artifacts = [
            "bin/go",
            "pkg/tool/*/compile",
            "src/runtime",
        ],
        desc = "构建期工具：xcaddy / FrankenPHP 需要 Go >= 1.27",
    )


TARGET = target
