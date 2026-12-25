# 自建时需要 C++17 编译器（configure.ac 的 AX_CXX_COMPILE_STDCXX([17])）：GCC 7 起支持。
TOOLCHAIN = toolchain(
    gxx = [toolchain_range(min = "7")],
)

def target(ctx):
    return tool_target(
        toolchain = TOOLCHAIN,
        build = autoconf(
            configure = [
                "--prefix={prefix}",
            ],
        ),
        artifacts = ["bin/patchelf"],
        desc = "构建期工具：设置 ELF 的 rpath",
    )


TARGET = target
