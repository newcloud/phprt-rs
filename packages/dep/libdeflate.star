def target(ctx):
    self = ctx["self"]

    return dep(
        name = "libdeflate",
        version = self["version"],
        url = self["url"],
        sha256 = self["sha256"],
        tools = ["cmake"],
        needs = [],
        # 静态库和共享库是两个独立开关，同一个构建目录就能同时产出；只装库，
        # libdeflate-gzip 和测试都不编。
        build = cmake(
            configure = [
                "-DCMAKE_INSTALL_LIBDIR=lib",
                "-DCMAKE_BUILD_TYPE=Release",
                "-DCMAKE_POSITION_INDEPENDENT_CODE=ON",
                "-DLIBDEFLATE_BUILD_GZIP=OFF",
                "-DLIBDEFLATE_BUILD_TESTS=OFF",
            ],
            shared = {
                "on": [
                    "-DLIBDEFLATE_BUILD_SHARED_LIB=ON",
                    "-DLIBDEFLATE_BUILD_STATIC_LIB=OFF",
                ],
                "artifacts": ["lib/libdeflate.so"],
            },
            static = {
                "on": [
                    "-DLIBDEFLATE_BUILD_SHARED_LIB=OFF",
                    "-DLIBDEFLATE_BUILD_STATIC_LIB=ON",
                ],
                "artifacts": ["lib/libdeflate.a"],
            },
        ),
        desc = "libdeflate 库，供 libtiff 的 Deflate 加速后端链接",
    )


TARGET = target
