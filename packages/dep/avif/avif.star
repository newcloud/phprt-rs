def target(ctx):
    self = ctx["self"]

    return dep(
        tools = ["cmake"],
        needs = ["aom"],
        build = cmake(
            configure = [
                "-DCMAKE_INSTALL_LIBDIR=lib",
                "-DCMAKE_BUILD_TYPE=Release",
                "-DCMAKE_POSITION_INDEPENDENT_CODE=ON",
                "-DCMAKE_PREFIX_PATH={dep:aom}",
                "-DAVIF_CODEC_AOM=SYSTEM",
                "-DAVIF_LIBYUV=OFF",
                "-DAVIF_BUILD_APPS=OFF",
                "-DAVIF_BUILD_EXAMPLES=OFF",
                "-DAVIF_BUILD_TESTS=OFF",
                "-DAVIF_BUILD_MAN_PAGES=OFF",
                "-DAVIF_ENABLE_WERROR=OFF",
            ],
            shared = {
                "on": ["-DBUILD_SHARED_LIBS=ON"],
                "artifacts": ["lib/libavif.so"],
            },
            static = {
                "on": ["-DBUILD_SHARED_LIBS=OFF"],
                "artifacts": ["lib/libavif.a"],
            },
        ),
        desc = "libavif 库，供 gd 的 AVIF 支持使用；AOM 作为 AV1 后端",
    )


TARGET = target
