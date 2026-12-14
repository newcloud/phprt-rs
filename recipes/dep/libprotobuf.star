# libprotobuf：MySQL 的 cmake/protobuf.cmake 在 system 模式下走
# FIND_PACKAGE(Protobuf)，要头文件、libprotobuf / libprotobuf-lite / libprotoc
# 和 protoc 可执行文件，最低版本 3.5.0。
#
# 包名和依赖槽都叫 libprotobuf，不叫 protobuf：protobuf 已经是 PHP 扩展的组件名
# （catalog 的 [protobuf] 段是 PECL 包），两个名字撞在一起时组件那侧的版本线会
# 盖到依赖槽上。和 libcurl 一样，槽名带 lib 前缀。
#
# 24 线（GreatSQL 内置的版本）起实现依赖 abseil，所以 needs 里带 abseil，构建用
# protobuf_ABSL_PROVIDER=package 从 phprt 前缀里取 absl target（shared 时
# libprotobuf*.so DT_NEEDED 一堆 libabsl_*.so，static 时静态链入）。
#
# 关掉 zlib 支持（gzip 流）：MySQL 只用 protobuf 编解码自己的 .proto，不需要它，
# 关掉后这个依赖不再引入 zlib。
def target(ctx):
    self = ctx["self"]

    return dep(
        name = "libprotobuf",
        version = self["version"],
        url = self["url"],
        sha256 = self["sha256"],
        needs = ["abseil"],
        tools = ["cmake"],
        build = cmake(
            configure = [
                "-DCMAKE_INSTALL_LIBDIR=lib",
                "-DCMAKE_BUILD_TYPE=Release",
                # 静态变体也要能链进 .so（MySQL 的插件共享库）。
                "-DCMAKE_POSITION_INDEPENDENT_CODE=ON",
                # 24 线默认不生成安装规则，protoc / 库 / .pc 都要显式打开。
                "-Dprotobuf_INSTALL=ON",
                "-Dprotobuf_BUILD_TESTS=OFF",
                "-Dprotobuf_WITH_ZLIB=OFF",
                # 源码包里的 third_party/abseil-cpp 是空 submodule，用单独的
                # abseil 依赖，而不是让 protobuf 自己 add_subdirectory。
                "-Dprotobuf_ABSL_PROVIDER=package",
                "-DCMAKE_PREFIX_PATH={dep:abseil}",
            ],
            shared = {
                "on": [
                    "-Dprotobuf_BUILD_SHARED_LIBS=ON",
                    # abseil 选 static 时它被静态链进 libprotobuf*.so；不关
                    # version script 会把 absl 符号藏成 local，MySQL 按 ldd
                    # 收集 protobuf 传递依赖时看不到它们，而消费方（如
                    # xprotocol_plugin）通过 protobuf 头的 inline 代码仍直接
                    # 引用 absl 符号，链接会失败。导出后消费方链 -lprotobuf
                    # 就能解析到这些符号。
                    "-Dprotobuf_HAVE_LD_VERSION_SCRIPT=OFF",
                ],
                # MySQL 的 mysqld 只链 libprotobuf-lite，x protocol 插件还链
                # libprotoc；product-local 按这里声明的产物收库。
                "artifacts": [
                    "lib/libprotobuf.so",
                    "lib/libprotobuf-lite.so",
                    "lib/libprotoc.so",
                ],
            },
            static = {
                "on": ["-Dprotobuf_BUILD_SHARED_LIBS=OFF"],
                "artifacts": ["lib/libprotobuf.a"],
            },
        ),
        desc = "Protocol Buffers 运行时和 protoc，供 MySQL 的 X Protocol / 复制使用",
    )


TARGET = target
