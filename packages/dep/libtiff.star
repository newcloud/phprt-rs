def target(ctx):
    self = ctx["self"]

    return dep(
        name = "libtiff",
        version = self["version"],
        url = self["url"],
        sha256 = self["sha256"],
        tools = ["cmake"],
        # JPEG / Deflate 用树内已经编好的库，避免探测系统库。
        needs = ["jpeg", "zlib"],
        # 可选压缩后端各自一个 feature。libtiff 每个后端都走
        # find_package(<Name>)，顶层又显式开了 CMP0074，所以用 <Name>_ROOT
        # 只指向树内前缀，不用多条 CMAKE_PREFIX_PATH 互相覆盖。
        # liblzma 的包名是小写，变量只能写 liblzma_ROOT。
        features = {
            "webp": feature(
                needs = ["webp"],
                configure = ["-Dwebp=ON", "-DWebP_ROOT={dep:webp}"],
                disable = ["-Dwebp=OFF"],
            ),
            "zstd": feature(
                needs = ["zstd"],
                configure = ["-Dzstd=ON", "-DZSTD_ROOT={dep:zstd}"],
                disable = ["-Dzstd=OFF"],
            ),
            "lzma": feature(
                needs = ["xz"],
                configure = ["-Dlzma=ON", "-Dliblzma_ROOT={dep:xz}"],
                disable = ["-Dlzma=OFF"],
            ),
            "jbig": feature(
                needs = ["jbig"],
                configure = ["-Djbig=ON", "-DJBIG_ROOT={dep:jbig}"],
                disable = ["-Djbig=OFF"],
            ),
            "lerc": feature(
                needs = ["lerc"],
                configure = ["-Dlerc=ON", "-DLERC_ROOT={dep:lerc}"],
                disable = ["-Dlerc=OFF"],
            ),
            "libdeflate": feature(
                needs = ["libdeflate"],
                configure = ["-Dlibdeflate=ON", "-DDeflate_ROOT={dep:libdeflate}"],
                disable = ["-Dlibdeflate=OFF"],
            ),
        },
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
                # tiffgt 只在 tools 打开时才编，但这个选项默认值来自宿主 OpenGL
                # 探测，固定关掉，保持构建不依赖宿主。
                "-Dtiff-opengl=OFF",
                "-Djpeg=ON",
                "-Dold-jpeg=ON",
                "-Dzlib=ON",
                "-Dpixarlog=ON",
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
        desc = "libtiff 库，供 gd 的 TIFF 支持使用；JPEG / Deflate 固定，其余压缩后端按 feature 选择",
    )


TARGET = target
