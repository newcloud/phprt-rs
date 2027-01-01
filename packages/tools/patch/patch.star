def target(ctx):
    # patch 只由系统提供：catalog 里没有 [patch]，不下载、不编译。
    # 给源码打 .patch 文件（如 tools/meson 的 keep-rpath 补丁）。
    return tool_target(
        desc = "构建期工具：GNU patch（打源码补丁）",
    )


TARGET = target
