def target(ctx):
    self = ctx["self"]

    return dep(
        needs = [],
        tools = ["cmake"],
        # 上游 CMakeLists.txt 的 cmake_minimum_required 低于 3.5，CMake 4 默认拒绝；
        # 用策略下限放进兼容模式。静态库和共享库由 BUILD_SHARED_LIB 控制。
        build = cmake(
            build_dir = "{build}/tidy-build-{variant}",
            configure = [
                "-DCMAKE_INSTALL_LIBDIR=lib",
                "-DCMAKE_BUILD_TYPE=Release",
                "-DCMAKE_POSITION_INDEPENDENT_CODE=ON",
                "-DCMAKE_POLICY_VERSION_MINIMUM=3.5",
                "-DSUPPORT_CONSOLE_APP=OFF",
                "-DTIDY_COMPAT_HEADERS=OFF",
            ],
            shared = {
                "on": ["-DBUILD_SHARED_LIB=ON"],
                "off": [],
                "artifacts": ["lib/libtidy.so"],
            },
            static = {
                "on": ["-DBUILD_SHARED_LIB=OFF"],
                "off": [],
                "artifacts": ["lib/libtidy.a"],
            },
        ),
        desc = "HTML Tidy（libtidy）库，供 PHP tidy 扩展链接",
    )


TARGET = target
