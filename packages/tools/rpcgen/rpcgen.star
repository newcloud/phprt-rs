def target(ctx):
    # rpcsvc-proto 自带 configure 和 rpcgen 源码；只装 bin/rpcgen。
    # MySQL 的 group_replication 插件用它把 .x 生成 C 桩代码。
    return tool_target(
        build = autoconf(
            configure = [
                "--prefix={prefix}",
            ],
        ),
        artifacts = ["bin/rpcgen"],
        desc = "构建期工具：生成 RPC 桩代码（MySQL group_replication 需要）",
    )


TARGET = target
