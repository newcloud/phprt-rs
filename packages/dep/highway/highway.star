def target(ctx):
    self = ctx["self"]

    return dep(
        tools = ["cmake"],
        needs = [],
        build = cmake(
            configure = [
                "-DCMAKE_INSTALL_LIBDIR=lib",
                "-DCMAKE_BUILD_TYPE=Release",
                "-DCMAKE_POSITION_INDEPENDENT_CODE=ON",
                "-DBUILD_TESTING=OFF",
                "-DHWY_ENABLE_TESTS=OFF",
                "-DHWY_ENABLE_EXAMPLES=OFF",
                "-DHWY_ENABLE_CONTRIB=OFF",
                "-DHWY_ENABLE_INSTALL=ON",
            ],
            shared = {
                "on": ["-DBUILD_SHARED_LIBS=ON"],
                "artifacts": ["lib/libhwy.so"],
            },
            static = {
                "on": ["-DBUILD_SHARED_LIBS=OFF"],
                "artifacts": ["lib/libhwy.a"],
            },
        ),
        artifacts = ["lib/pkgconfig/libhwy.pc"],
        desc = "Google Highway SIMD 库，供 libvips 加速内循环",
    )


TARGET = target
