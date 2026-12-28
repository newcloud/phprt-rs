def target(ctx):
    return dep(
        tools = ["cmake"],
        needs = [],
        # 只编 C 库和安装头文件 / pkg-config；共享 / 静态各用独立构建目录，
        # 避免 BUILD_SHARED_LIBS 缓存串形态。
        # CMakeLists 直接把 CMAKE_INSTALL_LIBDIR / CMAKE_INSTALL_INCLUDEDIR 原样写进
        # libmaxminddb.pc（不拼 prefix），传相对值 lib/include 会让 pkg-config 输出
        # -Llib -Iinclude；必须传绝对路径。
        build = cmake(
            build_dir = "{build}/libmaxminddb-build-{variant}",
            configure = [
                "-DCMAKE_INSTALL_LIBDIR={prefix}/lib",
                "-DCMAKE_INSTALL_INCLUDEDIR={prefix}/include",
                "-DCMAKE_BUILD_TYPE=Release",
                "-DCMAKE_POSITION_INDEPENDENT_CODE=ON",
                "-DBUILD_TESTING=OFF",
                "-DMAXMINDDB_BUILD_BINARIES=OFF",
            ],
            shared = {
                "on": ["-DBUILD_SHARED_LIBS=ON"],
                "artifacts": ["lib/libmaxminddb.so"],
            },
            static = {
                "on": ["-DBUILD_SHARED_LIBS=OFF"],
                "artifacts": ["lib/libmaxminddb.a"],
            },
        ),
        artifacts = ["include/maxminddb.h", "include/maxminddb_config.h", "lib/pkgconfig/libmaxminddb.pc"],
        desc = "libmaxminddb 库，供 PHP maxminddb 扩展链接",
    )


TARGET = target
