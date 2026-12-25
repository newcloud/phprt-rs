def target(ctx):
    return dep(
        tools = ["cmake"],
        needs = [],
        # libuv 用自有的 LIBUV_BUILD_SHARED 控制是否编共享库（静态库始终编）。
        # 共享 / 静态各用独立构建目录，避免缓存里残留另一形态的开关。
        build = cmake(
            build_dir = "{build}/libuv-build-{variant}",
            configure = [
                "-DCMAKE_INSTALL_LIBDIR=lib",
                "-DCMAKE_BUILD_TYPE=Release",
                "-DCMAKE_POSITION_INDEPENDENT_CODE=ON",
                "-DLIBUV_BUILD_TESTS=OFF",
                "-DLIBUV_BUILD_BENCH=OFF",
            ],
            shared = {
                "on": ["-DLIBUV_BUILD_SHARED=ON"],
                "artifacts": ["lib/libuv.so"],
            },
            static = {
                "on": ["-DLIBUV_BUILD_SHARED=OFF"],
                "artifacts": ["lib/libuv.a"],
            },
        ),
        artifacts = [
            "include/uv.h",
            "include/uv/*.h",
            "lib/pkgconfig/libuv-static.pc",
        ],
        desc = "libuv 事件循环库，供 PHP uv 扩展链接",
    )


TARGET = target
