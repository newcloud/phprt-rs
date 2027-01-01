# GEOS 几何运算库（C++17），供 PostGIS 使用。
#
# 只安装库、头文件、geos-config 和 geosop；不构建文档、测试和基准。
TOOLCHAIN = toolchain(
    gxx = [toolchain_range(min = "7")],
    clang = [toolchain_range(min = "5")],
)

def target(ctx):
    return dep(
        needs = [],
        tools = ["cmake"],
        toolchain = TOOLCHAIN,
        build = cmake(
            configure = [
                "-DCMAKE_INSTALL_LIBDIR=lib",
                "-DCMAKE_BUILD_TYPE=Release",
                "-DCMAKE_POSITION_INDEPENDENT_CODE=ON",
                "-DBUILD_TESTING=OFF",
                "-DBUILD_BENCHMARKS=OFF",
                "-DBUILD_DOCUMENTATION=OFF",
                "-DBUILD_WEBSITE=OFF",
                "-DBUILD_ASTYLE=OFF",
            ],
            shared = {
                "on": ["-DBUILD_SHARED_LIBS=ON"],
                "artifacts": ["lib/libgeos.so", "lib/libgeos_c.so"],
            },
            static = {
                "on": ["-DBUILD_SHARED_LIBS=OFF"],
                "artifacts": ["lib/libgeos.a", "lib/libgeos_c.a"],
            },
        ),
        desc = "GEOS 几何运算库，供 PostGIS 使用",
    )


TARGET = target
