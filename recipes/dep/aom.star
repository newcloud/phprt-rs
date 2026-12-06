def target(ctx):
    self = ctx["self"]

    return dep(
        name = "aom",
        version = self["version"],
        url = self["url"],
        sha256 = self["sha256"],
        # libaom 的 configure 也接受 yasm，但 yasm 已停止维护；phprt 只检查 nasm。
        tools = [tool("nasm", min = "2.13"), "cmake"],
        needs = [],
        build = cmake(
            build_dir = "{build}/aom-build",
            configure = [
                "-DCMAKE_INSTALL_LIBDIR=lib",
                "-DCMAKE_BUILD_TYPE=Release",
                "-DCMAKE_POSITION_INDEPENDENT_CODE=ON",
                "-DENABLE_TESTS=OFF",
                "-DENABLE_EXAMPLES=OFF",
                "-DENABLE_DOCS=OFF",
                "-DENABLE_TOOLS=OFF",
                "-DCONFIG_AV1_ENCODER=1",
                "-DCONFIG_AV1_DECODER=1",
                "-DCONFIG_MULTITHREAD=1",
            ],
            separate_builds = True,
            shared = {
                "on": ["-DBUILD_SHARED_LIBS=ON"],
                "artifacts": ["lib/libaom.so"],
            },
            static = {
                "on": ["-DBUILD_SHARED_LIBS=OFF"],
                "artifacts": ["lib/libaom.a"],
            },
        ),
        desc = "libaom AV1 编解码库，供 libavif 的 AVIF 支持使用",
    )


TARGET = target
