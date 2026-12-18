def target(ctx):
    self = ctx["self"]

    return dep(
        name = "lerc",
        version = self["version"],
        url = self["url"],
        sha256 = self["sha256"],
        tools = ["cmake"],
        needs = [],
        # C++17 库。BUILD_SHARED_LIBS 是单开关，同一构建目录切换会复用缓存，
        # 两种形态各用一个构建目录。
        build = cmake(
            build_dir = "{build}/lerc-build-{variant}",
            configure = [
                "-DCMAKE_INSTALL_LIBDIR=lib",
                "-DCMAKE_BUILD_TYPE=Release",
                "-DCMAKE_POSITION_INDEPENDENT_CODE=ON",
            ],
            shared = {
                "on": ["-DBUILD_SHARED_LIBS=ON"],
                "artifacts": ["lib/libLerc.so"],
            },
            static = {
                "on": ["-DBUILD_SHARED_LIBS=OFF"],
                "artifacts": ["lib/libLerc.a"],
            },
        ),
        desc = "LERC 库，供 libtiff 的 LERC 压缩后端链接",
    )


TARGET = target
