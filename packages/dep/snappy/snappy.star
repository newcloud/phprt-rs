def target(ctx):
    return dep(
        tools = ["cmake"],
        needs = [],
        # 只编 C++ 压缩库并安装头文件；共享 / 静态各用独立构建目录，
        # 避免 BUILD_SHARED_LIBS 缓存串形态。
        build = cmake(
            build_dir = "{build}/snappy-build-{variant}",
            configure = [
                "-DCMAKE_INSTALL_LIBDIR=lib",
                "-DCMAKE_BUILD_TYPE=Release",
                "-DCMAKE_POSITION_INDEPENDENT_CODE=ON",
                "-DSNAPPY_BUILD_TESTS=OFF",
                "-DSNAPPY_BUILD_BENCHMARKS=OFF",
            ],
            shared = {
                "on": ["-DBUILD_SHARED_LIBS=ON"],
                "artifacts": ["lib/libsnappy.so"],
            },
            static = {
                "on": ["-DBUILD_SHARED_LIBS=OFF"],
                "artifacts": ["lib/libsnappy.a"],
            },
        ),
        artifacts = [
            "include/snappy.h",
            "include/snappy-c.h",
            "include/snappy-sinksource.h",
            "include/snappy-stubs-public.h",
        ],
        desc = "snappy 压缩库，供 PHP snappy 扩展链接",
    )


TARGET = target
