def target(ctx):
    self = ctx["self"]

    return dep(
        name = "avif",
        version = self["version"],
        url = self["url"],
        sha256 = self["sha256"],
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
            separate_builds = True,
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
