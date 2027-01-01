# JSON-C 库，供 PostGIS 的 GeoJSON 支持使用。
#
# 不做命令行工具、测试和文档；线程支持打开，与 Fedora 打包一致。
def target(ctx):
    return dep(
        needs = [],
        tools = ["cmake"],
        build = cmake(
            configure = [
                "-DCMAKE_INSTALL_LIBDIR=lib",
                "-DCMAKE_BUILD_TYPE=Release",
                "-DCMAKE_POSITION_INDEPENDENT_CODE=ON",
                "-DBUILD_TESTING=OFF",
                "-DBUILD_APPS=OFF",
                "-DDISABLE_WERROR=ON",
                "-DENABLE_RDRAND=OFF",
                "-DENABLE_THREADING=ON",
            ],
            shared = {
                "on": ["-DBUILD_SHARED_LIBS=ON", "-DBUILD_STATIC_LIBS=OFF"],
                "artifacts": ["lib/libjson-c.so"],
            },
            static = {
                "on": ["-DBUILD_SHARED_LIBS=OFF", "-DBUILD_STATIC_LIBS=ON"],
                "artifacts": ["lib/libjson-c.a"],
            },
        ),
        desc = "JSON-C 库，供 PostGIS 的 GeoJSON 支持使用",
    )


TARGET = target
