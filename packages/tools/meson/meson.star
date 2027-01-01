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
        # keep_rpath：meson install 不改写 rpath。meson 节点走编译器 wrapper 时由 phprt 选
        # （packages/toolchain.toml 的 [flow.meson.ccwrap]）；补丁说明见文件头。
        # 没有 .patch 的版本线要先核对补丁能否打上再加。
        features = {
            "keep_rpath": feature(
                make = [
                    "cd {prefix}/lib/meson && patch -s -t -N -p1 -i {package_dir}/patches/keep-rpath-1.13.patch",
                    "grep -q 'phprt: rpath' {prefix}/lib/meson/mesonbuild/scripts/depfixer.py",
                ],
                requires = {"commands": ["patch"]},
                desc = "meson install 不改写 rpath（编译器 wrapper 加的 rpath 保留）",
            ),
        },
    )


TARGET = target
