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
                "-DENABLE_DECODER=ON",
                "-DENABLE_ENCODER=OFF",
                "-DENABLE_SDL=OFF",
                "-DENABLE_SHERLOCK265=OFF",
                "-DENABLE_INTERNAL_DEVELOPMENT_TOOLS=OFF",
                "-DWITH_FUZZERS=OFF",
            ],
            shared = {
                "on": ["-DBUILD_SHARED_LIBS=ON"],
                "artifacts": ["lib/libde265.so"],
            },
            static = {
                "on": ["-DBUILD_SHARED_LIBS=OFF"],
                "artifacts": ["lib/libde265.a"],
            },
        ),
        desc = "libde265 HEVC 解码库，供 libheif 解码 HEIC 使用",
    )


TARGET = target
