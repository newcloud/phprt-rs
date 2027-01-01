# fmt：C++ 格式化库。MariaDB 11.x 的 cmake/libfmt.cmake 以 FMT_HEADER_ONLY
# 方式检查 fmt/args.h / fmt/format-inl.h；这里按正常库构建头文件、共享库和静态库，
# 供产品按 WITH_LIBFMT=system 使用，避免 CMake 的 ExternalProject 在线下载。
def target(ctx):
    return dep(
        tools = ["cmake"],
        needs = [],
        build = cmake(
            build_dir = "{build}/fmt-build-{variant}",
            configure = [
                "-DCMAKE_INSTALL_LIBDIR=lib",
                "-DCMAKE_BUILD_TYPE=Release",
                "-DCMAKE_POSITION_INDEPENDENT_CODE=ON",
                "-DFMT_INSTALL=ON",
                "-DFMT_DOC=OFF",
                "-DFMT_TEST=OFF",
                "-DFMT_FUZZ=OFF",
                "-DFMT_CUDA_TEST=OFF",
                "-DFMT_PEDANTIC=OFF",
                "-DFMT_WERROR=OFF",
            ],
            shared = {
                "on": ["-DBUILD_SHARED_LIBS=ON"],
                "artifacts": ["lib/libfmt.so"],
            },
            static = {
                "on": ["-DBUILD_SHARED_LIBS=OFF"],
                "artifacts": ["lib/libfmt.a"],
            },
        ),
        artifacts = [
            "include/fmt/args.h",
            "include/fmt/core.h",
            "include/fmt/format.h",
            "include/fmt/format-inl.h",
            "lib/pkgconfig/fmt.pc",
        ],
        desc = "fmt C++ 格式化库，供 MariaDB 的 WITH_LIBFMT=system 使用",
    )


TARGET = target
