def target(ctx):
    self = ctx["self"]

    return dep(
        name = "libzip",
        version = self["version"],
        url = self["url"],
        sha256 = self["sha256"],
        tools = ["cmake"],
        needs = ["zlib"],
        # 压缩后端默认只留 zlib；bzip2 / lzma / zstd 合成一个 feature，因为三者
        # 都靠 CMAKE_PREFIX_PATH 定位，拆成三个会互相覆盖后一条 -D。
        # 加密后端默认关，打开时用 PHP 自己编的 openssl。
        features = {
            "compression": feature(
                needs = ["bzip2", "xz", "zstd"],
                configure = [
                    "-DENABLE_BZIP2=ON",
                    "-DENABLE_LZMA=ON",
                    "-DENABLE_ZSTD=ON",
                    "-DCMAKE_PREFIX_PATH={dep:zlib};{dep:bzip2};{dep:xz};{dep:zstd}",
                ],
                disable = [
                    "-DENABLE_BZIP2=OFF",
                    "-DENABLE_LZMA=OFF",
                    "-DENABLE_ZSTD=OFF",
                ],
            ),
            "encryption": feature(
                needs = ["openssl"],
                configure = [
                    "-DENABLE_OPENSSL=ON",
                    "-DOPENSSL_ROOT_DIR={dep:openssl}",
                ],
                disable = ["-DENABLE_OPENSSL=OFF"],
            ),
        },
        build = cmake(
            # shared / static 各用一个构建目录；CMake 的 BUILD_SHARED_LIBS 是单开关，
            # 同一目录切换会复用缓存，两遍构建必须分开。
            build_dir = "{build}/libzip-build-{variant}",
            configure = [
                "-DCMAKE_INSTALL_LIBDIR=lib",
                "-DCMAKE_BUILD_TYPE=Release",
                "-DENABLE_GNUTLS=OFF",
                "-DENABLE_COMMONCRYPTO=OFF",
                "-DENABLE_WINDOWS_CRYPTO=OFF",
                "-DBUILD_TOOLS=OFF",
                "-DBUILD_REGRESS=OFF",
                "-DBUILD_EXAMPLES=OFF",
                "-DBUILD_DOC=OFF",
                "-DCMAKE_PREFIX_PATH={dep:zlib}",
            ],
            separate_builds = True,
            shared = {
                "on": ["-DBUILD_SHARED_LIBS=ON"],
                "artifacts": ["lib/libzip.so"],
            },
            static = {
                "on": ["-DBUILD_SHARED_LIBS=OFF"],
                "artifacts": ["lib/libzip.a"],
            },
        ),
        desc = "libzip 库，供 PHP zip 扩展链接",
    )


TARGET = target
