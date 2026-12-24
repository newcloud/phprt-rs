# libuuid：PHP uuid 扩展需要 uuid/uuid.h 和 -luuid。
#
# 上游 fork 只有 CMake 的 add_library(uuid)，没有 install() 规则，也没有
# SOVERSION；这里用 script flow 自己安装头文件、库和 uuid.pc。shared / static
# 共用同一个 CMake 构建目录，每次构建前删掉旧的 libuuid.a / libuuid.so，避免
# 另一变体的产物留在目录里被误装。
def target(ctx):
    self = ctx["self"]
    version = self["version"].split("-")[0]

    return dep(
        needs = [],
        tools = ["cmake"],
        build = script(
            configure = [
                "cmake",
                "-S", ".",
                "-B", "{build}/libuuid-build",
                "-DCMAKE_BUILD_TYPE=Release",
                "-DCMAKE_POSITION_INDEPENDENT_CODE=ON",
            ],
            make = [
                "rm -f {build}/libuuid-build/libuuid.a {build}/libuuid-build/libuuid.so",
                "cmake --build {build}/libuuid-build",
                "install -d {prefix}/lib {prefix}/lib/pkgconfig {prefix}/include/uuid",
                "install -m 644 uuid.h {prefix}/include/uuid/uuid.h",
                "if [ -f {build}/libuuid-build/libuuid.a ]; then install -m 644 {build}/libuuid-build/libuuid.a {prefix}/lib/libuuid.a; fi",
                "if [ -f {build}/libuuid-build/libuuid.so ]; then install -m 755 {build}/libuuid-build/libuuid.so {prefix}/lib/libuuid.so; fi",
                "sed -e 's|@prefix@|{prefix}|g' -e 's|@exec_prefix@|{prefix}|g' -e 's|@libdir@|{prefix}/lib|g' -e 's|@includedir@|{prefix}/include|g' -e 's|@LIBUUID_VERSION@|" + version + "|g' uuid.pc.in > {prefix}/lib/pkgconfig/uuid.pc",
            ],
            shared = {
                "on": ["-DBUILD_SHARED_LIBS=ON"],
                "artifacts": ["lib/libuuid.so"],
            },
            static = {
                "on": ["-DBUILD_SHARED_LIBS=OFF"],
                "artifacts": ["lib/libuuid.a"],
            },
        ),
        artifacts = ["include/uuid/uuid.h", "lib/pkgconfig/uuid.pc"],
        desc = "libuuid 库，供 PHP uuid 扩展链接",
    )


TARGET = target
