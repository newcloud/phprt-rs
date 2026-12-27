# Meson 是 Python 工具，发布包里直接带 meson.py 和 mesonbuild/，不需要编译。
# 拷进前缀并用包装脚本运行；宿主 python3 由 tools 声明检查。
def target(ctx):
    return tool_target(
        tools = ["python3"],
        build = script(
            make = [
                "mkdir -p {prefix}/bin {prefix}/lib/meson",
                "cp -a meson.py mesonbuild {prefix}/lib/meson/",
                "printf '#!/bin/sh\\nexec python3 {prefix}/lib/meson/meson.py \"$@\"\\n' > {prefix}/bin/meson",
                "chmod 755 {prefix}/bin/meson",
            ],
        ),
        artifacts = ["bin/meson"],
        desc = "构建期工具：Meson 构建系统（GLib 需要）",
    )


TARGET = target
