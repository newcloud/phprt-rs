def target(ctx):
    self = ctx["self"]

    return dep(
        name = "libtiff",
        version = self["version"],
        url = self["url"],
        sha256 = self["sha256"],
        tools = ["cmake"],
        # JPEG / Deflate 用树内已经编好的库，避免探测系统库；
        # 其余压缩后端（WebP / LZMA / ZSTD / JBIG / libdeflate）显式关闭。
        needs = ["jpeg", "zlib"],
        build = cmake(
            configure = [
                "-DCMAKE_INSTALL_LIBDIR=lib",
                "-DCMAKE_BUILD_TYPE=Release",
                "-DCMAKE_POSITION_INDEPENDENT_CODE=ON",
                "-DCMAKE_PREFIX_PATH={dep:jpeg};{dep:zlib}",
                "-Dtiff-tools=OFF",
                "-Dtiff-tests=OFF",
                "-Dtiff-contrib=OFF",
                "-Dtiff-docs=OFF",
                "-Dtiff-cxx=OFF",
                "-Djpeg=ON",
                "-Dold-jpeg=ON",
                "-Dzlib=ON",
                "-Dpixarlog=ON",
                "-Dlibdeflate=OFF",
                "-Dwebp=OFF",
                "-Dlzma=OFF",
                "-Dzstd=OFF",
                "-Djbig=OFF",
            ],
            shared = {
                "on": ["-DBUILD_SHARED_LIBS=ON"],
                "off": ["-DBUILD_SHARED_LIBS=OFF"],
                "artifacts": ["lib/libtiff.so"],
            },
            static = {
                "on": ["-Dtiff-static=ON"],
                "off": ["-Dtiff-static=OFF"],
                "artifacts": ["lib/libtiff.a"],
            },
        ),
        desc = "libtiff 库，供 gd 的 TIFF 支持使用；JPEG / Deflate 用树内依赖",
    )


TARGET = target
