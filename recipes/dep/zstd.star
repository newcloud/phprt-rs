def target(ctx):
    self = ctx["self"]

    return dep(
        name = "zstd",
        version = self["version"],
        url = self["url"],
        sha256 = self["sha256"],
        needs = [],
        tools = ["cmake"],
        # 只要库；programs / tests / contrib 都关掉。共享和静态是两个独立开关，
        # 一次 configure 可以同时产出两种库。
        build = cmake(
            configure = [
                "-DCMAKE_INSTALL_LIBDIR=lib",
                "-DCMAKE_BUILD_TYPE=Release",
                "-DCMAKE_POSITION_INDEPENDENT_CODE=ON",
                "-DZSTD_BUILD_PROGRAMS=OFF",
                "-DZSTD_BUILD_TESTS=OFF",
                "-DZSTD_BUILD_CONTRIB=OFF",
            ],
            shared = {
                "on": ["-DZSTD_BUILD_SHARED=ON"],
                "off": ["-DZSTD_BUILD_SHARED=OFF"],
                "artifacts": ["lib/libzstd.so"],
            },
            static = {
                "on": ["-DZSTD_BUILD_STATIC=ON"],
                "off": ["-DZSTD_BUILD_STATIC=OFF"],
                "artifacts": ["lib/libzstd.a"],
            },
        ),
        desc = "Zstandard 压缩库，供 libzip 的 zstd 后端链接",
    )


TARGET = target
