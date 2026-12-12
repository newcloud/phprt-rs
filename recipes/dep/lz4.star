# lz4：MySQL 的 WITH_LZ4=system 需要 lz4frame.h 和 liblz4。
#
# 1.10 的官方 CMake 在 build/cmake，不在源码根；cmake flow 固定用源码根，
# 所以这里用 script flow 显式指定 -S build/cmake。
#
# 共享和静态两个变体共用 build 目录：phprt 按节点顺序构建，后一个变体重新
# configure 后覆盖前一个的构建产物，安装到各自的前缀。

def target(ctx):
    self = ctx["self"]

    return dep(
        name = "lz4",
        version = self["version"],
        url = self["url"],
        sha256 = self["sha256"],
        needs = [],
        tools = ["cmake"],
        build = script(
            configure = [
                "cmake",
                "-S", "build/cmake",
                "-B", "{build}/lz4-build",
                "-DCMAKE_INSTALL_PREFIX={prefix}",
                "-DCMAKE_INSTALL_LIBDIR=lib",
                "-DCMAKE_BUILD_TYPE=Release",
                "-DLZ4_BUILD_CLI=OFF",
            ],
            make = [
                "cmake --build {build}/lz4-build --target install",
                # MySQL 的 sql/clone_compress.h 通过 extra/lz4/my_xxhash.h 引用
                # xxhash.h，并且始终用源码树里的 xxhash.c 编 MY_ 命名空间。
                # 上游 lz4 的 CMake 不安装这个内部头文件；把同版本的 xxhash.h
                # 一起装进前缀，LZ4_INCLUDE_DIR 就能覆盖到。
                "install -m 644 lib/xxhash.h {prefix}/include/xxhash.h",
            ],
            clean = ["rm -rf {build}/lz4-build"],
            shared = {
                "on": ["-DBUILD_SHARED_LIBS=ON"],
                "off": ["-DBUILD_SHARED_LIBS=OFF"],
                "artifacts": ["lib/liblz4.so"],
            },
            static = {
                "on": ["-DBUILD_STATIC_LIBS=ON"],
                "off": ["-DBUILD_STATIC_LIBS=OFF"],
                "artifacts": ["lib/liblz4.a"],
            },
        ),
        desc = "LZ4 压缩库，供 MySQL 的压缩算法链接",
    )


TARGET = target
