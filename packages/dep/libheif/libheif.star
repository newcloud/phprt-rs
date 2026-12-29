def target(ctx):
    self = ctx["self"]

    return dep(
        tools = ["cmake"],
        needs = ["libde265"],
        features = {
            # AV1（AVIF）编解码用树内 libaom；FindAOM.cmake 第 10 行先查 pkg-config aom，
            # PKG_CONFIG_PATH 里有 {dep:aom}。不开时 AVIF 读写都不可用，只剩 HEVC 解码。
            "aom": feature(
                needs = ["aom"],
                configure = ["-DWITH_AOM_DECODER=ON", "-DWITH_AOM_ENCODER=ON"],
                disable = ["-DWITH_AOM_DECODER=OFF", "-DWITH_AOM_ENCODER=OFF"],
            ),
        },
        # 固定 HEVC 解码（libde265）；AV1 按 aom feature 选；其它编解码器全部显式关闭，避免探测系统库。
        build = cmake(
            configure = [
                "-DCMAKE_INSTALL_LIBDIR=lib",
                "-DCMAKE_BUILD_TYPE=Release",
                "-DCMAKE_POSITION_INDEPENDENT_CODE=ON",
                "-DCMAKE_PREFIX_PATH={dep:libde265}",
                "-DENABLE_PLUGIN_LOADING=OFF",
                "-DWITH_LIBDE265=ON",
                "-DWITH_X265=OFF",
                "-DWITH_KVAZAAR=OFF",
                "-DWITH_UVG266=OFF",
                "-DWITH_VVDEC=OFF",
                "-DWITH_VVENC=OFF",
                "-DWITH_X264=OFF",
                "-DWITH_OpenH264_DECODER=OFF",
                "-DWITH_DAV1D=OFF",
                "-DWITH_SvtEnc=OFF",
                "-DWITH_RAV1E=OFF",
                "-DWITH_JPEG_DECODER=OFF",
                "-DWITH_JPEG_ENCODER=OFF",
                "-DWITH_OpenJPEG_ENCODER=OFF",
                "-DWITH_OpenJPEG_DECODER=OFF",
                "-DWITH_OPENJPH_ENCODER=OFF",
                "-DWITH_FFMPEG_DECODER=OFF",
                "-DWITH_UNCOMPRESSED_CODEC=OFF",
                "-DWITH_WEBCODECS=OFF",
                "-DWITH_LIBSHARPYUV=OFF",
                "-DWITH_EXAMPLES=OFF",
                "-DWITH_EXAMPLE_HEIF_THUMB=OFF",
                "-DWITH_EXAMPLE_HEIF_VIEW=OFF",
                "-DWITH_GDK_PIXBUF=OFF",
                "-DBUILD_TESTING=OFF",
                "-DBUILD_DEVELOPMENT_TOOLS=OFF",
                "-DWITH_FUZZERS=OFF",
            ],
            shared = {
                "on": ["-DBUILD_SHARED_LIBS=ON"],
                "artifacts": ["lib/libheif.so"],
            },
            static = {
                "on": ["-DBUILD_SHARED_LIBS=OFF"],
                "artifacts": ["lib/libheif.a"],
            },
        ),
        desc = "libheif 库，供 gd / libvips 的 HEIF 支持使用；HEVC 解码用树内 libde265，AVIF 按 aom feature",
    )


TARGET = target
