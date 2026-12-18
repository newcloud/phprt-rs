# abseil（abseil-cpp）：protobuf 22 起的依赖。abseil 选 shared 时 protobuf 的
# libprotobuf / libprotoc 会 DT_NEEDED 一堆 libabsl_*.so；static 时静态链入。
#
# 只声明 20230802 线：protobuf 24.4 的 third_party/abseil-cpp 指向这个版本，
# GreatSQL 源码包的 extra/abseil 也是 20230802.1。abseil 不承诺跨版本 ABI，
# 用别的线要重新验证 protobuf 的整套 target，先不加。
#
# 每个 absl 组件单独编一个库，不启用 ABSL_BUILD_MONOLITHIC_SHARED_LIBS 的合并库；
# shared / static 由依赖变体选择决定。GreatSQL 8.4 bundle 默认 static，把 absl
# 静态链进 managed protobuf 的 .so。
def target(ctx):
    self = ctx["self"]

    return dep(
        name = "abseil",
        version = self["version"],
        url = self["url"],
        sha256 = self["sha256"],
        needs = [],
        tools = ["cmake"],
        build = cmake(
            configure = [
                "-DCMAKE_INSTALL_LIBDIR=lib",
                "-DCMAKE_BUILD_TYPE=Release",
                # protobuf 按共享库链接 absl；静态变体也要能进 .so。
                "-DCMAKE_POSITION_INDEPENDENT_CODE=ON",
                # 独立构建时默认就是 ON（作为子项目时才默认 OFF），显式写出来
                # 防止上游改判定条件后什么都不装。
                "-DABSL_ENABLE_INSTALL=ON",
                # 让 absl 的导出 target 带上 C++14 标准要求，消费方（protobuf）
                # 用 find_package(absl CONFIG) 时才能拿到一致的标准。
                "-DABSL_PROPAGATE_CXX_STD=ON",
                "-DBUILD_TESTING=OFF",
            ],
            shared = {
                "on": ["-DBUILD_SHARED_LIBS=ON"],
                # 85 个 libabsl_*.so 都是 protobuf 的运行时依赖；product-local
                # 按这里声明的产物收库，漏写会只复制一个。
                "artifacts": ["lib/libabsl_*.so"],
            },
            static = {
                "on": ["-DBUILD_SHARED_LIBS=OFF"],
                # 和 shared 一样有 85 个组件静态库；libprotobuf 按 target 链接任意
                # 组件，只写 libabsl_base.a 会让 opt 复用检查漏掉其余 .a。
                "artifacts": ["lib/libabsl_*.a"],
            },
        ),
        desc = "Abseil C++ 基础库，供 protobuf 22 起的运行时使用",
    )


TARGET = target
